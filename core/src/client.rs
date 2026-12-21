use super::outbox::{Dispatch, Effect, Outbox, Policy, Reply, Request, Status};
use super::sync::{Mode, Page, Progress, Replica, Task};
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Response {
    Current(u64),
    Projects {
        position: u64,
        tasks: Vec<Task>,
        catalog: Vec<ProjectInfo>,
    },
    OwnerPage(OwnerPage),
    Decision(Decision),
    Unknown,
    NotDelivered {
        jitter_ms: u64,
    },
    Snapshot {
        position: u64,
        tasks: Vec<Task>,
    },
    Changes(Page),
    Expired,
    StaleEpoch,
    VerifiedSuccessor(Route),
    HistoryReplaced,
    Revoked,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Client {
    pub(super) sync: Replica,
    pub(super) outbox: Outbox,
}

impl Machine for Client {
    fn route(&self) -> &Route {
        self.sync.route()
    }
    fn restart(&mut self) {
        self.sync.restart();
        self.outbox.restart();
    }
}

impl Client {
    pub fn new(route: Route, policy: Policy) -> Self {
        Self {
            sync: Replica::new(route.clone()),
            outbox: Outbox::new(route, policy),
        }
    }

    pub fn replica(&self) -> &Replica {
        &self.sync
    }
    pub fn status(&self, key: &Key) -> Option<&Status> {
        self.outbox.status(key)
    }

    pub fn save(&mut self, intent: Intent) -> Result<()> {
        self.sync.stage(intent.clone())?;
        self.outbox.queue(intent)
    }

    pub fn revoke(&mut self) {
        self.sync.revoke();
        self.outbox.revoke();
    }

    pub fn tick(&mut self, elapsed_ms: u64) -> Result<()> {
        if let Some(Effect::Reconcile(key)) = self.outbox.advance(elapsed_ms) {
            self.sync.unknown(&key)?;
        }
        Ok(())
    }

    fn next_owner_command(&self) -> Option<Key> {
        self.sync.edits.iter().find_map(|e| {
            let key = e.intent.key();
            let settled = matches!(self.outbox.status(&key), Some(Status::Settled(_)));
            let ready = e.intent.after.as_ref().is_none_or(|k| {
                matches!(
                    self.outbox.status(k),
                    Some(Status::Settled(Decision::Accepted(_)))
                )
            });
            (!settled && ready).then_some(key)
        })
    }

    pub fn poll(&mut self) -> Result<Option<Dispatch>> {
        self.poll_matching(|_| true)
    }

    pub(super) fn poll_matching(
        &mut self,
        allow: impl Fn(&Request) -> bool,
    ) -> Result<Option<Dispatch>> {
        if matches!(self.sync.mode(), Mode::Revoked | Mode::Restore) {
            return Ok(None);
        }
        let reads = self.sync.requests();
        self.outbox.retain_reads(&reads);
        for read in reads {
            self.outbox.read(read)?;
        }
        let next = self
            .sync
            .owner
            .as_ref()
            .and_then(|_| self.next_owner_command());
        let ready = self.sync.mode() == &Mode::Ready && self.sync.stage.is_none();
        let mut dispatch = self.outbox.dispatch_ready(|request| {
            allow(request)
                && match request {
                    Request::Push(i) => ready && next.as_ref().is_none_or(|k| *k == i.key()),
                    Request::Pull(_) => true,
                }
        });
        if let Some(Dispatch {
            route,
            request: Request::Push(intent),
            ..
        }) = &dispatch
        {
            self.sync.attempted(route, &intent.key())?;
        }
        if self.sync.owner.is_some()
            && let Some(d) = &mut dispatch
            && matches!(
                d.request,
                Request::Pull(Read::Changes { .. } | Read::Snapshot)
            )
        {
            d.owner_format = Some(pages::VERSION);
        }
        Ok(dispatch)
    }

    pub fn resume(&mut self) {
        self.outbox.resume_stalled();
    }

    pub fn receive(&mut self, sent: &Dispatch, response: Response) -> Result<bool> {
        if !self.outbox.active(sent) {
            return Ok(false);
        }
        let route = &sent.route;
        let reply = match (&sent.request, response) {
            (request, Response::Unknown) => {
                if let Request::Push(i) = request {
                    self.sync.unknown(&i.key())?;
                }
                Reply::Unknown
            }
            (request, Response::NotDelivered { jitter_ms }) => {
                if let Request::Push(i) = request {
                    self.sync.unknown(&i.key())?;
                    self.sync.receipt(route, &i.key(), Decision::Retry)?;
                }
                Reply::NotDelivered { jitter_ms }
            }
            (_, Response::Revoked) => {
                self.revoke();
                return Ok(true);
            }
            (_, Response::HistoryReplaced) => {
                self.sync.history_replaced(route)?;
                self.outbox.restart();
                return Ok(true);
            }
            (_, Response::StaleEpoch) => {
                self.sync.stale_epoch(route)?;
                Reply::StaleEpoch
            }
            (Request::Pull(Read::Successor), Response::VerifiedSuccessor(next)) => {
                self.sync.verified_successor(next.clone())?;
                self.outbox.verified_successor(next)?;
                return Ok(true);
            }
            (Request::Push(intent), Response::Decision(decision)) => {
                let reply = match decision {
                    Decision::Accepted(pos) => Reply::Accepted(pos),
                    Decision::Conflict => Reply::Conflict,
                    Decision::Denied => Reply::Denied,
                    _ => return Err(Error::Invalid),
                };
                self.sync.receipt(route, &intent.key(), decision)?;
                reply
            }
            (Request::Pull(Read::Verify { key, .. }), Response::Decision(decision)) => {
                self.sync.receipt(route, key, decision.clone())?;
                self.outbox.reconcile(route, key, decision)?;
                Reply::ReadComplete
            }
            (Request::Pull(Read::Changes { base, .. }), Response::Current(position)) => {
                if self.sync.owner.is_none()
                    || *base != position
                    || self.sync.cursor() != Some(position)
                {
                    return Err(Error::Stale);
                }
                Reply::ReadComplete
            }
            (Request::Pull(_), Response::OwnerPage(page)) => {
                self.sync.receive_owner(sent, page)?;
                Reply::ReadComplete
            }
            (Request::Pull(Read::OwnerPart(_)), Response::Expired) => {
                self.sync.stage = None;
                if self.sync.mode() == &Mode::Ready {
                    self.sync.expire(route)?;
                }
                self.outbox.restart();
                return Ok(true);
            }
            (
                Request::Pull(Read::Snapshot),
                Response::Projects {
                    position,
                    tasks,
                    catalog,
                },
            ) => {
                let expected = if self.sync.projects.is_empty() {
                    std::slice::from_ref(&route.scope)
                } else {
                    &self.sync.projects
                };
                if self.sync.owner.is_some() || !catalog.iter().map(|p| &p.id).eq(expected.iter()) {
                    return Err(Error::Denied);
                }
                self.sync.snapshot(route, position, tasks)?;
                self.sync.catalog = catalog;
                Reply::ReadComplete
            }
            (Request::Pull(Read::Snapshot), Response::Snapshot { position, tasks }) => {
                if self.sync.owner.is_some() {
                    return Err(Error::Denied);
                }
                self.sync.snapshot(route, position, tasks)?;
                Reply::ReadComplete
            }
            (Request::Pull(Read::Changes { .. }), Response::Expired) => {
                self.sync.expire(route)?;
                self.outbox.restart();
                return Ok(true);
            }
            (Request::Pull(Read::Changes { .. }), Response::Changes(page)) => {
                if self.sync.owner.is_some() {
                    return Err(Error::Denied);
                }
                let origins: Vec<_> = page
                    .groups
                    .iter()
                    .filter_map(|g| g.origin.clone())
                    .collect();
                self.sync.apply_page(route, page)?;
                for key in origins {
                    if let Some(Progress::Resolved(d @ Decision::Accepted(_))) =
                        self.sync.progress(&key)
                    {
                        self.outbox.reconcile(route, &key, d.clone())?;
                    }
                }
                Reply::ReadComplete
            }
            _ => return Err(Error::Invalid),
        };
        self.outbox.reply(sent.attempt, reply);
        Ok(true)
    }
}
