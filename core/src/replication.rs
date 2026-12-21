use crate::{Error, Result};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

#[path = "owner_changes.rs"]
pub(crate) mod changes;
#[path = "owner_pages.rs"]
mod pages;
pub use pages::{OWNER_PAGE_BYTES, OWNER_TRANSFER_BYTES, OwnerPage, TransferCursor};
#[path = "owner_sync.rs"]
mod owner;
pub use owner::OwnerSnapshot;
#[path = "authority.rs"]
mod authority;
pub(crate) use authority::Affected;
#[path = "conflicts.rs"]
mod conflicts;
pub use conflicts::{Conflict, ConflictOffers, Replacement, Resolution};
#[path = "pass.rs"]
mod pass;
pub use pass::{ReplicaStatus, SyncHealth, SyncPass, SyncProgress, SyncReport};
#[path = "projects_sync.rs"]
mod projects;
pub use projects::{ProjectGrant, ProjectInfo};
#[path = "client.rs"]
pub mod client;
#[path = "outbox.rs"]
pub mod outbox;
#[cfg(test)]
#[path = "simulation.rs"]
mod simulation;
#[path = "store.rs"]
mod store;
pub use store::{Installation,InstallationStatus};
pub use transfer::{InstallationRole,ReplicaScope};
#[path = "sync.rs"]
pub mod sync;
#[path = "transfer.rs"]
pub mod transfer;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub library: String,
    pub installation: String,
    pub scope: String,
    pub generation: String,
    pub authority: String,
    pub epoch: u64,
}

impl Route {
    fn succeeds(&self, old: &Self) -> bool {
        self.library == old.library
            && self.installation == old.installation
            && self.scope == old.scope
            && self.generation == old.generation
            && self.epoch > old.epoch
    }
}

pub use crate::{Command, Intent, Key};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Read {
    OwnerPart(TransferCursor),
    Successor,
    Snapshot,
    Changes { base: u64, through: Option<u64> },
    Receipt(Key),
    Verify { key: Key, fingerprint: [u8; 32] },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    Accepted(u64),
    Conflict,
    Denied,
    Uncertain,
    Retry,
}

pub trait Machine: Serialize + DeserializeOwned {
    fn route(&self) -> &Route;
    fn restart(&mut self);
}

pub struct Checkpoint<M> {
    db: Connection,
    marker: std::marker::PhantomData<M>,
}

impl<M: Machine> Checkpoint<M> {
    pub fn open(path: impl AsRef<Path>, initial: &M) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS checkpoint(
          id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL, state BLOB NOT NULL
        ) STRICT",
        )?;
        db.execute(
            "INSERT OR IGNORE INTO checkpoint VALUES(1,1,?)",
            [serde_json::to_vec(initial).map_err(|_| Error::Invalid)?],
        )?;
        let mut checkpoint = Self {
            db,
            marker: std::marker::PhantomData,
        };
        checkpoint.apply(|state| {
            if state.route() != initial.route() {
                return Err(Error::Stale);
            }
            state.restart();
            Ok(())
        })?;
        Ok(checkpoint)
    }

    fn load(db: &Connection) -> Result<M> {
        let (version, data): (i64, Vec<u8>) =
            db.query_row("SELECT version,state FROM checkpoint WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if version != 1 {
            return Err(Error::NewerSchema);
        }
        serde_json::from_slice(&data).map_err(|_| Error::Invalid)
    }

    pub fn state(&self) -> Result<M> {
        Self::load(&self.db)
    }

    pub fn apply<T>(&mut self, step: impl FnOnce(&mut M) -> Result<T>) -> Result<T> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut state = Self::load(&tx)?;
        let effect = step(&mut state)?;
        let data = serde_json::to_vec(&state).map_err(|_| Error::Invalid)?;
        tx.execute("UPDATE checkpoint SET state=? WHERE id=1", params![data])?;
        tx.commit()?;
        Ok(effect)
    }
}
