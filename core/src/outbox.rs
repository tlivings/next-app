use super::*;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Push(Intent),
    Pull(Read),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dispatch {
    pub route: Route,
    pub attempt: u64,
    pub request: Request,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) owner_format: Option<u8>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Policy {
    pub timeout_ms: u64,
    pub retry_ms: u64,
    pub max_delay_ms: u64,
    pub max_attempts: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Status {
    Queued,
    Sending { attempt: u64, remaining_ms: u64 },
    Delayed(u64),
    Stalled,
    Checking,
    Settled(Decision),
}

impl Status {
    pub(super) fn has_timer(&self) -> bool {
        matches!(self, Self::Delayed(_) | Self::Sending { .. })
    }
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    ReadComplete,
    Accepted(u64),
    Conflict,
    Denied,
    NotDelivered { jitter_ms: u64 },
    Unknown,
    StaleEpoch,
}

#[derive(Debug, PartialEq)]
pub enum Effect {
    Reconcile(Key),
    ResolveAuthority,
    Settled(Key, Decision),
    ReadComplete(Read),
    AccessDenied(Read),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Entry {
    pub(super) request: Request,
    attempts: u32,
    status: Status,
}

impl Entry {
    pub(super) fn unsent(&self, intent: &Intent) -> bool {
        self.attempts == 0 && self.status == Status::Queued
            && matches!(&self.request, Request::Push(saved) if saved == intent)
    }

    fn new(request: Request) -> Self {
        Self {
            request,
            attempts: 0,
            status: Status::Queued,
        }
    }

    fn eligible(&self, queue: &Outbox) -> bool {
        if self.status != Status::Queued {
            return false;
        }
        match &self.request {
            Request::Pull(Read::Successor) => queue.resolving,
            Request::Pull(_) => !queue.resolving,
            Request::Push(intent) => {
                !queue.resolving
                    && intent.after.as_ref().is_none_or(|key| {
                        matches!(
                            queue.status(key),
                            Some(Status::Settled(Decision::Accepted(_)))
                        )
                    })
            }
        }
    }

    fn delay(&mut self, policy: Policy, jitter: u64) {
        if self.attempts >= policy.max_attempts {
            self.status = Status::Stalled;
            return;
        }
        let scale = 1u64 << (self.attempts - 1).min(63);
        self.status = Status::Delayed(
            policy
                .retry_ms
                .saturating_mul(scale)
                .saturating_add(jitter)
                .min(policy.max_delay_ms),
        );
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Outbox {
    route: Route,
    pub(super) policy: Policy,
    pub(super) entries: VecDeque<Entry>,
    serial: u64,
    resolving: bool,
    revoked: bool,
}

impl Outbox {
    pub fn new(route: Route, policy: Policy) -> Self {
        Self {
            route,
            policy,
            entries: VecDeque::new(),
            serial: 0,
            resolving: false,
            revoked: false,
        }
    }

    fn entry(&self, key: &Key) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| matches!(&e.request,Request::Push(i) if i.key()==*key))
    }

    pub fn status(&self, key: &Key) -> Option<&Status> {
        if self.revoked {
            return None;
        }
        self.entry(key).map(|e| &e.status)
    }

    pub fn queue(&mut self, intent: Intent) -> Result<()> {
        if self.revoked {
            return Err(Error::Denied);
        }
        intent.validate()?;
        if let Some(e) = self.entry(&intent.key()) {
            return if e.request == Request::Push(intent) {
                Ok(())
            } else {
                Err(Error::OperationConflict)
            };
        }
        if intent
            .after
            .as_ref()
            .is_some_and(|k| self.entry(k).is_none())
        {
            return Err(Error::BrokenReference);
        }
        self.entries.push_back(Entry::new(Request::Push(intent)));
        Ok(())
    }

    pub fn read(&mut self, read: Read) -> Result<()> {
        if self.revoked {
            return Err(Error::Denied);
        }
        if self.resolving != (read == Read::Successor) {
            return Err(Error::Stale);
        }
        let request = Request::Pull(read);
        if !self.entries.iter().any(|e| e.request == request) {
            self.entries.push_back(Entry::new(request));
        }
        Ok(())
    }

    pub(super) fn retain_reads(&mut self, reads: &[Read]) {
        self.entries.retain(|e| match &e.request {
            Request::Push(_) => true,
            Request::Pull(read) => reads.contains(read),
        });
    }

    pub(super) fn active(&self, dispatch: &Dispatch) -> bool {
        dispatch.route == self.route
            && self.entries.iter().any(|e| {
                matches!(e.status,Status::Sending{attempt,..} if attempt==dispatch.attempt)
                    && e.request == dispatch.request
            })
    }

    pub fn dispatch(&mut self) -> Option<Dispatch> {
        self.dispatch_ready(|_| true)
    }

    pub(super) fn dispatch_ready(&mut self, allow: impl Fn(&Request) -> bool) -> Option<Dispatch> {
        if self.revoked
            || self
                .entries
                .iter()
                .any(|e| matches!(e.status, Status::Sending { .. }))
        {
            return None;
        }
        let index = self
            .entries
            .iter()
            .position(|e| e.eligible(self) && allow(&e.request))?;
        let mut e = self.entries.remove(index)?;
        self.serial += 1;
        e.attempts += 1;
        e.status = Status::Sending {
            attempt: self.serial,
            remaining_ms: self.policy.timeout_ms,
        };
        let dispatch = Dispatch {
            route: self.route.clone(),
            attempt: self.serial,
            request: e.request.clone(),
            owner_format: None,
        };
        self.entries.push_back(e);
        Some(dispatch)
    }

    pub fn advance(&mut self, elapsed_ms: u64) -> Option<Effect> {
        let mut expired = None;
        for entry in &mut self.entries {
            match &mut entry.status {
                Status::Delayed(ms) if *ms <= elapsed_ms => entry.status = Status::Queued,
                Status::Delayed(ms) => *ms -= elapsed_ms,
                Status::Sending {
                    attempt,
                    remaining_ms,
                } => {
                    *remaining_ms = remaining_ms.saturating_sub(elapsed_ms);
                    if *remaining_ms == 0 {
                        expired = Some(*attempt);
                    }
                }
                _ => {}
            }
        }
        expired.and_then(|id| self.reply(id, Reply::Unknown))
    }

    pub fn resume_stalled(&mut self) {
        for e in &mut self.entries {
            if e.status == Status::Stalled {
                e.attempts = 0;
                e.status = Status::Queued;
            }
        }
    }

    pub fn reply(&mut self, attempt: u64, reply: Reply) -> Option<Effect> {
        let index = self
            .entries
            .iter()
            .position(|e| matches!(e.status,Status::Sending{attempt:id,..} if id==attempt))?;
        let e = &mut self.entries[index];
        if reply == Reply::StaleEpoch {
            self.resolving = true;
            e.status = Status::Checking;
            self.entries
                .retain(|e| matches!(e.request, Request::Push(_)));
            return Some(Effect::ResolveAuthority);
        }
        if let Reply::NotDelivered { jitter_ms } = reply {
            e.delay(self.policy, jitter_ms);
            return None;
        }
        match &e.request {
            Request::Pull(read) => {
                let effect = match reply {
                    Reply::ReadComplete => Effect::ReadComplete(read.clone()),
                    Reply::Denied => Effect::AccessDenied(read.clone()),
                    Reply::Unknown => {
                        e.delay(self.policy, 0);
                        return None;
                    }
                    _ => return None,
                };
                self.entries.remove(index);
                Some(effect)
            }
            Request::Push(intent) => {
                let key = intent.key();
                let decision = match reply {
                    Reply::Accepted(pos) => Decision::Accepted(pos),
                    Reply::Denied => Decision::Denied,
                    Reply::Conflict => Decision::Conflict,
                    Reply::Unknown => {
                        e.status = Status::Checking;
                        return Some(Effect::Reconcile(key));
                    }
                    _ => return None,
                };
                e.status = Status::Settled(decision.clone());
                Some(Effect::Settled(key, decision))
            }
        }
    }

    pub fn reconcile(&mut self, route: &Route, key: &Key, decision: Decision) -> Result<()> {
        if self.revoked {
            return Err(Error::Denied);
        }
        if route != &self.route || self.resolving {
            return Err(Error::Stale);
        }
        let e = self
            .entries
            .iter_mut()
            .find(|e| matches!(&e.request,Request::Push(i) if i.key()==*key))
            .ok_or(Error::Missing)?;
        if e.status == Status::Settled(decision.clone()) {
            return Ok(());
        }
        let confirmation = matches!(decision, Decision::Accepted(_))
            && matches!(
                e.status,
                Status::Sending { .. }
                    | Status::Settled(Decision::Uncertain)
                    | Status::Delayed(_)
                    | Status::Stalled
                    | Status::Queued
            );
        if e.status != Status::Checking && !confirmation {
            return Err(Error::Stale);
        }
        if decision == Decision::Retry {
            e.delay(self.policy, 0);
        } else {
            e.status = Status::Settled(decision);
        }
        Ok(())
    }

    pub fn verified_successor(&mut self, route: Route) -> Result<()> {
        if self.revoked || !route.succeeds(&self.route) {
            return Err(Error::Denied);
        }
        self.restart();
        self.route = route;
        self.resolving = false;
        Ok(())
    }

    pub fn recovery(&self) -> Vec<Effect> {
        if self.revoked {
            return vec![];
        }
        if self.resolving {
            return vec![Effect::ResolveAuthority];
        }
        self.entries
            .iter()
            .filter_map(|e| match (&e.request, &e.status) {
                (Request::Push(i), Status::Checking) => Some(Effect::Reconcile(i.key())),
                (Request::Push(i), Status::Settled(d)) => Some(Effect::Settled(i.key(), d.clone())),
                _ => None,
            })
            .collect()
    }

    pub fn revoke(&mut self) {
        self.revoked = true;
        self.restart();
        self.entries.retain(|e| {
            !matches!(
                e.status,
                Status::Settled(Decision::Accepted(_) | Decision::Denied)
            )
        });
    }
}

impl Machine for Outbox {
    fn route(&self) -> &Route {
        &self.route
    }
    fn restart(&mut self) {
        self.entries
            .retain(|e| matches!(e.request, Request::Push(_)));
        for e in &mut self.entries {
            if matches!(e.status, Status::Sending { .. }) {
                e.status = Status::Checking;
            }
        }
    }
}
