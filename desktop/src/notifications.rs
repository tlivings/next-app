use super::*;
use rune_notify::Permission;

pub fn check(home: AppHandle<Home>) {
    rune_notify::permission(move |permission| {
        home.update(move |s, _| s.permission_changed(permission));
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
