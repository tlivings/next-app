use super::*;

struct Snapshot {
    snapshot: gtd_core::task_view::TaskSnapshot,
    records: Vec<gtd_core::NoteRecord>,
    inactivity: gtd_core::InactivityPolicy,
    automation: gtd_core::AutomationSummary,
    windows: Vec<gtd_core::ReviewWindow>,
    deletion_pending: bool,
    people: Vec<gtd_core::Participant>,
    replica: Result<gtd_core::replication::InstallationStatus, Error>,
}

impl Snapshot {
    fn read(db: &dyn gtd_core::Queries, now: i64) -> Result<Self, Error> {
        Ok(Self {
            snapshot: gtd_core::task_view::TaskSnapshot::read(db, Owner, now)?,
            records: db.search_notes(Owner, "")?,
            inactivity: db.inactivity_policy(Owner)?,
            automation: db.automation_summary(Owner)?,
            windows: db.rediscover(Owner, now)?,
            deletion_pending: db.deletion_pending(Owner)?,
            people: db.participants(Owner)?,
            replica: db.installation_status(Owner),
        })
    }
}

impl Home {
    fn publish_snapshot(&mut self, rows: Snapshot, index: home::RowIndex) {
        let snapshot = rows.snapshot;
        self.update_badge(rows.replica);
        self.people = rows.people;
        self.review.windows = rows.windows;
        self.automation = rows.automation;
        self.inactivity = rows.inactivity;
        self.clock_ms = snapshot.clock_ms;
        self.today = snapshot.today;
        self.yesterday = snapshot.yesterday;
        self.index = index;
        self.data = snapshot.data;
        self.journal.records = rows.records;
        self.org.projects = snapshot.projects;
        self.org.completed = snapshot.completed;
        self.org.areas = snapshot.areas;
        if self.org.completed_project().is_some() && self.list != List::History {
            self.controls.more_open = true;
            self.list = List::History;
            self.kept.clear();
        }
        if self
            .org
            .focus
            .as_ref()
            .is_some_and(|id| !self.org.areas.iter().any(|a| &a.id == id))
        {
            self.org.focus = None;
            self.kept.clear();
        }
    }

    fn update_badge(&mut self, replica: Result<gtd_core::replication::InstallationStatus, Error>) {
        if let Some(health) = &mut self.connection.health
            && health.connection == sync::Connection::Connected
        {
            health.badge = replica.map_or_else(
                |_| health.badge.recheck(None),
                |status| status.health(health.badge),
            );
        }
    }

    pub(super) fn tick(
        &mut self,
        now: i64,
        today: String,
        yesterday: String,
        windows: Result<Vec<gtd_core::ReviewWindow>, Error>,
    ) {
        if let Ok(windows) = windows {
            self.review.windows = windows;
        }
        self.clock_ms = now;
        self.today = today;
        self.yesterday = yesterday;
        if self.list == List::Reminders {
            self.prune_selection();
        }
    }

    fn reconcile_workspace(&mut self, mode: Refresh, deletion_pending: bool) {
        self.reconcile_filters();
        self.find.opened_event = None;
        if self.lift.is_some() {
            self.reconcile_drag();
        }
        self.prune_selection();
        self.sync_conversation();

        if !self.journal.browsing && self.detail().is_none() && !self.editing() {
            self.close_note();
        }
        if let Some(task_actions::TaskAction::Menu { id, .. }) = &self.task_action
            && self.action_target(id).is_none()
        {
            self.task_action = None;
        }
        if let Some((offer, _)) = &self.org.confirmation
            && !self.detail().is_some_and(|t| {
                t.id == offer.task_id
                    && t.location() == offer.expected
                    && t.disposition().editable()
            })
        {
            self.org.confirmation = None;
        }
        const PENDING_DELETE: &str = "Deletion pending confirmation.";
        if !matches!(mode, Refresh::Background)
            || self.status.is_none()
            || self.status == Some(PENDING_DELETE)
            || self.status == Some(REFRESH_FAILED)
        {
            self.status = deletion_pending.then_some(PENDING_DELETE);
        }
    }
}

const REFRESH_FAILED: &str = "Couldn’t refresh tasks. Retrying…";

fn finish_refresh(s: &mut Home, tx: &mut Tx, mode: Refresh, deletion_pending: bool) {
    let dragging = s.lift.is_some();
    s.reconcile_workspace(mode, deletion_pending);
    s.request_search();
    if dragging {
        tx.instant();
    } else if matches!(mode, Refresh::TaskFeedback | Refresh::Next(_)) {
        tx.animated();
    }
}

fn refresh_local(
    home: &AppHandle<Home>,
    db: &impl gtd_core::Snapshots,
    mode: Refresh,
    version: i64,
) -> bool {
    let now = now_ms();
    let result = db.read_snapshot(|db| {
        if db.data_version()? != version {
            return Err(Error::Stale);
        }
        let open = if matches!(mode, Refresh::Next(_)) {
            Some((
                db.rows(Owner, List::All)?,
                db.rows(Owner, List::Next)?,
                db.rows(Owner, List::MaybeLater)?,
                db.automation_summary(Owner)?,
            ))
        } else {
            None
        };
        Ok((
            open,
            gtd_core::task_view::TaskSnapshot::read_unseen(db, Owner)?,
            db.rediscover(Owner, now)?,
            db.deletion_pending(Owner)?,
            db.installation_status(Owner)?,
            db.local_days(now)?,
        ))
    });
    let Ok((open, unseen, windows, deletion_pending, replica, (today, yesterday))) = result else {
        return false;
    };
    let open = open.map(|(tasks, next, later, automation)| {
        let index = gtd_core::task_view::TaskPositions::open(&tasks, &later);
        (tasks, next, later, automation, index)
    });
    home.update(move |s, tx| {
        if let Some((tasks, next, later, automation, index)) = open {
            s.data.tasks = tasks;
            s.data.next_tasks = next;
            s.data.later_tasks = later;
            s.index.tasks.open = index;
            s.automation = automation;
        }
        s.data.unseen = unseen;
        s.review.windows = windows;
        s.clock_ms = now;
        s.today = today;
        s.yesterday = yesterday;
        s.update_badge(Ok(replica));
        finish_refresh(s, tx, mode, deletion_pending);
    });
    true
}

pub(super) fn reload(home: &AppHandle<Home>, db: &impl gtd_core::Snapshots, mode: Refresh) -> bool {
    if let Refresh::Next(version) | Refresh::Attention(version) = mode
        && refresh_local(home, db, mode, version)
    {
        return true;
    }
    let Ok(rows) = db.read_snapshot(|q| Snapshot::read(q, now_ms())) else {
        home.update(|s, _| s.status = Some(REFRESH_FAILED));
        return false;
    };
    // Build indexes off the UI thread, after releasing the read transaction.
    let index = home::RowIndex::new(&rows.snapshot, &rows.records);
    home.update(move |s, tx| {
        let deletion_pending = rows.deletion_pending;
        s.publish_snapshot(rows, index);
        let people = s.people.clone();
        s.panel.update(move |panel, _| panel.people = people);
        finish_refresh(s, tx, mode, deletion_pending);
    });
    true
}

pub(super) fn refresh_external(
    home: &AppHandle<Home>,
    db: &impl gtd_core::Snapshots,
    version: &mut Option<i64>,
) -> bool {
    if let Ok(current) = db.data_version()
        && *version != Some(current)
        && reload(home, db, Refresh::Background)
    {
        *version = Some(current);
        return true;
    }
    false
}

pub(super) fn refresh_outcomes(
    home: &AppHandle<Home>,
    db: &impl gtd_core::Snapshots,
    version: &mut Option<i64>,
    mode: Refresh,
    result: Result<&[gtd_core::Outcome], &Error>,
) {
    match result {
        Ok(rows)
            if rows
                .iter()
                .all(|r| r.changes == gtd_core::Changes::Unchanged) => {}
        Ok(_) => refresh_after(home, db, mode, version),
        Err(_) => refresh_after(home, db, Refresh::Immediate, version),
    }
}

// A local commit does not advance this connection's data_version. Invalidate
// the observed version on read failure so the next background poll retries it.
pub(super) fn refresh_after(
    home: &AppHandle<Home>,
    db: &impl gtd_core::Snapshots,
    mode: Refresh,
    version: &mut Option<i64>,
) {
    if !reload(home, db, mode) {
        *version = None;
    }
}
