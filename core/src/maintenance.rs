use crate::*;

impl Library {
    fn schedule_jobs(&self, access: Access) -> Result<bool> {
        if !matches!(access, Access::Owner) {
            return Err(Error::Denied);
        }
        self.can_run_shared_jobs()
    }

    pub fn run_maintenance(&mut self, access: Access, now: i64, limit: usize) -> Result<usize> {
        if !self.schedule_jobs(access)? {
            return Ok(0);
        }
        let expired = self.expire_dropped(access, now, limit)?;
        let completed = self.expire_completed(now, limit - expired)?;
        let tasks = self.inactivity_candidates(access, now, limit)?;
        let count = tasks.len() + expired + completed;
        for input in tasks {
            match self.apply_inactivity(access, input, now) {
                Ok(_) | Err(Error::Stale) => (),
                Err(e) => return Err(e),
            }
        }
        Ok(count)
    }

    pub fn dispatch_reminders(
        &mut self,
        access: Access,
        now: i64,
        post: &mut dyn FnMut(Notification) -> bool,
    ) -> Result<bool> {
        if !self.schedule_jobs(access)? {
            return Ok(false);
        }
        let mut changed = false;
        for command in self.due_reminders(access, now)? {
            let notification = match self.deliver_reminder(access, &command, now) {
                Ok(Some(n)) => n,
                Ok(None) | Err(Error::Stale | Error::Missing) => continue,
                Err(e) => return Err(e),
            };
            changed = true;
            if !post(notification) {
                break;
            }
        }
        Ok(changed)
    }

    pub fn confirm_reminders(&mut self, access: Access, ids: &[String], now: i64) -> Result<bool> {
        if !self.schedule_jobs(access)? {
            return Ok(false);
        }
        let mut changed = false;
        for id in ids {
            changed |= self.confirm_delivery(access, id, now)?;
        }
        Ok(changed)
    }

    pub fn withdraw_reminders(
        &mut self,
        access: Access,
        remove: &mut dyn FnMut(&[&str]),
    ) -> Result<()> {
        if !self.schedule_jobs(access)? {
            return Ok(());
        }
        let ids = self.notification_removals(access)?;
        if !ids.is_empty() {
            remove(&ids.iter().map(String::as_str).collect::<Vec<_>>());
            self.removal_requested(access, &ids)?;
        }
        Ok(())
    }
}
