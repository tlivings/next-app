use super::*;
use crate::{
    Access, AppendNote, CaptureTask, CreateProject, DeleteTask, Deletion, Edit, Library, List,
    Location, Placement, Update,
};
use client::{Client, Response};
use outbox::{Dispatch, Policy, Request, Status};

use std::{fs, path::PathBuf};
use sync::{Mode, Progress};

const PROJECT: &str = "shared";
const NOW: i64 = 1_800_000_000_000;
const BUDGET: usize = 48;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "gtd-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn authority(&self) -> Library {
        let mut a = Library::open(self.path("a")).unwrap();
        for id in [PROJECT, "private"] {
            a.create_project(
                Access::Owner,
                CreateProject {
                    operation_id: format!("create-{id}"),
                    id: id.into(),
                    name: id.into(),
                    area_id: None,
                },
                NOW,
            )
            .unwrap();
        }
        a.0.execute(
            "UPDATE host SET name='a',library='personal',generation='g'",
            [],
        )
        .unwrap();
        for device in ["b", "c"] {
            a.grant_replication(
                Access::Owner,
                PROJECT,
                device,
                &["codex", "second", "local-owner", "local-agent"],
            )
            .unwrap();
        }
        a
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

use authority::{Rows, lookup, position, shared_rows};
fn rows(db: &Connection) -> Result<Rows> {
    shared_rows(db, Some(PROJECT))
}
fn head(db: &Connection) -> u64 {
    position(db).unwrap()
}
fn answer(a: &mut Library, d: &Dispatch) -> Result<Response> {
    a.replication_request(&d.route.installation, d, NOW)
}
fn capture(id: &str) -> Intent {
    Intent {
        actor: "codex".into(),
        command: Command::CaptureV1(CaptureTask {
            operation_id: format!("save-{id}"),
            task_id: id.into(),
            title: format!("Measure {id}"),
            next: true,
        }),
        after: None,
    }
}
fn note(id: &str) -> Intent {
    Intent {
        actor: "second".into(),
        after: Some(capture(id).key()),
        command: Command::AppendV1(AppendNote {
            operation_id: format!("append-{id}"),
            note_id: format!("n-{id}"),
            task_id: Some(id.into()),
            body: format!("Width {id}"),
            sources: vec![],
        }),
    }
}
fn owner(a: &mut Library, id: &str, edit: Edit) -> Result<u64> {
    a.update(
        Access::Owner,
        Update {
            operation_id: format!("owner-{}", head(&a.0)),
            task_id: id.into(),
            edit,
        },
        NOW,
    )?;
    position(&a.0)
}

struct Peer {
    db: Library,
    path: PathBuf,
}
impl Peer {
    fn new(f: &Fixture, name: &str) -> Self {
        let route = Route {
            installation: name.into(),
            authority: "a".into(),
            library: "personal".into(),
            generation: "g".into(),
            epoch: 1,
            scope: PROJECT.into(),
        };
        let path = f.path(name);
        let mut db = Library::open(&path).unwrap();
        db.initialize_replica(
            Access::Owner,
            route,
            PROJECT,
            &handoff::public(1),
            Policy {
                timeout_ms: 10,
                retry_ms: 1,
                max_delay_ms: 5,
                max_attempts: 5,
            },
        )
        .unwrap();
        Self { db, path }
    }
    fn multi(f: &Fixture, a: &mut Library, name: &str) -> Self {
        a.revoke_replication(Access::Owner, name).unwrap();
        let mut grant = a
            .grant_projects(
                Access::Owner,
                &[PROJECT, "private"],
                name,
                &["local-owner", "local-agent"],
            )
            .unwrap();
        grant.route.scope = format!("fixture-{name}");
        a.0.execute(
            "UPDATE project_grants SET scope=? WHERE device=?",
            params![grant.route.scope, name],
        )
        .unwrap();
        let path = f.path(name);
        let mut db = Library::open(&path).unwrap();
        db.initialize_projects(
            Access::Owner,
            grant,
            &handoff::public(1),
            Policy {
                timeout_ms: 10,
                retry_ms: 1,
                max_delay_ms: 5,
                max_attempts: 5,
            },
        )
        .unwrap();
        Self { db, path }
    }
    fn expected(&self, db: &Connection) -> Rows {
        if self.state().replica().projects.is_empty() {
            rows(db).unwrap()
        } else {
            let mut result = rows(db).unwrap();
            result.extend(shared_rows(db, Some("private")).unwrap());
            result
        }
    }
    fn state(&self) -> Client {
        self.db.replication_state().unwrap()
    }
    fn restart(&mut self) {
        self.db = Library::open_current(&self.path).unwrap();
        self.db.restart_replication().unwrap();
    }
    fn save(&mut self, i: Intent) {
        assert_eq!(
            crate::Commands::submit(&mut self.db, Access::Agent, PROJECT, i, NOW).unwrap(),
            crate::SaveResult::Pending
        );
    }
    fn poll(&mut self) -> Dispatch {
        self.db.poll_replication().unwrap().unwrap()
    }
    fn receive(&mut self, d: &Dispatch, r: Response) -> bool {
        self.db.receive_replication(d, r).unwrap()
    }
    fn step(&mut self, a: &mut Library) -> Dispatch {
        let d = self.poll();
        let response = answer(a, &d).unwrap();
        assert!(self.receive(&d, response));
        d
    }
    fn timeout(&mut self) {
        self.db.tick_replication(11).unwrap();
    }
    fn drain(&mut self, a: &mut Library) {
        for _ in 0..BUDGET {
            self.db.tick_replication(5).unwrap();
            let d = self.step(a);
            if matches!(d.request,Request::Pull(Read::Changes{base,..}) if base==head(&a.0))
                && self.state().replica().requests().len() == 1
            {
                let c = self.state();
                if c.replica().visible() != self.expected(&a.0) {
                    continue;
                }
                self.restart();
                assert_eq!(self.state().replica().cursor(), Some(head(&a.0)));
                assert_eq!(self.state().replica().visible(), self.expected(&a.0));
                assert_eq!(self.expected(&self.db.0), self.expected(&a.0));
                return;
            }
        }
        panic!("drain exhausted: {:?}", self.state())
    }
}

#[test]
fn two_stores_commit_and_reply_crashes() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let i = capture("window");
    b.db.0.execute_batch("CREATE TEMP TRIGGER crash AFTER UPDATE ON checkpoint BEGIN SELECT raise(ABORT,'crash'); END").unwrap();
    assert!(b.db.submit(Access::Agent, PROJECT, i.clone(), NOW).is_err());
    b.restart();
    assert!(b.state().replica().visible().is_empty());
    assert_eq!(b.state().status(&i.key()), None);
    b.save(i.clone());
    b.restart();
    assert_eq!(
        b.state().replica().visible()["window"].title,
        "Measure window"
    );
    b.save(note("window"));
    assert_eq!(
        b.db.search(Access::Owner, "Width", None, None, 10)
            .unwrap()
            .hits
            .len(),
        1
    );
    assert!(
        b.db.search_notes(Access::ProjectReader("private"), "Width")
            .unwrap()
            .is_empty()
    );
    let d = b.poll();
    a.0.execute_batch(
        "CREATE TEMP TRIGGER crash AFTER INSERT ON receipts BEGIN SELECT raise(ABORT,'crash'); END",
    )
    .unwrap();
    assert!(answer(&mut a, &d).is_err());
    drop(a);
    let mut a = Library::open_current(f.path("a")).unwrap();
    assert_eq!(head(&a.0), 0);
    assert!(rows(&a.0).unwrap().is_empty());
    let lost = answer(&mut a, &d).unwrap();
    drop(a);
    let mut a = Library::open_current(f.path("a")).unwrap();
    b.restart();
    assert!(matches!(
        answer(&mut a, &d),
        Ok(Response::Decision(Decision::Accepted(1)))
    ));
    b.drain(&mut a);
    assert!(!b.receive(&d, lost));
    assert_eq!(head(&a.0), 2);
    assert_eq!(
        a.search_titles(Access::ProjectReader(PROJECT), "window")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        a.search_notes(Access::ProjectReader(PROJECT), "Width")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        b.state().replica().visible()["window"].notes[0].actor,
        "second"
    );
}

#[test]
fn three_stores_never_need_simultaneous_connectivity() {
    let f = Fixture::new();
    let mut a = f.authority();
    let Command::CaptureV1(secret) = capture("secret").command else {
        unreachable!()
    };
    a.capture_in(
        Access::Owner,
        secret,
        Location::Project("private".into()),
        NOW,
    )
    .unwrap();
    let mut b = Peer::new(&f, "b");
    let mut c = Peer::new(&f, "c");
    let mut calls = vec![];
    for p in [&mut b, &mut c] {
        calls.push(p.step(&mut a).route);
    }
    b.save(capture("door"));
    b.restart();
    assert_eq!(b.state().replica().search("DOOR").len(), 1);
    b.save(note("door"));
    assert_eq!(b.state().replica().search("width").len(), 1);
    assert!(c.state().replica().visible().is_empty());
    assert!(rows(&a.0).unwrap().is_empty());
    for _ in 0..3 {
        calls.push(b.step(&mut a).route);
    }
    drop(b);
    assert_eq!(head(&a.0), 2);
    let unseen = a.unseen(Access::Owner).unwrap();
    assert!(!unseen.is_empty());
    assert!(c.state().replica().visible().is_empty());
    for _ in 0..2 {
        calls.push(c.step(&mut a).route);
    }
    assert!(
        calls
            .iter()
            .all(|r| r.authority == "a" && r.installation != "a")
    );
    c.restart();
    assert_eq!(a.unseen(Access::Owner).unwrap(), unseen);
    let view = c.state().replica().visible();
    assert_eq!(view.len(), 1);
    assert_eq!(view["door"].actor, "codex");
    assert_eq!(view["door"].notes.len(), 1);
    assert_eq!(view["door"].notes[0].actor, "second");
    owner(
        &mut a,
        "door",
        Edit::AcknowledgeActivity {
            through: unseen[0].sequence,
        },
    )
    .unwrap();
    c.drain(&mut a);
    assert_eq!(
        c.state().replica().visible()["door"].seen,
        unseen[0].sequence as u64
    );
}

fn interrupted(p: &mut Peer, d: &Dispatch, r: Response) {
    let before = p.state();
    p.db.0.execute_batch("CREATE TEMP TRIGGER crash AFTER UPDATE ON checkpoint BEGIN SELECT raise(ABORT,'crash'); END").unwrap();
    assert!(matches!(
        p.db.receive_replication(d, r.clone()),
        Err(Error::Storage(_))
    ));
    p.restart();
    assert_eq!(p.state().replica().cursor(), before.replica().cursor());
    assert_eq!(p.state().replica().visible(), before.replica().visible());
    assert!(!p.receive(d, r));
}

#[test]
fn snapshots_pages_and_ranks_publish_atomically() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    let mut c = Peer::new(&f, "c");
    b.step(&mut a);
    b.save(capture("1"));
    b.drain(&mut a);
    let d = c.poll();
    interrupted(&mut c, &d, answer(&mut a, &d).unwrap());
    c.step(&mut a);
    for id in ["2", "3"] {
        b.save(capture(id));
    }
    b.drain(&mut a);
    let d = c.poll();
    let mut future = d.clone();
    future.request = Request::Pull(Read::Changes {
        base: 2,
        through: Some(3),
    });
    let r = answer(&mut a, &future).unwrap();
    assert!(matches!(c.db.receive_replication(&d, r), Err(Error::Stale)));
    assert_eq!(c.state().replica().cursor(), Some(1));
    interrupted(&mut c, &d, answer(&mut a, &d).unwrap());
    c.drain(&mut a);
    let reorder = Edit::ReorderTask {
        list: List::All,
        anchor: "3".into(),
        side: Placement::Before,
    };
    let before = rows(&a.0).unwrap();
    a.0.execute_batch("CREATE TEMP TRIGGER crash AFTER UPDATE ON task_order BEGIN SELECT raise(ABORT,'crash'); END").unwrap();
    assert!(matches!(
        owner(&mut a, "1", reorder.clone()),
        Err(Error::Storage(_))
    ));
    drop(a);
    let mut a = Library::open_current(f.path("a")).unwrap();
    assert_eq!(rows(&a.0).unwrap(), before);
    owner(&mut a, "1", reorder).unwrap();
    let d = c.poll();
    let r = answer(&mut a, &d).unwrap();
    assert!(matches!(&r,Response::Changes(page) if page.groups[0].upserts.len()==3));
    interrupted(&mut c, &d, r);
    c.drain(&mut a);
    assert_eq!(c.state().replica().search("Measure")[0].id, "1");
}

#[test]
fn expired_cursor_checks_receipts_across_snapshot_and_restore() {
    for case in ["before", "after", "missing", "restore"] {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = Peer::new(&f, "b");
        let mut c = Peer::new(&f, "c");
        b.step(&mut a);
        c.step(&mut a);
        c.save(capture("other"));
        c.drain(&mut a);
        a.0.execute("UPDATE host SET floor=1", []).unwrap();
        if case == "restore" {
            a.0.execute("VACUUM INTO ?", [f.path("older").to_str().unwrap()])
                .unwrap();
        }
        let i = capture("draft");
        b.save(i.clone());
        let d = b.poll();
        if case != "before" {
            answer(&mut a, &d).unwrap();
        }
        b.timeout();
        b.step(&mut a);
        assert_eq!(b.state().replica().mode(), &Mode::Snapshot);
        let snap = b.poll();
        let r = answer(&mut a, &snap).unwrap();
        if case == "before" {
            answer(&mut a, &d).unwrap();
        }
        if case == "missing" {
            a.0.execute("UPDATE receipts SET decision=NULL", [])
                .unwrap();
        }
        b.receive(&snap, r);
        assert_eq!(
            b.state().replica().progress(&i.key()),
            Some(&Progress::AwaitingEvidence)
        );
        assert_eq!(
            b.state().replica().search("draft").len(),
            usize::from(case != "before")
        );
        if case == "restore" {
            a = Library::open_current(f.path("older")).unwrap();
            assert_eq!(head(&a.0), 1);
            assert_eq!(b.state().replica().cursor(), Some(2));
            a.0.execute("UPDATE host SET generation='restored'", [])
                .unwrap();
            b.step(&mut a);
            b.restart();
            assert_eq!(b.state().replica().mode(), &Mode::Restore);
            assert!(b.db.poll_replication().unwrap().is_none());
            assert_eq!(b.state().replica().draft(&i.key()), Some(&i));
            assert!(matches!(answer(&mut a, &d), Ok(Response::HistoryReplaced)));
            continue;
        }
        b.drain(&mut a);
        let decision = if case == "missing" {
            Decision::Uncertain
        } else {
            Decision::Accepted(2)
        };
        assert_eq!(b.state().status(&i.key()), Some(&Status::Settled(decision)));
        assert_eq!(
            b.state().replica().draft(&i.key()).is_some(),
            case == "missing"
        );
        assert_eq!(head(&a.0), 2);
    }
}

fn rename(from: &str, to: &str) -> Edit {
    Edit::RenameTask {
        expected: from.into(),
        title: to.into(),
    }
}

#[test]
fn lost_conflict_is_final_and_blocked_dependencies_do_not_starve_reads() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    let mut c = Peer::new(&f, "c");
    b.step(&mut a);
    c.step(&mut a);
    b.save(capture("t"));
    b.drain(&mut a);
    let rename_intent = Intent {
        actor: "codex".into(),
        after: None,
        command: Command::RenameV1 {
            operation_id: "rename".into(),
            task_id: "t".into(),
            expected: "Measure t".into(),
            title: "new".into(),
        },
    };
    b.save(rename_intent.clone());
    owner(&mut a, "t", rename("Measure t", "changed")).unwrap();
    let d = b.poll();
    assert!(matches!(
        answer(&mut a, &d),
        Ok(Response::Decision(Decision::Conflict))
    ));
    b.timeout();
    owner(&mut a, "t", rename("changed", "Measure t")).unwrap();
    assert!(matches!(
        answer(&mut a, &d),
        Ok(Response::Decision(Decision::Conflict))
    ));
    let mut collision = capture("duplicate");
    collision.actor = "second".into();
    c.save(collision);
    c.drain(&mut a);
    b.save(capture("duplicate"));
    b.save(note("duplicate"));
    for n in 0..8 {
        b.save(capture(&format!("other-{n}")));
        b.step(&mut a);
    }
    assert_eq!(
        b.state().status(&rename_intent.key()),
        Some(&Status::Settled(Decision::Conflict))
    );
    b.drain(&mut a);
    assert_eq!(
        b.state().replica().draft(&note("duplicate").key()),
        Some(&note("duplicate"))
    );
    assert_eq!(
        b.state().replica().projection().1,
        [note("duplicate").key()]
    );
    assert_eq!(b.state().replica().search("other").len(), 8);
    assert!(rows(&a.0).unwrap()["duplicate"].notes.is_empty());
}

#[test]
fn pending_append_races_owner_changes() {
    for action in ["complete", "delete", "move"] {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = Peer::new(&f, "b");
        b.step(&mut a);
        b.save(capture("door"));
        b.drain(&mut a);
        b.save(note("door"));
        let sent = b.poll();
        match action {
            "complete" => owner(&mut a, "door", Edit::CompleteTask { result: None }).unwrap(),
            "move" => owner(
                &mut a,
                "door",
                Edit::MoveTask {
                    expected: Location::Project(PROJECT.into()),
                    destination: Location::Project("private".into()),
                },
            )
            .unwrap(),
            _ => a
                .write(|tx| {
                    let before = rows(tx)?;
                    Library::delete_one(
                        tx,
                        Access::Owner,
                        Deletion::Task(DeleteTask {
                            operation_id: "delete".into(),
                            task_id: "door".into(),
                            revision: before["door"].revision as i64,
                            notes: vec![],
                        }),
                        NOW,
                    )?;
                    Ok(head(tx) + 1)
                })
                .unwrap(),
        };
        b.receive(&sent, answer(&mut a, &sent).unwrap());
        b.drain(&mut a);
        let hits = b.state().replica().search("door");
        if action == "complete" {
            assert!(hits[0].completed);
            assert_eq!(hits[0].notes.len(), 1);
        } else {
            assert!(hits.is_empty());
            assert_eq!(
                b.state().replica().draft(&note("door").key()),
                Some(&note("door"))
            );
            assert!(a.search_notes(Access::Owner, "Width").unwrap().is_empty());
        }
    }
}

#[test]
fn revoke_before_dispatch_receipt_or_snapshot_publication() {
    for point in ["send", "lookup", "snapshot", "actor-lookup"] {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = Peer::new(&f, "b");
        b.step(&mut a);
        b.save(capture("door"));
        let push = b.poll();
        if point == "send" {
            a.0.execute("DELETE FROM actor_grants WHERE actor='codex'", [])
                .unwrap();
            b.receive(&push, answer(&mut a, &push).unwrap());
            assert_eq!(head(&a.0), 0);
            assert!(b.state().replica().search("door").is_empty());
            continue;
        }
        answer(&mut a, &push).unwrap();
        b.restart();
        if point == "actor-lookup" {
            let receipt = b.poll();
            let delayed = answer(&mut a, &receipt).unwrap();
            a.0.execute("DELETE FROM actor_grants WHERE actor='codex'", [])
                .unwrap();
            let revoked = answer(&mut a, &receipt).unwrap();
            assert!(matches!(revoked, Response::Decision(Decision::Uncertain)));
            b.receive(&receipt, revoked);
            assert!(!b.receive(&receipt, delayed));
            assert_eq!(
                b.state().status(&capture("door").key()),
                Some(&Status::Settled(Decision::Uncertain))
            );
            b.drain(&mut a);
            assert_eq!(head(&a.0), 1);
            continue;
        }
        if point == "lookup" {
            let receipt = b.poll();
            assert!(matches!(
                receipt.request,
                Request::Pull(Read::Verify { .. })
            ));
            a.0.execute("DELETE FROM grants WHERE id='b'", []).unwrap();
            b.receive(&receipt, answer(&mut a, &receipt).unwrap());
        } else {
            b.drain(&mut a);
            let mut c = Peer::new(&f, "c");
            let snap = c.poll();
            let staged = answer(&mut a, &snap).unwrap();
            a.0.execute("DELETE FROM grants WHERE id='c'", []).unwrap();
            c.db.revoke_replica().unwrap();
            assert!(!c.receive(&snap, staged));
            b = c;
        }
        b.restart();
        assert_eq!(b.state().replica().mode(), &Mode::Revoked);
        assert!(b.state().replica().search("door").is_empty());
        assert!(b.db.poll_replication().unwrap().is_none());
    }
}

fn reopen(db: &mut Library) {
    let path = db.0.path().unwrap().to_owned();
    *db = Library::open_current(path).unwrap();
}

#[path = "schedules.rs"]
mod schedules;

#[path = "handoff.rs"]
mod handoff;

#[test]
fn queued_owner_rename_cannot_block_independent_agent_note_or_bypass_revocation() {
    use crate::TaskWrite;
    for revoke in [false, true] {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = Peer::new(&f, "b");
        b.step(&mut a);
        b.save(capture("door"));
        b.drain(&mut a);
        let rename = |title: &str| Edit::RenameTask {
            expected: "Measure door".into(),
            title: title.into(),
        };
        let edit = TaskWrite::Update(Update {
            operation_id: "rename".into(),
            task_id: "door".into(),
            edit: rename("Replica"),
        });
        b.db.write_task(Access::Owner, None, edit.clone(), NOW)
            .unwrap();
        let Command::AppendV1(input) = note("door").command else {
            unreachable!()
        };
        b.db.write_task(Access::Agent, Some(PROJECT), TaskWrite::Append(input), NOW)
            .unwrap();
        b.restart();
        if revoke {
            a.grant_replication(Access::Owner, PROJECT, "b", &["local-agent"])
                .unwrap();
        } else {
            owner(&mut a, "door", rename("Authority")).unwrap();
        }
        b.drain(&mut a);
        let task = b.db.detail(Access::Owner, "door").unwrap().unwrap();
        assert_eq!(
            task.title,
            if revoke { "Measure door" } else { "Authority" }
        );
        assert_eq!(a.task_notes(Access::Owner, "door").unwrap().len(), 1);
        assert_eq!(
            b.db.write_task(Access::Owner, None, edit, NOW),
            Err(if revoke { Error::Denied } else { Error::Stale })
        );
    }
}

#[path = "mutation_cases.rs"]
mod mutation_cases;

#[path = "owner_cases.rs"]
mod owner_cases;

#[path = "pass_cases.rs"]
mod pass_cases;
