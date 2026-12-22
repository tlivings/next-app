#[cfg(feature = "host")]
pub mod handoff;
mod pair;
mod push;
#[cfg(feature = "host")]
pub mod shutdown;
mod wire;
pub mod worker;
use gtd_core::{
    Access::Owner,
    Library,
    replication::{ProjectGrant, client::Response, outbox::Dispatch},
};
#[cfg(feature = "host")]
use gtd_core::{
    Admission, Interactive, TaskWrite,
    agents::{CodexPoll, Directory, Manage, Registry},
};
pub use pair::{Device, JoinState, Remote, pairing_code};
#[cfg(feature = "host")]
pub use pair::{DeviceAction, Devices, PairingState, invitation_qr};
#[cfg(feature = "host")]
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    time::{SystemTime, UNIX_EPOCH},
};
use wire::{Channel, Identity};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize)]
enum Request {
    Push {
        route: gtd_core::replication::Route,
        registration: push::Registration,
    },
    #[cfg(feature = "host")]
    CodexPoll {
        library: String,
        epoch: String,
        after: i64,
    },
    #[cfg(feature = "host")]
    Devices {
        library: String,
        action: DeviceAction,
    },
    #[cfg(feature = "host")]
    Agents {
        library: String,
        action: Manage,
    },
    Claim {
        secret: String,
        project: String,
    },
    Grant,
    Exchange(Box<Dispatch>),
    #[cfg(feature = "host")]
    Wait,
    WaitForChange,
    Interrupt,
}

#[derive(Serialize, Deserialize)]
enum Reply {
    PushSaved,
    #[cfg(feature = "host")]
    CodexPoll(CodexPoll),
    #[cfg(feature = "host")]
    Devices(Devices),
    OwnerGrant(gtd_core::replication::Route, [u8; 32]),
    #[cfg(feature = "host")]
    Agents(std::result::Result<Directory, String>),
    Pending,
    Approved(ProjectGrant),
    Answer(Box<Response>),
    Denied,
    Awake,
    Quiet,
    Interrupted,
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

pub fn checked<T>(r: std::result::Result<T, gtd_core::Error>) -> Result<T> {
    r.map_err(|e| format!("{e:?}").into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(feature = "host")]
pub fn random_id() -> Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Randomness unavailable")?;
    Ok(hex(&bytes))
}

impl Device {
    #[cfg(feature = "host")]
    fn local_codex(&self, epoch: &str, after: i64) -> Result<CodexPoll> {
        let registry = checked(Registry::open_existing(&self.db))?;
        checked(registry.poll_codex(self.library()?, Owner, epoch, after))
    }

    #[cfg(feature = "host")]
    pub fn poll_codex(&self, epoch: &str, after: i64) -> Result<CodexPoll> {
        let state = self.state()?;
        if state.paused {
            return Err("Sync paused".into());
        }
        let Some(remote) = state.remote else {
            return self.local_codex(epoch, after);
        };
        let mut channel = Channel::connect(&state.identity, &remote)?;
        channel.send(&Request::CodexPoll {
            library: remote.library,
            epoch: epoch.into(),
            after,
        })?;
        match channel.read()? {
            Reply::CodexPoll(result) => Ok(result),
            _ => Err("Owner access required".into()),
        }
    }

    pub fn library(&self) -> Result<Library> {
        checked(Library::open_current(&self.db))
    }

    #[cfg(feature = "host")]
    pub fn create(&self) -> Result<Library> {
        Self::create_at(&self.db)
    }

    fn create_at(path: &std::path::Path) -> Result<Library> {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)?;
        checked(Library::open(path))
    }

    #[cfg(feature = "host")]
    pub fn submit(&self, write: TaskWrite) -> Result<()> {
        let outcome = checked(self.library()?.execute_outcome(Owner, write.into(), now()))?;
        println!(
            "{}",
            match outcome.admission {
                Admission::Accepted { .. } => "Accepted",
                Admission::Pending => "Pending",
            }
        );
        Ok(())
    }
}

#[cfg(feature = "host")]
impl Device {
    fn agent_action(&self, action: Manage) -> std::result::Result<Directory, String> {
        let mut db = self.library().map_err(|_| "Library unavailable.")?;
        Registry::open(&self.db)
            .and_then(|mut registry| registry.manage_agents(&mut db, Owner, action, now()))
            .map_err(|e| {
                match e {
                    gtd_core::Error::NameTaken => "That handle is already in use.",
                    gtd_core::Error::Invalid => {
                        "Use up to 40 letters, digits, underscores or hyphens."
                    }
                    gtd_core::Error::Stale => "Check the code or refresh expired requests.",
                    gtd_core::Error::ProjectClosed => "Choose an open project.",
                    _ => "Access unavailable. Check the main device.",
                }
                .to_owned()
            })
    }

    pub fn manage_agents(&self, action: Manage) -> Result<Directory> {
        let state = self.state()?;
        let Some(remote) = state.remote else {
            return Ok(self.agent_action(action)?);
        };
        let mut channel = Channel::connect(&state.identity, &remote)?;
        channel.send(&Request::Agents {
            library: remote.library,
            action,
        })?;
        match channel.read()? {
            Reply::Agents(result) => Ok(result?),
            _ => Err("A whole-library owner connection is required.".into()),
        }
    }
}
