use super::{AppHandle, Home, Owner, Refresh, Request, refresh_after};

const BATCH: usize = 64;
const INTERVAL_MS: i64 = 15 * 60 * 1000;
const RETRY_MS: i64 = 15 * 1000;
const FAILURE: &str = "Couldn’t run task automation. Will retry.";

enum Schedule {
    Due,
    Deferred(i64),
    Retry(i64),
}

impl Schedule {
    fn ready(&self, now: i64) -> bool {
        match self {
            Self::Due => true,
            Self::Deferred(at) | Self::Retry(at) => now >= *at,
        }
    }
}

pub struct Sweeps {
    now: Box<dyn Fn() -> i64 + Send>,
    schedule: Schedule,
}

impl Sweeps {
    pub fn new(now: impl Fn() -> i64 + Send + 'static) -> Self {
        Self {
            now: Box::new(now),
            schedule: Schedule::Due,
        }
    }

    pub fn poll(&mut self, home: &AppHandle<Home>) {
        let now = (self.now)();
        if self.schedule.ready(now) {
            self.schedule = Schedule::Deferred(now.saturating_add(RETRY_MS));
            home.update(|s, _| {
                if !s.pending
                    && !s.editing()
                    && !s.selection.bulk()
                    && s.lift.is_none()
                    && s.task_action.is_none()
                    && s.replica().is_none()
                {
                    let _ = s.worker.send(Request::Sweep);
                }
            });
        }
    }

    pub fn policy_changed(&mut self) {
        self.schedule = Schedule::Due;
    }

    pub fn run(
        &mut self,
        home: &AppHandle<Home>,
        db: &mut (impl gtd_core::HostCommands + gtd_core::Snapshots),
        startup: bool,
        version: &mut Option<i64>,
    ) {
        let now = (self.now)();
        let result = db.run_maintenance(Owner, now, BATCH);
        self.schedule = match result {
            Ok(n) if n < BATCH => Schedule::Deferred(now.saturating_add(INTERVAL_MS)),
            Ok(_) => Schedule::Deferred(now.saturating_add(RETRY_MS)),
            Err(_) => Schedule::Retry(now.saturating_add(RETRY_MS)),
        };
        if startup || !matches!(result, Ok(0)) {
            let mode = if startup {
                Refresh::Immediate
            } else {
                Refresh::Background
            };
            refresh_after(home, db, mode, version);
        }
        home.update(move |s, _| {
            if s.status == Some(FAILURE) || s.status.is_none() {
                s.status = result.is_err().then_some(FAILURE);
            }
        });
    }
}
