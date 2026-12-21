use super::*;
use crate::{CommandStatus, Library};
use client::{Client, Response};
use outbox::{Dispatch, Request};
use std::collections::HashSet;
use sync::{Mode, Progress};

#[derive(Debug, Default, PartialEq)]
pub struct SyncReport {
    pub through: u64,
    pub pending: usize,
    pub conflicts: usize,
    pub denied: usize,
    pub uncertain: usize,
}

#[derive(Debug, PartialEq)]
pub enum SyncProgress {
    More,
    Waiting,
    Stopped(Mode),
    Complete(SyncReport),
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Pull,
    Deliver,
    Confirm,
    Finished,
}

pub struct SyncPass {
    route: Route,
    boundary: HashSet<Key>,
    phase: Phase,
}

impl Client {
    pub fn start_pass(&self) -> SyncPass {
        SyncPass {
            route: self.route().clone(),
            boundary: self
                .sync
                .edits
                .iter()
                .filter(|e| {
                    matches!(
                        e.progress,
                        Progress::Local
                            | Progress::Attempted
                            | Progress::Checking
                            | Progress::AwaitingEvidence
                            | Progress::Resolved(Decision::Retry)
                    )
                })
                .map(|e| e.intent.key())
                .collect(),
            phase: Phase::Pull,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum ReplicaStatus {
    Ready(SyncReport),
    Unavailable(Mode),
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncHealth {
    Syncing,
    Synced,
    NotSynced,
    Failed,
}

impl SyncHealth {
    pub fn after_pass(report: &SyncReport) -> Self {
        if report.conflicts > 0 || report.denied > 0 || report.uncertain > 0 {
            Self::Failed
        } else if report.pending > 0 {
            Self::NotSynced
        } else {
            Self::Synced
        }
    }

    /// A persisted queue can disprove a clean pass, but cannot establish one.
    pub fn observed(status: Option<&ReplicaStatus>) -> Option<Self> {
        match status? {
            ReplicaStatus::Ready(report) => match Self::after_pass(report) {
                Self::Synced => None,
                other => Some(other),
            },
            ReplicaStatus::Unavailable(Mode::Snapshot) => Some(Self::NotSynced),
            ReplicaStatus::Unavailable(_) => Some(Self::Failed),
        }
    }

    pub fn recheck(self, status: Option<&ReplicaStatus>) -> Self {
        if self != Self::Synced {
            return self;
        }
        match status {
            None => Self::NotSynced,
            Some(_) => Self::observed(status).unwrap_or(Self::Synced),
        }
    }
}

impl SyncProgress {
    pub fn health(&self) -> SyncHealth {
        match self {
            Self::More => SyncHealth::Syncing,
            Self::Waiting => SyncHealth::NotSynced,
            Self::Stopped(_) => SyncHealth::Failed,
            Self::Complete(report) => SyncHealth::after_pass(report),
        }
    }
}

impl SyncReport {
    pub(super) fn record(&mut self, outcome: CommandStatus) {
        match outcome {
            CommandStatus::Confirmed | CommandStatus::Reviewed => {}
            CommandStatus::Conflict => self.conflicts += 1,
            CommandStatus::Denied => self.denied += 1,
            CommandStatus::Uncertain => self.uncertain += 1,
            CommandStatus::Pending
            | CommandStatus::Reconciling
            | CommandStatus::AwaitingProjection => self.pending += 1,
        }
    }
}

impl SyncPass {
    fn next(&self, c: &mut Client) -> Result<(Phase, Option<Dispatch>)> {
        if self.phase == Phase::Finished || c.route() != &self.route {
            return Err(Error::Stale);
        }
        if !matches!(c.sync.mode(), Mode::Ready | Mode::Snapshot) {
            return Ok((self.phase, None));
        }
        let mut phase = self.phase;
        if phase == Phase::Deliver {
            if c.sync
                .edits
                .iter()
                .any(|e| matches!(e.progress, Progress::Checking | Progress::AwaitingEvidence))
            {
                return Ok((
                    phase,
                    c.poll_matching(|r| matches!(r, Request::Pull(Read::Verify { .. })))?,
                ));
            }
            let push = c.poll_matching(
                |r| matches!(r, Request::Push(i) if self.boundary.contains(&i.key())),
            )?;
            if push.is_some() {
                return Ok((phase, push));
            }
            phase = Phase::Confirm;
        }
        let pull = c.poll_matching(|r| matches!(r, Request::Pull(_)))?;
        Ok((phase, pull))
    }

    pub fn run(
        &mut self,
        db: &mut Library,
        budget: usize,
        mut exchange: impl FnMut(&Dispatch) -> Result<Response>,
    ) -> Result<SyncProgress> {
        for _ in 0..budget {
            let progress = self.step(db, &mut exchange)?;
            if progress != SyncProgress::More {
                return Ok(progress);
            }
        }
        Ok(SyncProgress::More)
    }

    pub fn step(
        &mut self,
        db: &mut Library,
        exchange: impl FnOnce(&Dispatch) -> Result<Response>,
    ) -> Result<SyncProgress> {
        let (phase, dispatch) = db.control(|tx| store::update_metadata(tx, |c| self.next(c)))?;
        self.phase = phase;
        let Some(sent) = dispatch else {
            return Ok(match db.replication_mode()? {
                Mode::Ready | Mode::Snapshot => SyncProgress::Waiting,
                mode => SyncProgress::Stopped(mode),
            });
        };
        let response = match exchange(&sent) {
            Ok(response) => response,
            Err(error) => {
                db.receive_replication(&sent, Response::Unknown)?;
                return Err(error);
            }
        };
        self.accept(db, &sent, response)
    }

    fn accept(
        &mut self,
        db: &mut Library,
        sent: &Dispatch,
        response: Response,
    ) -> Result<SyncProgress> {
        let page_complete = match &response {
            Response::Current(_) | Response::Projects { .. } | Response::Snapshot { .. } => true,
            Response::Changes(page) => page.next == page.through,
            Response::OwnerPage(page) => page.complete(),
            _ => false,
        };
        let interrupted = matches!(response, Response::Unknown | Response::NotDelivered { .. });
        let stopped = matches!(
            response,
            Response::Revoked | Response::HistoryReplaced | Response::StaleEpoch
        );
        if !db.receive_replication(sent, response)? {
            return Err(Error::Stale);
        }
        if interrupted {
            return Ok(SyncProgress::Waiting);
        }
        if stopped {
            return Ok(SyncProgress::Stopped(db.replication_mode()?));
        }
        if !page_complete {
            return Ok(SyncProgress::More);
        }
        if self.phase == Phase::Confirm {
            let report = db.completed_pass(&self.route)?;
            self.phase = Phase::Finished;
            return Ok(SyncProgress::Complete(report));
        }
        self.phase = Phase::Deliver;
        Ok(SyncProgress::More)
    }
}
