use super::*;
#[cfg(feature = "host")]
use qrcode::{QrCode, render::svg};
use std::os::unix::fs::PermissionsExt;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
};

#[cfg(feature = "host")]
const EXPIRES_MS: i64 = 5 * 60 * 1000;

#[cfg(feature = "host")]
pub fn invitation_qr(ticket: &str) -> Result<QrCode> {
    Device::invitation(ticket.as_bytes())?;
    Ok(QrCode::new(ticket.as_bytes())?)
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Remote {
    pub address: SocketAddr,
    pub public: Vec<u8>,
    pub project: String,
    pub library: String,
}

#[derive(Serialize, Deserialize)]
struct Ticket {
    host: Remote,
    secret: String,
    expires: i64,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    library: String,
    project: String,
    peer: String,
    expires: i64,
}

#[cfg(feature = "host")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingState {
    Idle,
    Issued,
    Claimed,
    Expired,
    Consumed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinState {
    Unpaired,
    AwaitingApproval,
    Ready,
    Unavailable,
}

#[derive(Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    consumed: bool,
    pub identity: Identity,
    pub remote: Option<Remote>,
    ticket: Option<Ticket>,
    pending: Option<Pending>,
    #[serde(default)]
    pub listen: Option<SocketAddr>,
    #[serde(default)]
    pub paused: bool,
    grants: BTreeMap<String, ProjectGrant>,
}

#[cfg(feature = "host")]
impl State {
    fn check_approval(&self, peer: &str, library: &str, whole: bool, at: i64) -> Result<&Pending> {
        let claim = self
            .pending
            .as_ref()
            .filter(|_| self.pairing_at(at) == PairingState::Claimed)
            .ok_or("No current claim")?;
        if claim.project.is_empty() != whole || claim.peer != peer {
            return Err("Invalid request".into());
        }
        if claim.library != library {
            return Err("Library changed".into());
        }
        Ok(claim)
    }

    pub fn pairing_at(&self, at: i64) -> PairingState {
        match (&self.ticket, &self.pending) {
            (Some(t), None) if t.expires > at => PairingState::Issued,
            (None, Some(p)) if p.expires > at => PairingState::Claimed,
            (None, None) if self.consumed => PairingState::Consumed,
            (None, None) => PairingState::Idle,
            _ => PairingState::Expired,
        }
    }
    pub fn pending_peer(&self) -> Option<(&str, &str)> {
        self.pending_at(now())
    }
    fn pending_at(&self, at: i64) -> Option<(&str, &str)> {
        self.pending
            .as_ref()
            .filter(|_| self.pairing_at(at) == PairingState::Claimed)
            .map(|p| (p.peer.as_str(), p.project.as_str()))
    }
    pub fn invitation_json(&self) -> Option<String> {
        self.invitation_at(now())
    }
    fn invitation_at(&self, at: i64) -> Option<String> {
        self.ticket
            .as_ref()
            .filter(|_| self.pairing_at(at) == PairingState::Issued)
            .and_then(|t| serde_json::to_string(t).ok())
    }

    pub fn peers(&self) -> Vec<(String, String)> {
        self.grants
            .iter()
            .map(|(key, g)| (key.clone(), g.route.scope.clone()))
            .collect()
    }
}

#[derive(Clone)]
struct ExternalKey {
    public: [u8; 32],
    private: std::sync::Arc<[u8; 32]>,
}

impl ExternalKey {
    fn identity(&self) -> Identity {
        Identity::external(self.public, self.private.clone())
    }
}

#[derive(Clone)]
pub struct Device {
    pub db: PathBuf,
    pub dir: PathBuf,
    external: Option<ExternalKey>,
}

impl Device {
    pub fn directory(db: &std::path::Path) -> PathBuf {
        let mut name = db.as_os_str().to_owned();
        name.push(".sync");
        PathBuf::from(name)
    }

    #[cfg(feature = "host")]
    pub fn open(db: PathBuf) -> Result<Self> {
        Self::open_device(db, None)
    }

    pub fn open_with_key(db: PathBuf, public: [u8; 32], private: [u8; 32]) -> Result<Self> {
        Self::open_device(
            db,
            Some(ExternalKey {
                public,
                private: private.into(),
            }),
        )
    }

    fn open_device(db: PathBuf, external: Option<ExternalKey>) -> Result<Self> {
        let dir = Self::directory(&db);
        if !dir.exists() {
            fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        let metadata = fs::symlink_metadata(&dir)?;
        if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
            return Err("Sync directory must be private".into());
        }
        let device = Self { db, dir, external };
        let _guard = device.lock("settings")?;
        if !device.dir.join("state").try_exists()? {
            if device.external.is_some() && device.db.try_exists()? {
                return Err("Missing pairing state for existing library".into());
            }
            device.save(&State {
                consumed: false,
                identity: match &device.external {
                    Some(key) => key.identity(),
                    #[cfg(feature = "host")]
                    None => Identity::new()?,
                    #[cfg(not(feature = "host"))]
                    None => return Err("An installation key is required".into()),
                },
                remote: None,
                ticket: None,
                pending: None,
                listen: None,
                paused: false,
                grants: BTreeMap::new(),
            })?;
        }
        Ok(device)
    }

    pub fn lock(&self, name: &str) -> Result<File> {
        let f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .mode(0o600)
            .write(true)
            .open(self.dir.join(name))?;
        if name == "worker" {
            f.try_lock()?;
        } else {
            f.lock()?;
        }
        Ok(f)
    }

    pub fn state(&self) -> Result<State> {
        let mut state: State = serde_json::from_slice(&fs::read(self.dir.join("state"))?)?;
        match &self.external {
            Some(key) if !state.identity.stored() && state.identity.public == key.public => {
                state.identity = key.identity();
            }
            None if state.identity.stored() => {}
            _ => return Err("Missing or mismatched installation key".into()),
        }
        Ok(state)
    }

    pub(crate) fn write(&self, name: &str, data: &[u8]) -> Result<()> {
        let tmp = self.dir.join("writing");
        let mut f = OpenOptions::new()
            .create(true)
            .mode(0o600)
            .truncate(true)
            .write(true)
            .open(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(tmp, self.dir.join(name))?;
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }

    pub(crate) fn save(&self, s: &State) -> Result<()> {
        self.write("state", &serde_json::to_vec(s)?)
    }

    #[cfg(feature = "host")]
    pub fn invite(&self, project: &str, address: SocketAddr, qr: bool) -> Result<()> {
        let db = self.library()?;
        let library = checked(db.pairing_library(Owner))?;
        if project.is_empty() || !checked(db.projects(Owner))?.iter().any(|p| p.id == project) {
            return Err("Unknown project".into());
        }
        self.issue_ticket(library, project, address, qr, now())
    }

    #[cfg(feature = "host")]
    fn issue_ticket(
        &self,
        library: String,
        project: &str,
        address: SocketAddr,
        qr: bool,
        at: i64,
    ) -> Result<()> {
        let _guard = self.lock("settings")?;
        let mut s = self.state()?;
        if project.is_empty()
            && (s.paused
                || matches!(
                    s.pairing_at(at),
                    PairingState::Claimed | PairingState::Issued
                ))
        {
            return Err("Finish or cancel the open invitation first.".into());
        }
        let ticket = Ticket {
            host: Remote {
                address,
                public: s.identity.public.clone(),
                project: project.into(),
                library,
            },
            secret: random_id()?,
            expires: at
                .checked_add(EXPIRES_MS)
                .ok_or("Invalid invitation time")?,
        };
        let payload = serde_json::to_vec(&ticket)?;
        let svg = self.dir.join("invite.svg");
        if svg.exists() {
            fs::remove_file(svg)?;
        }
        s.consumed = false;
        s.ticket = Some(ticket);
        s.pending = None;
        self.save(&s)?;
        self.write("invite.json", &payload)?;
        if qr {
            let image = QrCode::new(&payload)?.render::<svg::Color>().build();
            self.write("invite.svg", image.as_bytes())?;
        }
        println!(
            "One use, five minutes. {}",
            self.dir.join("invite.json").display()
        );
        Ok(())
    }

    #[cfg(feature = "host")]
    pub fn claim(&self, peer: String, secret: String, project: String) -> Result<()> {
        self.claim_at(peer, secret, project, now())
    }
    #[cfg(feature = "host")]
    fn claim_at(&self, peer: String, secret: String, project: String, at: i64) -> Result<()> {
        let _guard = self.lock("settings")?;
        let mut s = self.state()?;
        if s.pairing_at(at) != PairingState::Issued {
            return Err("No current invitation".into());
        }
        let ticket = s.ticket.take().ok_or("No open invitation")?;
        if secret != ticket.secret
            || ticket.host.project != project
            || s.grants.contains_key(&peer)
            || checked(self.library()?.owner_route(&peer))?.is_some()
        {
            return Err("Invalid invitation".into());
        }
        s.pending = Some(Pending {
            project,
            library: ticket.host.library,
            peer,
            expires: ticket.expires,
        });
        self.save(&s)?;
        self.remove_invitation();
        Ok(())
    }

    #[cfg(feature = "host")]
    fn remove_invitation(&self) {
        for name in ["invite.json", "invite.svg"] {
            let _ = fs::remove_file(self.dir.join(name));
        }
    }

    pub fn public_key(&self) -> Result<String> {
        Ok(hex(&self.state()?.identity.public))
    }

    #[cfg(feature = "host")]
    pub fn set_listener(&self, address: SocketAddr, paused: bool) -> Result<()> {
        let _guard = self.lock("settings")?;
        let mut s = self.state()?;
        if s.remote.is_some() {
            return Err("Cannot host from a replica".into());
        }
        s.listen = Some(address);
        s.paused = paused;
        if paused {
            s.ticket = None;
            s.pending = None;
        }
        self.save(&s)?;
        if paused {
            self.remove_invitation();
        }
        Ok(())
    }

    pub fn invitation(data: &[u8]) -> Result<Remote> {
        Ok(Self::ticket_at(data, now())?.host)
    }
    fn ticket_at(data: &[u8], at: i64) -> Result<Ticket> {
        if data.len() > 4096 {
            return Err("Invitation too large".into());
        }
        let ticket: Ticket = serde_json::from_slice(data)?;
        if ticket.expires <= at || ticket.host.public.len() != 32 {
            return Err("Invalid or expired invitation".into());
        }
        Ok(ticket)
    }

    #[cfg(feature = "host")]
    pub fn pending(&self) -> Result<()> {
        let s = self.state()?;
        let (peer, project) = s.pending_at(now()).ok_or("No pending request")?;
        println!("{peer} {project}");
        Ok(())
    }

    #[cfg(feature = "host")]
    pub fn approve(&self, peer: &str, agent: Option<&str>) -> Result<()> {
        self.approve_at(peer, agent, now())
    }
    #[cfg(feature = "host")]
    fn approve_at(&self, peer: &str, agent: Option<&str>, at: i64) -> Result<()> {
        let _guard = self.lock("settings")?;
        let mut s = self.state()?;
        let mut db = self.library()?;
        let library = checked(db.pairing_library(Owner))?;
        let p = s.check_approval(peer, &library, false, at)?;
        let actor = agent.map(|handle| format!("agent:{handle}"));
        let mut actors = vec!["local-owner"];
        if let (Some(handle), Some(actor)) = (agent, actor.as_deref()) {
            if handle.is_empty() || gtd_core::participant_handle(handle) != handle {
                return Err("Expected a canonical agent handle".into());
            }
            match checked(db.participants(Owner))?
                .iter()
                .find(|p| p.handle == handle)
            {
                Some(p) if !p.agent => return Err("Handle belongs to a person".into()),
                Some(_) => (),
                None => checked(db.save_participant(
                    Owner,
                    gtd_core::Participant {
                        handle: handle.into(),
                        name: handle.into(),
                        agent: true,
                    },
                ))?,
            }
            actors.push(actor);
        }
        let grant = checked(db.grant_projects(Owner, &[&p.project], peer, &actors))?;
        s.pending = None;
        s.consumed = true;
        s.grants.insert(peer.into(), grant);
        self.save(&s)
    }

    #[cfg(feature = "host")]
    pub fn revoke(&self, peer: &str) -> Result<()> {
        let _guard = self.lock("settings")?;
        let mut s = self.state()?;
        s.grants.remove(peer).ok_or("Unknown peer")?;
        checked(self.library()?.revoke_replication(Owner, peer))?;
        self.save(&s)
    }

    #[cfg(feature = "host")]
    pub fn grant(&self, peer: &str) -> Result<Option<ProjectGrant>> {
        Ok(self.state()?.grants.remove(peer))
    }

    pub fn join_state(&self) -> Result<JoinState> {
        let state = self.state()?;
        let Some(remote) = state.remote else {
            return Ok(JoinState::Unpaired);
        };
        if !self.db.try_exists()? {
            return Ok(JoinState::AwaitingApproval);
        }
        let db = self.library()?;
        let status = checked(db.installation_status(Owner))?;
        if !matches!(
            status.replica,
            Some(gtd_core::replication::ReplicaStatus::Ready(_))
        ) {
            return Ok(JoinState::Unavailable);
        }
        let route = checked(db.replication_route())?;
        if route.installation != hex(&state.identity.public)
            || route.library != remote.library
            || (remote.project.is_empty() && status.role.project_only())
            || (!remote.project.is_empty()
                && (!status.role.project_only() || route.scope != remote.project))
        {
            return Ok(JoinState::Unavailable);
        }
        Ok(JoinState::Ready)
    }

    pub fn join(&self, data: &[u8], project: &str) -> Result<()> {
        let ticket = Self::ticket_at(data, now())?;
        let _guard = self.lock("settings")?;
        let mut s = self.state()?;
        if self.db.exists() || !s.grants.is_empty() || ticket.host.project != project {
            return Err("Choose a new database and a current invitation for this project".into());
        }
        let mut channel = Channel::connect(&s.identity, &ticket.host)?;
        // Persist the pinned endpoint before the claim can reach the authority.
        // A lost reply can resume via Grant without storing the ticket secret.
        let previous = s.remote.replace(ticket.host.clone());
        self.save(&s)?;
        channel.send(&Request::Claim {
            secret: ticket.secret,
            project: ticket.host.project.clone(),
        })?;
        if !matches!(channel.read()?, Reply::Pending) {
            s.remote = previous;
            self.save(&s)?;
            return Err("Invitation rejected".into());
        }

        Ok(())
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn external_identity_never_falls_back_to_a_file_key() -> Result<()> {
        let root = std::env::temp_dir().join(random_id()?);
        fs::create_dir(&root)?;
        let db = root.join("joined.db");
        let device = Device::open_with_key(db.clone(), [7; 32], [9; 32])?;
        let path = device.dir.join("state");
        let saved = fs::read(&path)?;
        let state: serde_json::Value = serde_json::from_slice(&saved)?;
        assert_eq!(
            state["identity"],
            serde_json::json!({"public": vec![7u8; 32]})
        );
        assert!(Device::open(db.clone())?.state().is_err());
        assert!(
            Device::open_with_key(db.clone(), [8; 32], [9; 32])?
                .state()
                .is_err()
        );
        assert_eq!(fs::read(&path)?, saved);
        drop(device.create()?);
        fs::remove_file(&path)?;
        assert!(Device::open_with_key(db, [7; 32], [9; 32]).is_err());
        assert!(!path.exists());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn replacement_and_expiration_close_both_steps() -> Result<()> {
        let path = std::env::temp_dir().join(random_id()?);
        fs::create_dir(&path)?;
        let device = Device::open(path.join("trial.db"))?;
        checked(device.create()?.create_project(
            Owner,
            gtd_core::CreateProject {
                operation_id: random_id()?,
                id: "p".into(),
                name: "Test".into(),
                area_id: None,
            },
            now(),
        ))?;
        let address = "127.0.0.1:9000".parse()?;
        device.invite("p", address, true)?;
        let old = device.state()?.ticket.unwrap();
        device.invite("p", address, false)?;
        assert!(!device.dir.join("invite.svg").exists());
        let claim = |secret| device.claim("peer".into(), secret, "p".into());
        assert!(claim(old.secret).is_err());
        let ticket = device.state()?.ticket.unwrap();
        let end = ticket.expires;
        assert_eq!(device.state()?.pairing_at(end - 1), PairingState::Issued);
        assert!(
            device
                .claim_at("peer".into(), ticket.secret.clone(), "p".into(), end)
                .is_err()
        );
        device.claim_at("peer".into(), ticket.secret, "p".into(), end - 1)?;
        let device = Device::open(device.db.clone())?;
        assert_eq!(device.state()?.pairing_at(end - 1), PairingState::Claimed);
        let state = device.state()?;
        let library = &state.pending.as_ref().unwrap().library;
        assert!(
            state
                .check_approval("peer", library, true, end - 1)
                .is_err()
        );
        assert!(
            state
                .check_approval("other", library, false, end - 1)
                .is_err()
        );
        assert!(
            state
                .check_approval("peer", library, false, end - 1)
                .is_ok()
        );
        assert_eq!(device.state()?.pairing_at(end), PairingState::Expired);
        assert!(device.approve_at("peer", None, end).is_err());
        assert!(device.grant("peer")?.is_none());
        device.invite("p", address, false)?;
        device.claim(
            "peer".into(),
            device.state()?.ticket.unwrap().secret,
            "p".into(),
        )?;
        device.approve("peer", None)?;
        assert_eq!(device.state()?.pairing_at(now()), PairingState::Consumed);
        assert!(device.approve("peer", None).is_err());
        fs::remove_dir_all(path)?;
        Ok(())
    }
}

#[cfg(feature = "host")]
#[derive(Serialize, Deserialize, Clone)]
pub enum DeviceAction {
    List,
    Invite(SocketAddr),
    Cancel,
    Approve(String),
    Revoke(String),
}

#[cfg(feature = "host")]
#[derive(Serialize, Deserialize, Default)]
pub struct Devices {
    pub invitation: Option<String>,
    pub pending: Option<String>,
    pub peers: Vec<String>,
}

pub fn pairing_code(peer: &str) -> String {
    peer.chars().take(12).collect::<String>().to_uppercase()
}

#[cfg(feature = "host")]
impl Devices {
    pub fn approve_offer(&self) -> Option<(&str, DeviceAction)> {
        self.pending
            .as_ref()
            .map(|peer| (peer.as_str(), DeviceAction::Approve(peer.clone())))
    }

    pub fn cancel_offer(&self) -> Option<DeviceAction> {
        (self.invitation.is_some() || self.pending.is_some()).then_some(DeviceAction::Cancel)
    }

    pub fn revoke_offers(&self) -> impl Iterator<Item = (&str, DeviceAction)> + '_ {
        self.peers
            .iter()
            .map(|peer| (peer.as_str(), DeviceAction::Revoke(peer.clone())))
    }
}

#[cfg(feature = "host")]
impl Device {
    pub fn devices(&self, action: DeviceAction) -> Result<Devices> {
        let state = self.state()?;
        let Some(remote) = state.remote else {
            return self.owner_devices(action, "");
        };
        let action = match action {
            DeviceAction::Invite(_) => DeviceAction::Invite(remote.address),
            action => action,
        };
        let mut channel = Channel::connect(&state.identity, &remote)?;
        channel.send(&Request::Devices {
            library: remote.library.clone(),
            action,
        })?;
        match channel.read()? {
            Reply::Devices(devices) => {
                if let Some(ticket) = &devices.invitation {
                    let host = Self::invitation(ticket.as_bytes())?;
                    if host.public != remote.public
                        || host.library != remote.library
                        || !host.project.is_empty()
                    {
                        return Err("Invitation does not match the current authority".into());
                    }
                }
                Ok(devices)
            }
            _ => Err("Check owner access and any open invitations.".into()),
        }
    }

    pub(crate) fn owner_devices(&self, action: DeviceAction, caller: &str) -> Result<Devices> {
        use ring::signature::KeyPair;
        let mut db = self.library()?;
        let library = checked(db.pairing_library(Owner))?;
        let at = now();
        if let DeviceAction::Invite(addr) = action {
            self.issue_ticket(library.clone(), "", addr, false, at)?;
        }
        let _guard = self.lock("settings")?;
        let mut state = self.state()?;
        match action {
            DeviceAction::Approve(peer) => {
                state.check_approval(&peer, &library, true, at)?;
                let key = handoff::signing_key(self)?;
                checked(db.authorize_owner_device(
                    Owner,
                    &peer,
                    key.public_key().as_ref().try_into()?,
                ))?;
                state.pending = None;
                state.consumed = true;
                self.save(&state)?;
            }
            DeviceAction::Revoke(peer) => {
                if peer == caller || checked(db.owner_route(&peer))?.is_none() {
                    return Err("Unknown owner device".into());
                }
                checked(db.revoke_replication(Owner, &peer))?;
            }
            DeviceAction::Cancel => {
                if state.pending.as_ref().is_some_and(|p| p.project.is_empty())
                    || state
                        .ticket
                        .as_ref()
                        .is_some_and(|t| t.host.project.is_empty())
                {
                    state.pending = None;
                    state.ticket = None;
                    self.save(&state)?;
                    self.remove_invitation();
                }
            }
            _ => {}
        }
        Ok(Devices {
            invitation: state.invitation_at(at).filter(|_| {
                state
                    .ticket
                    .as_ref()
                    .is_some_and(|t| t.host.project.is_empty())
            }),
            pending: state
                .pending_at(at)
                .filter(|(_, p)| p.is_empty())
                .map(|(k, _)| k.into()),
            peers: checked(db.owner_devices(Owner))?
                .into_iter()
                .filter(|p| p != caller)
                .collect(),
        })
    }
}
