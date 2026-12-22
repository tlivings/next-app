use super::*;
use rune_notify::Permission;

pub fn check(home: AppHandle<Home>) {
    rune_notify::permission(move |permission| {
        home.update(move |s, _| {
            let _ = s.worker.send(Request::Permission(permission));
        });
    });
}

pub fn enable(worker: mpsc::Sender<Request>) {
    rune_notify::request_permission(move |permission| {
        let _ = worker.send(Request::Permission(permission));
    });
}

impl Home {
    pub fn permission_changed(&mut self, permission: Permission) {
        if self.permission != permission {
            self.permission = permission;
            self.panel.update(move |s, _| s.permission = permission);
        }
        if permission.is_allowed() {
            let _ = self.worker.send(Request::Deliver);
            let worker = self.worker.clone();
            observe(worker, vec![]);
        }
    }
}

pub fn post(notification: gtd_core::Notification) -> bool {
    rune_notify::post(
        &rune_notify::Notification::new(notification.id, "Task reminder").body(notification.title),
    )
}

pub fn dispatch(
    db: &mut impl gtd_core::HostCommands,
    now: i64,
    mut post: impl FnMut(gtd_core::Notification) -> bool,
) -> Result<bool, Error> {
    db.dispatch_reminders(Owner, now, &mut post)
}

pub fn confirm(
    db: &mut impl gtd_core::HostCommands,
    ids: Vec<String>,
    now: i64,
) -> Result<bool, Error> {
    db.confirm_reminders(Owner, &ids, now)
}

fn observe(worker: mpsc::Sender<Request>, requested_removals: Vec<String>) {
    rune_notify::delivered(move |items| {
        let delivered = items.into_iter().map(|item| item.id).collect::<Vec<_>>();
        if !delivered.is_empty() || !requested_removals.is_empty() {
            let _ = worker.send(Request::Observed(gtd_core::NativeReminders::Observed {
                delivered,
                requested_removals,
            }));
        }
    });
}

pub fn withdraw(db: &impl gtd_core::Queries, home: &AppHandle<Home>) -> Result<(), Error> {
    if !db.can_run_shared_jobs()? {
        return Ok(());
    }
    let ids = db.notification_removals(Owner)?;
    if !ids.is_empty() {
        rune_notify::remove(&ids.iter().map(String::as_str).collect::<Vec<_>>());
        home.update(move |s, _| {
            if s.permission.is_allowed() {
                observe(s.worker.clone(), ids);
            }
        });
    }
    Ok(())
}

use gtd_core::alerts::{self, Cursor};
pub struct Destination {
    path: PathBuf,
    preferences: alerts::Preferences,
    cursor: Cursor,
}

impl Destination {
    pub fn load(path: &std::path::Path, settings: &AppHandle<Preferences>, main: bool) -> Self {
        let path = path.with_added_extension("alerts");
        let (preferences, cursor) = std::fs::read(&path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_else(|| {
                (
                    alerts::Preferences {
                        mask: if main { alerts::REMINDER } else { 0 },
                        handle: String::new(),
                    },
                    Cursor::default(),
                )
            });
        let initial = preferences.clone();
        settings.update(move |s, _| {
            s.alert_handle = TextEdit::new(initial.handle.clone());
            s.alerts = initial;
        });
        Self {
            path,
            preferences,
            cursor,
        }
    }

    pub fn main_reminders(&self) -> bool {
        self.preferences.mask & alerts::REMINDER != 0
    }

    fn update(
        &mut self,
        db: &impl gtd_core::Queries,
        prefs: alerts::Preferences,
        now: i64,
    ) -> Result<u8, Error> {
        let status = db.installation_status(Owner)?;
        let mut effective = prefs.clone();
        match status.replica {
            None if db.can_run_shared_jobs()? => effective.mask &= !alerts::REMINDER,
            Some(gtd_core::replication::ReplicaStatus::Ready(report))
                if !status.role.project_only() && report.pending == 0 =>
            {
                ()
            }
            _ => return Err(Error::Stale),
        }
        let (cursor, bits) = db.alert_batch(Owner, &self.cursor, effective, now)?;
        if self.cursor != cursor || self.preferences != prefs {
            let temp = self.path.with_added_extension(id());
            let bytes = serde_json::to_vec(&(&prefs, &cursor)).map_err(|_| Error::Invalid)?;
            use std::{io::Write, os::unix::fs::OpenOptionsExt};
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)
                .map_err(|_| Error::Missing)?;
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .and_then(|_| std::fs::rename(temp, &self.path))
                .map_err(|_| Error::Missing)?;
            self.cursor = cursor;
            self.preferences = prefs;
        }
        Ok(bits)
    }

    pub fn configure(
        &mut self,
        db: &impl gtd_core::Queries,
        prefs: alerts::Preferences,
        now: i64,
        settings: &AppHandle<Preferences>,
    ) {
        let result = self.update(db, prefs, now);
        let saved = self.preferences.clone();
        settings.update(move |s, _| {
            s.alert_status = result
                .is_err()
                .then_some("Couldn’t save. Check sync and try again.");
            if result.is_err() {
                s.alert_handle = TextEdit::new(saved.handle.clone());
            }
            s.alerts = saved;
        });
    }

    pub fn poll(
        &mut self,
        db: &impl gtd_core::Queries,
        now: i64,
        settings: &AppHandle<Preferences>,
    ) {
        if self.preferences.mask == 0 {
            return;
        }
        if let Ok(bits) = self.update(db, self.preferences.clone(), now)
            && bits != 0
            && !rune_notify::post(
                &rune_notify::Notification::new(id(), "Next").body(alerts::message(bits)),
            )
        {
            settings.update(|s, _| s.alert_status = Some("Couldn’t post a notification."));
        }
    }
}
