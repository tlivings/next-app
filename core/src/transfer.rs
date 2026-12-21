use super::*;
use crate::{Access, Library};
use client::Response;
use outbox::{Dispatch, Request, Status};
use ring::{
    digest::{Context, SHA256},
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};
use rusqlite::{OptionalExtension, Transaction, types::ValueRef};

pub type PublicKey = [u8; 32];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    library: String,
    generation: String,
    id: String,
    source: String,
    target: String,
    old_epoch: u64,
    new_epoch: u64,
    source_key: PublicKey,
    target_key: PublicKey,
    position: u64,
    digest: [u8; 32],
}
impl Transfer {
    fn matches_source(&self, route: &Route, pinned: PublicKey) -> bool {
        self.source_key == pinned
            && self.library == route.library
            && self.generation == route.generation
            && self.source == route.authority
            && self.old_epoch == route.epoch
    }

    fn can_prepare(&self, client: &client::Client, pinned: PublicKey) -> bool {
        self.matches_source(client.route(), pinned)
            && self.target == client.route().installation
            && client.replica().cursor() == Some(self.position)
            && client.replica().mode() == &sync::Mode::Ready
            && client.outbox.entries.iter().all(|e| match &e.request {
                Request::Push(i) => matches!(
                    client.status(&i.key()),
                    Some(Status::Settled(Decision::Accepted(_)))
                ),
                Request::Pull(_) => true,
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    transfer: Transfer,
    signature: Vec<u8>,
}
#[derive(Clone, Copy, Serialize)]
enum Purpose {
    Freeze,
    Ready,
    Release,
}
fn message(purpose: Purpose, t: &Transfer) -> Vec<u8> {
    serde_json::to_vec(&("gtd/authority/v1", purpose, t)).unwrap()
}
impl Signed {
    fn sign(transfer: Transfer, purpose: Purpose, key: &Ed25519KeyPair) -> Result<Self> {
        let expected = match purpose {
            Purpose::Ready => transfer.target_key,
            _ => transfer.source_key,
        };
        if key.public_key().as_ref() != expected {
            return Err(Error::Denied);
        }
        let signature = key.sign(&message(purpose, &transfer)).as_ref().to_vec();
        Ok(Self {
            transfer,
            signature,
        })
    }
    fn verify(&self, purpose: Purpose, key: &PublicKey) -> Result<()> {
        UnparsedPublicKey::new(&ED25519, key)
            .verify(&message(purpose, &self.transfer), &self.signature)
            .map_err(|_| Error::Denied)
    }
}
fn owner(access: Access) -> Result<()> {
    if matches!(access, Access::Owner) {
        Ok(())
    } else {
        Err(Error::Denied)
    }
}

fn field(hash: &mut Context, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
}
fn digest(db: &Connection) -> Result<[u8; 32]> {
    let mut hash = Context::new(&SHA256);
    let mut schema = db.prepare(
        "SELECT type,name,sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type,name",
    )?;
    let mut definitions = schema.query([])?;
    while let Some(row) = definitions.next()? {
        let kind: String = row.get(0)?;
        let name: String = row.get(1)?;
        let sql: String = row.get(2)?;
        field(&mut hash, sql.as_bytes());
        if name == "sort_preferences" {
            continue;
        }
        if kind != "table" || sql.starts_with("CREATE VIRTUAL TABLE") {
            continue;
        }
        let columns = if name == "host" {
            "id,library,name,generation,epoch,scope,floor,authority_key,transfer,target"
        } else {
            "*"
        };
        let table = format!("SELECT {columns} FROM \"{}\"", name.replace('"', "\"\""));
        let width = db.prepare(&table)?.column_count();
        let order = (1..=width)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let mut q = db.prepare(&format!("{table} ORDER BY {order}"))?;
        let mut records = q.query([])?;
        while let Some(r) = records.next()? {
            for i in 0..width {
                match r.get_ref(i)? {
                    ValueRef::Null => hash.update(&[0]),
                    ValueRef::Integer(v) => {
                        hash.update(&[1]);
                        hash.update(&v.to_be_bytes());
                    }
                    ValueRef::Real(v) => {
                        hash.update(&[2]);
                        hash.update(&v.to_be_bytes());
                    }
                    ValueRef::Text(v) => {
                        hash.update(&[3]);
                        field(&mut hash, v);
                    }
                    ValueRef::Blob(v) => {
                        hash.update(&[4]);
                        field(&mut hash, v);
                    }
                }
            }
        }
    }
    Ok(hash.finish().as_ref().try_into().unwrap())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplicaScope {
    Owner,
    Projects,
    PairedProject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallationRole {
    Active,
    Replica(ReplicaScope),
    Frozen,
    Staged,
    Prepared,
    Released,
}

impl InstallationRole {
    pub fn name(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Replica(_) => "replica",
            Self::Frozen => "frozen",
            Self::Staged => "staged",
            Self::Prepared => "prepared",
            Self::Released => "released",
        }
    }

    pub fn replica_scope(self) -> Option<ReplicaScope> {
        if let Self::Replica(scope) = self {
            Some(scope)
        } else {
            None
        }
    }
    pub fn project_only(self) -> bool {
        matches!(
            self,
            Self::Replica(ReplicaScope::Projects | ReplicaScope::PairedProject)
        )
    }
}

// The persisted role is authoritative. A missing key only distinguishes pairing
// modes after the replica checkpoint and scope have been validated.
pub(super) fn decode_role(
    db: &Connection,
    client: Option<&client::Client>,
) -> Result<InstallationRole> {
    use InstallationRole::*;
    let (role, scope, key, clear, transferring) = db.query_row(
        "SELECT role,scope,length(authority_key),transfer IS NULL AND target IS NULL,
         coalesce(length(transfer)>0 AND length(target)>0 AND target<>name AND
         EXISTS(SELECT 1 FROM grants WHERE id=host.target AND full_library AND length(public_key)=32),0)
         FROM host WHERE id=1",
        [],
        |r| Ok((
            r.get::<_,String>(0)?,
            r.get::<_,Option<String>>(1)?,
            r.get::<_,Option<usize>>(2)?,
            r.get::<_,bool>(3)?,
            r.get::<_,bool>(4)?,
        )),
    )?;
    match (role.as_str(), client, key) {
        ("active", None, None | Some(32)) if clear => Ok(Active),
        ("replica", Some(c), key)
            if clear && scope.as_deref() == Some(c.route().scope.as_str()) =>
        {
            let scope = match (c.sync.owner.is_some(), key) {
                (true, Some(32)) => ReplicaScope::Owner,
                (false, Some(32)) => ReplicaScope::Projects,
                (false, None) => ReplicaScope::PairedProject,
                _ => return Err(Error::Invalid),
            };
            Ok(Replica(scope))
        }
        (_, None, Some(32)) if transferring => match role.as_str() {
            "frozen" => Ok(Frozen),
            "staged" => Ok(Staged),
            "prepared" => Ok(Prepared),
            "released" => Ok(Released),
            _ => Err(Error::Invalid),
        },
        _ => Err(Error::Invalid),
    }
}

fn checkpoint(db: &Connection, role: InstallationRole) -> Result<Transfer> {
    if decode_role(db, None)? != role {
        return Err(Error::Stale);
    }
    let mut t = db
        .query_row(
            "SELECT library,generation,transfer,name,target,epoch,authority_key,public_key
        FROM host JOIN grants ON grants.id=host.target WHERE role=? AND full_library=1",
            [role.name()],
            |r| {
                let epoch: u64 = r.get(5)?;
                Ok(Transfer {
                    library: r.get(0)?,
                    generation: r.get(1)?,
                    id: r.get(2)?,
                    source: r.get(3)?,
                    target: r.get(4)?,
                    old_epoch: epoch,
                    new_epoch: epoch + 1,
                    source_key: r.get(6)?,
                    target_key: r.get(7)?,
                    position: 0,
                    digest: [0; 32],
                })
            },
        )
        .optional()?
        .ok_or(Error::Stale)?;
    t.position = authority::position(db)?;
    t.digest = digest(db)?;
    Ok(t)
}
fn record(tx: &Transaction, proof: &Signed) -> Result<()> {
    tx.execute(
        "INSERT INTO succession VALUES(?,?)",
        params![proof.transfer.new_epoch, serde_json::to_vec(proof).unwrap()],
    )?;
    Ok(())
}
fn recorded(db: &Connection, epoch: u64) -> Result<Option<Signed>> {
    let body: Option<Vec<u8>> = db
        .query_row("SELECT proof FROM succession WHERE epoch=?", [epoch], |r| {
            r.get(0)
        })
        .optional()?;
    body.map(|b| serde_json::from_slice(&b).map_err(|_| Error::Invalid))
        .transpose()
}

impl Library {
    pub fn authorize_target(
        &mut self,
        access: Access,
        source: &Ed25519KeyPair,
        target: &str,
        public: PublicKey,
    ) -> Result<()> {
        owner(access)?;
        self.write(|tx| Self::bind_target(tx, source, target, public))
    }

    fn bind_target(
        tx: &Transaction,
        source: &Ed25519KeyPair,
        target: &str,
        public: PublicKey,
    ) -> Result<()> {
        let key = source.public_key().as_ref();
        if key == public {
            return Err(Error::Denied);
        }

        let bound = tx.execute(
            "UPDATE host SET authority_key=?1 WHERE authority_key IS NULL OR authority_key=?1",
            [key],
        )?;
        let granted = tx.execute(
            "UPDATE grants SET full_library=1,public_key=?1
                 WHERE id=?2 AND (public_key IS NULL OR public_key=?1)",
            params![public, target],
        )?;
        if bound != 1 || granted != 1 {
            return Err(Error::Denied);
        }
        Ok(())
    }
    pub fn begin_owner_transfer(
        &mut self,
        access: Access,
        key: &Ed25519KeyPair,
        target: &str,
        public: PublicKey,
    ) -> Result<(Route, Signed)> {
        owner(access)?;
        let tx = self.begin_write()?;
        if target.trim().is_empty() || tx.prepare("SELECT 1 FROM grants")?.exists([])? {
            return Err(Error::Denied);
        }
        let route = Self::grant_owner_in(&tx, target)?;
        Self::bind_target(&tx, key, target, public)?;
        let signed = Self::freeze_in(&tx, key, target)?;
        tx.commit()?;
        Ok((route, signed))
    }

    pub fn freeze(&mut self, access: Access, key: &Ed25519KeyPair, target: &str) -> Result<Signed> {
        owner(access)?;
        let tx = self.begin_write()?;
        let signed = Self::freeze_in(&tx, key, target)?;
        tx.commit()?;
        Ok(signed)
    }

    fn freeze_in(tx: &Transaction, key: &Ed25519KeyPair, target: &str) -> Result<Signed> {
        tx.execute("DELETE FROM owner_exports", [])?;
        let pending = "SELECT 1 FROM reminder_deliveries WHERE confirmed_ms IS NULL
                         UNION ALL SELECT 1 FROM notification_removals";
        if tx.prepare(pending)?.exists([])? {
            return Err(Error::Stale);
        }
        tx.execute(
            "UPDATE host SET role='frozen',transfer=lower(hex(randomblob(16))),target=?",
            [target],
        )?;
        Signed::sign(
            checkpoint(tx, InstallationRole::Frozen)?,
            Purpose::Freeze,
            key,
        )
    }

    pub fn frozen_transfer(&self, access: Access, key: &Ed25519KeyPair) -> Result<Signed> {
        owner(access)?;
        let tx = self.0.unchecked_transaction()?;
        Signed::sign(
            checkpoint(&tx, InstallationRole::Frozen)?,
            Purpose::Freeze,
            key,
        )
    }
    pub fn cancel_transfer(
        &mut self,
        access: Access,
        key: &Ed25519KeyPair,
        offer: &Signed,
    ) -> Result<()> {
        self.cancel(access, key, offer, false)
    }

    pub fn cancel_owner_transfer(
        &mut self,
        access: Access,
        key: &Ed25519KeyPair,
        offer: &Signed,
    ) -> Result<()> {
        self.cancel(access, key, offer, true)
    }

    fn cancel(
        &mut self,
        access: Access,
        key: &Ed25519KeyPair,
        offer: &Signed,
        revoke: bool,
    ) -> Result<()> {
        owner(access)?;
        self.control(|tx| {
            let t = checkpoint(tx, InstallationRole::Frozen)?;
            if t != offer.transfer || key.public_key().as_ref() != t.source_key {
                return Err(Error::Denied);
            }
            offer.verify(Purpose::Freeze, &t.source_key)?;
            if revoke {
                tx.execute("DELETE FROM grants WHERE id=?", [&t.target])?;
            }
            tx.execute(
                "UPDATE host SET role='active',transfer=NULL,target=NULL",
                [],
            )?;
            Ok(())
        })
    }
    pub fn frozen_reader(
        &self,
        access: Access,
        offer: &Signed,
        peer: &str,
    ) -> Result<impl FnMut(&Dispatch) -> Result<Response> + '_> {
        owner(access)?;
        let t = &offer.transfer;
        offer.verify(Purpose::Freeze, &t.source_key)?;
        if peer != t.target {
            return Err(Error::Denied);
        }
        let route = self.owner_route(peer)?.ok_or(Error::Denied)?;
        let freeze = t.id.clone();
        let head = t.position;
        let source = t.source_key;
        let target = t.target_key;
        let mut export = pages::FrozenExport::default();
        Ok(move |d: &Dispatch| {
            pages::check_request(d)?;
            let Request::Pull(read) = &d.request else {
                return Err(Error::Denied);
            };
            let tx = self.0.unchecked_transaction()?;
            let current = tx
                .prepare(
                    "SELECT 1 FROM host JOIN grants ON grants.id=host.target
                 WHERE role='frozen' AND transfer=? AND target=? AND authority_key=?
                   AND full_library AND public_key=?",
                )?
                .exists(params![freeze, route.installation, source, target])?;
            if !current
                || d.route != route
                || self.owner_route(&route.installation)?.as_ref() != Some(&route)
                || authority::position(&tx)? != head
            {
                return Err(Error::Stale);
            }
            let response = pages::respond(&tx, d, read, Some(&mut export))?;
            tx.commit()?;
            Ok(response)
        })
    }

    pub fn export_frozen(&self, access: Access, offer: &Signed, path: &Path) -> Result<()> {
        owner(access)?;
        let tx = self.0.unchecked_transaction()?;
        let t = checkpoint(&tx, InstallationRole::Frozen)?;
        if t != offer.transfer {
            return Err(Error::Stale);
        }
        offer.verify(Purpose::Freeze, &t.source_key)?;
        let mut opts = std::fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(path).map_err(|_| Error::Denied)?;
        let mut db = Connection::open(path)?;
        let backup = rusqlite::backup::Backup::new(&tx, &mut db)?;
        if !matches!(backup.step(-1)?, rusqlite::backup::StepResult::Done) {
            return Err(Error::Stale);
        }
        drop(backup);
        db.execute("DELETE FROM sort_preferences", [])?;
        db.execute("UPDATE host SET role='staged' WHERE role='frozen'", [])?;
        Ok(())
    }
    pub fn prepare_target(
        &mut self,
        access: Access,
        replica: &Library,
        offer: &Signed,
        key: &Ed25519KeyPair,
    ) -> Result<Signed> {
        owner(access)?;
        let client = replica.replication_state()?;
        let t = &offer.transfer;
        let pinned: PublicKey = replica
            .0
            .query_row("SELECT authority_key FROM host", [], |r| r.get(0))?;
        offer.verify(Purpose::Freeze, &pinned)?;
        if !t.can_prepare(&client, pinned) {
            return Err(Error::Stale);
        }
        self.control(|tx| {
            tx.execute("UPDATE host SET role='prepared' WHERE role='staged'", [])?;
            if checkpoint(tx, InstallationRole::Prepared)? != *t {
                return Err(Error::Stale);
            }
            let mut prefs = replica
                .0
                .prepare("SELECT view,mode FROM sort_preferences")?;
            let mut rows = prefs.query([])?;
            while let Some(row) = rows.next()? {
                tx.execute(
                    "INSERT OR REPLACE INTO sort_preferences VALUES(?,?)",
                    params![row.get::<_, String>(0)?, row.get::<_, String>(1)?],
                )?;
            }
            Signed::sign(t.clone(), Purpose::Ready, key)
        })
    }
    pub fn release(
        &mut self,
        access: Access,
        ready: &Signed,
        key: &Ed25519KeyPair,
    ) -> Result<Signed> {
        owner(access)?;
        self.control(|tx| {
            let t = checkpoint(tx, InstallationRole::Frozen)?;
            if t != ready.transfer {
                return Err(Error::Stale);
            }
            ready.verify(Purpose::Ready, &t.target_key)?;
            let proof = Signed::sign(t, Purpose::Release, key)?;
            tx.execute("UPDATE host SET role='released'", [])?;
            record(tx, &proof)?;
            Ok(proof)
        })
    }
    pub fn release_proof(&self, epoch: u64) -> Result<Option<Signed>> {
        recorded(&self.0, epoch)
    }
    pub fn activate(&mut self, access: Access, proof: &Signed, key: &Ed25519KeyPair) -> Result<()> {
        owner(access)?;
        let t = &proof.transfer;
        if key.public_key().as_ref() != t.target_key {
            return Err(Error::Denied);
        }
        self.control(|tx|{
            let active=tx.prepare("SELECT 1 FROM host WHERE role='active' AND name=? AND epoch=?")?
                .exists(params![t.target,t.new_epoch])?;
            if active && recorded(tx,t.new_epoch)?.as_ref()==Some(proof){
                return Ok(());
            }
            if checkpoint(tx,InstallationRole::Prepared)?!=*t{return Err(Error::Stale);}
            proof.verify(Purpose::Release,&t.source_key)?;
            record(tx,proof)?;
            tx.execute(
                "UPDATE host SET role='active',name=target,target=NULL,transfer=NULL,epoch=?,authority_key=?",
                params![t.new_epoch,t.target_key],
            )?;
            tx.execute("DELETE FROM grants WHERE id=?",[&t.target])?;
            Ok(())
        })?;
        self.1 = t.new_epoch;
        Ok(())
    }
    pub fn follow_release(&mut self, sent: &Dispatch, proof: &Signed) -> Result<()> {
        let t = &proof.transfer;
        self.control(|tx| {
            let pinned: PublicKey = tx.query_row(
                "SELECT authority_key FROM host WHERE role='replica'",
                [],
                |r| r.get(0),
            )?;
            proof.verify(Purpose::Release, &pinned)?;
            let mut route = sent.route.clone();
            if !t.matches_source(&route, pinned) {
                return Err(Error::Denied);
            }
            route.authority = t.target.clone();
            route.epoch = t.new_epoch;
            if !store::apply_in(tx, |c| c.receive(sent, Response::VerifiedSuccessor(route)))? {
                return Err(Error::Stale);
            }
            tx.execute(
                "UPDATE host SET authority_key=?,epoch=?",
                params![t.target_key, t.new_epoch],
            )?;
            record(tx, proof)
        })
    }
}

impl Signed {
    pub fn epoch(&self) -> u64 {
        self.transfer.new_epoch
    }
}

impl Library {
    pub fn resume_as_owner_replica(
        &mut self,
        access: Access,
        proof: &Signed,
        route: Route,
        policy: outbox::Policy,
    ) -> Result<()> {
        owner(access)?;
        let t = &proof.transfer;
        self.control(|tx| {
            if recorded(tx,t.new_epoch)?.as_ref()!=Some(proof)
                || route.authority!=t.target || route.epoch!=t.new_epoch
                || route.library!=t.library || route.generation!=t.generation
                || route.installation==route.authority {
                return Err(Error::Denied);
            }
            proof.verify(Purpose::Release, &t.source_key)?;
            let changed = tx.execute("UPDATE host SET role='replica',name=?,scope=?,epoch=?,authority_key=?,target=NULL,transfer=NULL
                WHERE role='released' AND name=? AND epoch=? AND transfer=? AND authority_key=?",
                params![route.installation,route.scope,t.new_epoch,t.target_key,t.source,t.old_epoch,t.id,t.source_key])?;
            if changed!=1 {return Err(Error::Stale);}
            tx.execute("DELETE FROM grants", [])?;
            Self::seed_replica(tx,route,vec![],policy)
        })?;
        self.1 = t.new_epoch;
        Ok(())
    }
}

impl Signed {
    pub fn matches_offer(&self, offer: &Signed) -> bool {
        self.transfer == offer.transfer
            && offer
                .verify(Purpose::Freeze, &self.transfer.source_key)
                .is_ok()
            && self
                .verify(Purpose::Release, &self.transfer.source_key)
                .is_ok()
    }
}
