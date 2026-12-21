//! Mac-only delivery. The authority owns eligibility, this Mac owns the decision to listen.
mod conversation;
mod ledger;
#[cfg(test)]
mod tests;

use crate::{AppHandle, Preferences, id, now_ms};
use gtd_core::agents::{CodexPoll, Manage};
use gtd_sync::{Device, Result};
use ledger::Ledger;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub enum Status {
    #[default]
    Off,
    Connecting,
    Connected,
    Disconnected,
    CodexClosed,
    Review,
    Paused,
    Limited,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off on this Mac",
            Self::Connecting => "Connecting…",
            Self::Connected => "Connected",
            Self::Disconnected => "Disconnected · retrying",
            Self::CodexClosed => "Disconnected · open Codex to receive questions",
            Self::Paused => "Paused · check access and refresh",
            Self::Review => "Paused · check Codex Recents for an unconfirmed question",
            Self::Limited => "Duplicate or usage limit · question skipped",
        }
    }
}

#[derive(Clone)]
struct Paths {
    db: PathBuf,
    ledger: PathBuf,
    socket: PathBuf,
}

impl Paths {
    fn marker(&self) -> PathBuf {
        self.db.with_added_extension("codex-notifications")
    }
}

pub struct Listener {
    paths: Paths,
    settings: AppHandle<Preferences>,
    enabled: Option<(i64, String)>,
    cancelled: Arc<AtomicBool>,
    job: Option<std::sync::mpsc::Receiver<Status>>,
    status: Status,
}

impl Listener {
    pub fn new(db: &Path, settings: &AppHandle<Preferences>) -> Self {
        #[cfg(not(test))]
        let home = PathBuf::from(std::env::var_os("HOME").expect("Mac home directory"));
        #[cfg(test)]
        let home = db.with_added_extension("mock-home");
        let paths = Paths {
            db: db.into(),
            ledger: home.join(".next-codex"),
            socket: if cfg!(test) {
                home.join("socket")
            } else {
                home.join(".codex/app-server-control/app-server-control.sock")
            },
        };
        let enabled = fs::read_to_string(paths.marker()).ok().and_then(|s| {
            let (client, epoch) = s.split_once(':')?;
            (epoch.len() == 32 && epoch.bytes().all(|b| b.is_ascii_hexdigit()))
                .then_some((client.parse().ok()?, epoch.into()))
        });
        let mut listener = Self {
            paths,
            settings: settings.clone(),
            enabled,
            cancelled: Arc::default(),
            job: None,
            status: Status::Off,
        };
        if listener.enabled.is_some() {
            listener.publish(Status::Connecting);
        }
        listener.poll();
        listener
    }

    fn publish(&mut self, status: Status) {
        if self.status != status {
            self.status = status;
            self.settings.update(move |s, _| s.listener = status);
        }
    }

    pub fn start(&mut self, client: i64, epoch: String) {
        self.stop();
        let path = self.paths.marker();
        let tmp = path.with_added_extension(id());
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .and_then(|mut f| write!(f, "{client}:{epoch}"))
            .and_then(|_| fs::rename(&tmp, path))
            .is_err()
        {
            let _ = fs::remove_file(tmp);
            self.publish(Status::Paused);
            return;
        }
        self.enabled = Some((client, epoch));
        self.cancelled = Arc::default();
        self.publish(Status::Connecting);
        self.poll();
    }

    pub fn before(&mut self, action: &Manage) {
        let Some((client, _)) = self.enabled else {
            return;
        };
        if match action {
            Manage::StopAssignmentEvents => true,
            Manage::Revoke { id, .. }
            | Manage::AssignmentEvents {
                id, enabled: false, ..
            }
            | Manage::CodexNotifications {
                id, enabled: false, ..
            } => *id == client,
            _ => false,
        } {
            self.stop();
        }
    }

    pub fn stop(&mut self) {
        self.cancel();
        match fs::remove_file(self.paths.marker()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => self.publish(Status::Paused),
            _ => self.publish(Status::Off),
        }
    }

    pub fn cancel(&mut self) {
        self.enabled = None;
        self.cancelled.store(true, Ordering::Release);
        // Allow a pending socket read to observe cancellation and interrupt the turn.
        // Never hold up shutdown on a disconnected authority.
        if let Some(job) = self.job.take() {
            let _ = job.recv_timeout(Duration::from_millis(350));
        }
    }

    pub fn acknowledge(&mut self) {
        if self.status == Status::Review
            && self.job.is_none()
            && Ledger::open(&self.paths.ledger)
                .and_then(|db| db.acknowledge())
                .is_ok()
        {
            self.publish(Status::Connecting);
            self.poll();
        }
    }

    pub fn poll(&mut self) {
        if let Some(job) = &self.job {
            let result = match job.try_recv() {
                Ok(status) => status,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Status::Paused,
            };
            self.job = None;
            if self.enabled.is_some() {
                if result == Status::Off {
                    self.stop();
                    return;
                }
                self.publish(result);
            }
        }
        let Some((_, epoch)) = &self.enabled else {
            return;
        };
        if self.status == Status::Review {
            return;
        }
        let epoch = epoch.clone();
        let paths = self.paths.clone();
        let cancelled = self.cancelled.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.job = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(deliver(&paths, &epoch, &cancelled).unwrap_or(Status::Disconnected));
        });
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn deliver(paths: &Paths, epoch: &str, cancelled: &AtomicBool) -> Result<Status> {
    let active = || !cancelled.load(Ordering::Acquire);
    let mut ledger = Ledger::open(&paths.ledger)?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(paths.ledger.join("mac.lock"))?;
    if lock.try_lock().is_err() {
        return Ok(Status::Paused);
    }
    let device = Device::open(paths.db.clone())?;
    let after = ledger.after(epoch)?;
    let poll = device.poll_codex(epoch, after)?;
    match &poll {
        CodexPoll::Disabled => Ok(Status::Off),
        _ if ledger.pending()? => Ok(Status::Review),
        CodexPoll::Idle(head) => {
            if *head > after {
                ledger.advance(epoch, *head)?;
            }
            Ok(if paths.socket.exists() {
                Status::Connected
            } else {
                Status::CodexClosed
            })
        }
        CodexPoll::Assigned {
            sequence,
            operation,
            task_id,
            title,
        } => {
            if !active() {
                return Ok(Status::Off);
            }
            if task_id.is_empty()
                || task_id.len() > 128
                || !task_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                ledger.advance(epoch, *sequence)?;
                return Ok(Status::Paused);
            }
            let Ok(ws) = conversation::connect(&paths.socket) else {
                return Ok(Status::CodexClosed);
            };
            if device.poll_codex(epoch, after)? != poll || !active() {
                return Ok(Status::Paused);
            }
            let event = format!("task.assigned/{operation}");
            if !ledger.reserve(&event, epoch, *sequence, now_ms())? {
                return Ok(Status::Limited);
            }
            let eligible = || {
                device
                    .poll_codex(epoch, after)
                    .is_ok_and(|current| current == poll)
            };
            if conversation::ask(ws, task_id, title, active, eligible).is_err() {
                return Ok(Status::Review);
            }
            ledger.finish(&event)?;
            Ok(Status::Connected)
        }
    }
}
