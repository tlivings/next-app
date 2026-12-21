use super::*;
use crate::{Commands, SaveResult, TaskWrite};

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Event {
    Save,
    Exercise(Scenario),
    Poll,
    Offline(u64),
    Deliver(usize),
    Duplicate(usize),
    Drop(usize),
    Timeout,
    Restart,
    CrashAuthority,
    Expire,
}
type Schedule = Vec<(usize, Event)>;
fn schedule(mut seed: u64) -> Schedule {
    use Event::*;
    let index = seed as usize;
    let scenario = SCENARIOS[index % SCENARIOS.len()];
    let writer = (index / SCENARIOS.len()) % 2;
    let mut events = vec![
        (0, Save),
        (1, Save),
        (writer, Exercise(scenario)),
        (1 - writer, Save),
        (0, Poll),
        (1, Poll),
    ];
    for _ in 0..36 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let index = (seed >> 32) as usize;
        let event = match (seed >> 16) % 16 {
            0 => Save,
            1..=3 => Poll,
            4 => Offline(seed % 5),
            5..=8 => Deliver(index),
            9 => Duplicate(index),
            10 => Drop(index),
            11 | 12 => Timeout,
            13 => Restart,
            14 => CrashAuthority,
            _ => Expire,
        };
        events.push(((seed >> 63) as usize, event));
    }
    events
}

#[derive(Clone, Debug)]
struct Message {
    peer: usize,
    dispatch: Dispatch,
    reply: Option<Response>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Scenario {
    Move,
    ReorderAll,
    ReorderNext,
    Drop,
    Restore,
    DeleteTask,
    DeleteNote,
    Correct,
    Assign,
    Rename,
    Complete,
    PutBack,
    Later,
    Next,
    Reminder,
    ReminderDay,
    AcknowledgeReminder,
    Review,
}
use Scenario::*;
const SCENARIOS: &[Scenario] = &[
    Move,
    ReorderAll,
    ReorderNext,
    Drop,
    Restore,
    DeleteTask,
    DeleteNote,
    Correct,
    Assign,
    Rename,
    Complete,
    PutBack,
    Later,
    Next,
    Reminder,
    ReminderDay,
    AcknowledgeReminder,
    Review,
];
const PROJECTS: [&str; 2] = [PROJECT, "private"];

fn submit(p: &mut Peer, log: &mut Vec<Intent>, access: Access, scope: &str, write: TaskWrite) {
    let key = Key {
        actor: access.authorize().unwrap().into(),
        operation_id: write.operation_id().into(),
    };
    let project = matches!(access, Access::Agent).then_some(scope);
    assert_eq!(
        Commands::write_task(&mut p.db, access, project, write.clone(), NOW)
            .unwrap()
            .state,
        SaveResult::Pending
    );
    let state = p.state();
    let staged = state.replica().draft(&key).unwrap();
    assert_eq!(
        staged.command,
        Command::ProjectV1 {
            project: scope.into(),
            write
        }
    );
    log.push(staged.clone());
}

fn save(p: &mut Peer, log: &mut Vec<Intent>, id: usize) {
    let count = log.len();
    let (access, write) = if count == 1 {
        let Command::AppendV1(n) = note(&id.to_string()).command else {
            unreachable!()
        };
        (Access::Agent, TaskWrite::Append(n))
    } else {
        let key = if count == 0 {
            id.to_string()
        } else {
            format!("{id}-{count}")
        };
        let Command::CaptureV1(input) = capture(&key).command else {
            unreachable!()
        };
        (
            Access::Owner,
            TaskWrite::Capture {
                input,
                location: Location::Project(PROJECTS[id].into()),
                assignment: None,
                reminder: None,
            },
        )
    };
    submit(p, log, access, PROJECTS[id], write);
}

fn mutate(p: &mut Peer, log: &mut Vec<Intent>, id: usize, case: Scenario) {
    use crate::{
        Access::{Agent, Owner},
        CompletionResult, CorrectNote,
    };
    let project = PROJECTS[id];
    let edit = |op: &str, edit| {
        TaskWrite::Update(Update {
            operation_id: op.into(),
            task_id: "subject".into(),
            edit,
        })
    };
    let mut save = |access, write| submit(p, log, access, project, write);
    let base = match case {
        Move => Edit::MoveTask {
            expected: Location::Project(project.into()),
            destination: Location::Project(PROJECTS[1 - id].into()),
        },
        ReorderAll | ReorderNext => Edit::ReorderTask {
            list: if matches!(case, ReorderAll) {
                List::All
            } else {
                List::Next
            },
            anchor: id.to_string(),
            side: Placement::Before,
        },
        Drop => Edit::DropTask { revision: 1 },
        Restore => {
            save(Owner, edit("drop", Edit::DropTask { revision: 1 }));
            let dropped =
                p.db.detail(Owner, "subject")
                    .unwrap()
                    .unwrap()
                    .dropped
                    .unwrap();
            submit(
                p,
                log,
                Owner,
                project,
                edit("restore", dropped.restore(true)),
            );
            return;
        }
        DeleteTask => {
            return save(
                Owner,
                TaskWrite::Delete(crate::Deletion::Task(crate::DeleteTask {
                    operation_id: "delete".into(),
                    task_id: "subject".into(),
                    revision: 1,
                    notes: vec![],
                })),
            );
        }
        DeleteNote | Correct => {
            let Command::AppendV1(input) = note("subject").command else {
                unreachable!()
            };
            save(Agent, TaskWrite::Append(input));
            return save(
                Owner,
                if matches!(case, Correct) {
                    TaskWrite::Correct(CorrectNote {
                        operation_id: "correct".into(),
                        note_id: "n-subject".into(),
                        revision: 1,
                        body: "Revised".into(),
                    })
                } else {
                    TaskWrite::Delete(crate::Deletion::Note {
                        operation_id: "delete-note".into(),
                        note_id: "n-subject".into(),
                        revision: 1,
                    })
                },
            );
        }
        Assign => Edit::SetAssignment {
            revision: 1,
            assignment: Some("Codex".into()),
        },
        Rename => rename("Measure subject", "Size"),
        Complete => Edit::CompleteTask {
            result: Some(CompletionResult {
                revision: 1,
                next: true,
                body: "Done".into(),
            }),
        },
        PutBack => Edit::PutBack {
            revision: 1,
            body: Some("Waiting".into()),
        },
        Later => Edit::SetMaybeLater {
            revision: 1,
            later: true,
        },
        Next => Edit::SetNext(false),
        Reminder => Edit::SetReminder {
            expected_version: 0,
            at_ms: Some(NOW + 1000),
        },
        ReminderDay => Edit::SetReminderDay {
            expected_version: 0,
            day: "2028-01-15".into(),
        },
        AcknowledgeReminder => {
            save(
                Owner,
                edit(
                    "due",
                    Edit::SetReminder {
                        expected_version: 0,
                        at_ms: Some(NOW - 1),
                    },
                ),
            );
            Edit::AcknowledgeReminder {
                expected_version: 1,
                make_next: true,
            }
        }
        Review => {
            let through = p.db.unseen(Owner).unwrap()[0].sequence;
            submit(
                p,
                log,
                Owner,
                project,
                edit("seen", Edit::AcknowledgeActivity { through }),
            );
            return;
        }
    };
    save(
        if matches!(case, Assign | Rename | Complete) {
            Agent
        } else {
            Owner
        },
        edit("mutation", base),
    );
}

fn check_preview(db: &Library, intent: &Intent) -> Option<Scenario> {
    use crate::{Access::Owner, Deletion};
    let Command::ProjectV1 { project, write } = &intent.command else {
        unreachable!()
    };
    let reader = Access::ProjectReader(project);
    match write {
        TaskWrite::Reorder(_) | TaskWrite::FileNote(..) => None,
        TaskWrite::Capture { input, .. } => {
            assert_eq!(
                db.detail(reader, &input.task_id).unwrap().unwrap().title,
                input.title
            );
            None
        }
        TaskWrite::Append(n) => {
            assert_eq!(db.note(reader, &n.note_id).unwrap().unwrap().body, n.body);
            None
        }
        TaskWrite::Correct(_) => Some(Correct),
        TaskWrite::Delete(d) => {
            assert!(db.deletion_pending(Owner).unwrap());
            match d {
                Deletion::Task(t) => {
                    assert!(db.detail(reader, &t.task_id).unwrap().is_some());
                    Some(DeleteTask)
                }
                Deletion::Note { note_id, .. } => {
                    assert!(db.note(reader, note_id).unwrap().is_some());
                    Some(DeleteNote)
                }
            }
        }
        TaskWrite::Update(u) => Some(match u.edit {
            Edit::MoveTask { .. } | Edit::SetTaskArea { .. } => Move,
            Edit::ReorderTask {
                list: List::All, ..
            } => ReorderAll,
            Edit::ReorderTask {
                list: List::Next, ..
            } => ReorderNext,
            Edit::ReorderTask { .. } => unreachable!(),
            Edit::DropTask { .. } => Drop,
            Edit::RestoreTask { .. } | Edit::ReopenTask { .. } => Restore,
            Edit::SetAssignment { .. } => Assign,
            Edit::RenameTask { .. } => Rename,
            Edit::CompleteTask { .. } => Complete,
            Edit::PutBack { .. } => PutBack,
            Edit::SetMaybeLater { .. } => Later,
            Edit::SetNext(_) => Next,
            Edit::SetReminder { .. } => Reminder,
            Edit::SetReminderDay { .. } => ReminderDay,
            Edit::AcknowledgeReminder { .. } => AcknowledgeReminder,
            Edit::AcknowledgeActivity { .. } | Edit::AcknowledgeEvent { .. } => Review,
        }),
    }
}

#[test]
fn every_scenario_projects_locally_before_dispatch_and_after_restart() {
    for &case in SCENARIOS {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut p = Peer::multi(&f, &mut a, "b");
        seed_subject(&mut a, PROJECTS[0]);
        p.step(&mut a);
        let mut log = vec![];
        save(&mut p, &mut log, 0);
        save(&mut p, &mut log, 0);
        mutate(&mut p, &mut log, 0, case);
        for restart in [false, true] {
            if restart {
                p.restart();
            }
            assert_eq!(check_preview(&p.db, &log[0]), None);
            assert_eq!(check_preview(&p.db, &log[1]), None);
            assert_eq!(check_preview(&p.db, log.last().unwrap()), Some(case));
            if !matches!(case, DeleteTask | DeleteNote) {
                verify_outcome(&p.db, 0, case);
            }
        }
    }
}

fn verify_outcome(db: &Library, id: usize, case: Scenario) {
    let task = db.detail(Access::Owner, "subject").unwrap();
    if matches!(case, DeleteTask) {
        assert!(task.is_none());
        return;
    }
    let task = task.unwrap();
    let expected = if matches!(case, Move) { 1 - id } else { id };
    assert_eq!(task.project_id.as_deref(), Some(PROJECTS[expected]));
    match case {
        Move | DeleteTask => (),
        ReorderAll | ReorderNext => {
            let list = if matches!(case, ReorderAll) {
                List::All
            } else {
                List::Next
            };
            let ids: Vec<_> = db
                .rows(Access::ProjectReader(PROJECTS[id]), list)
                .unwrap()
                .into_iter()
                .map(|t| t.id)
                .collect();
            assert!(
                ids.iter().position(|t| t == "subject").unwrap()
                    < ids.iter().position(|t| t == &id.to_string()).unwrap()
            );
        }
        Drop => assert!(task.dropped.is_some()),
        Restore => assert!(task.dropped.is_none() && task.next && task.revision == 3),
        DeleteNote => assert_eq!(task.note_count, 0),
        Correct => assert_eq!(
            db.note(Access::Owner, "n-subject").unwrap().unwrap().body,
            "Revised"
        ),
        Assign => assert_eq!(task.assigned_to.as_deref(), Some("Codex")),
        Rename => assert_eq!(task.title, "Size"),
        Complete => assert_eq!(task.result.as_deref(), Some("Done")),
        PutBack => assert!(!task.next && task.note_count == 1),
        Later => assert!(task.maybe_later),
        Next => assert!(!task.next),
        Reminder => assert_eq!(task.reminder_ms, Some(NOW + 1000)),
        ReminderDay => assert_eq!(task.reminder_day.as_deref(), Some("2028-01-15")),
        AcknowledgeReminder => assert!(task.reminder_ms.is_none() && task.reminder_version == 2),
        Review => assert!(
            db.unseen(Access::Owner)
                .unwrap()
                .iter()
                .all(|e| e.task_id != "subject")
        ),
    }
}

fn check(
    a: &Library,
    p: &Peer,
    submitted: &[Intent],
    history: &std::collections::BTreeMap<u64, Rows>,
) {
    let state = p.state();
    let s = state.replica();
    let at = s.cursor().unwrap();
    assert!(at <= head(&a.0));
    assert_eq!(state.route().authority, "a");
    a.check_authority().unwrap();
    assert_eq!(s.tasks, history[&at]);
    let visible = s.visible();
    for project in PROJECTS {
        let actual =
            p.db.search_titles(Access::ProjectReader(project), "")
                .unwrap();
        assert_eq!(
            actual.len(),
            visible
                .values()
                .filter(|t| t.details.project_id.as_deref() == Some(project))
                .count()
        );
        for task in actual {
            assert_eq!(visible[&task.id].details.project_id, task.project_id);
            assert_eq!(visible[&task.id].revision, task.revision as u64);
        }
    }
    for i in submitted {
        let key = i.key();
        let status = state.status(&key).unwrap();
        if let Status::Settled(d) = status {
            assert_eq!(d, &lookup(&a.0, &key, Some(i)).unwrap());
            assert_eq!(s.progress(&key), Some(&Progress::Resolved(d.clone())));
        } else {
            assert_eq!(s.draft(&key), Some(i));
        }
    }
}

fn seed_subject(a: &mut Library, project: &str) {
    let Command::CaptureV1(input) = capture("subject").command else {
        unreachable!()
    };
    a.write_task(
        Access::Agent,
        Some(project),
        TaskWrite::Capture {
            input,
            location: Location::Project(project.into()),
            reminder: None,
            assignment: None,
        },
        NOW,
    )
    .unwrap();
}

fn run(template: &Path, events: &Schedule, trace: &mut Vec<String>) {
    use Event::*;
    let f = Fixture::new();
    fs::copy(template, f.path("a")).unwrap();
    let mut a = Library::open_current(f.path("a")).unwrap();
    for name in ["b", "c"] {
        fs::copy(template.with_extension("empty"), f.path(name)).unwrap();
    }
    let mut peers = [Peer::multi(&f, &mut a, "b"), Peer::multi(&f, &mut a, "c")];
    if let Some((id, _)) = events.iter().find(|(_, e)| matches!(e, Exercise(_))) {
        seed_subject(&mut a, PROJECTS[*id]);
    }
    let start = head(&a.0);
    let mut history = std::collections::BTreeMap::from([(start, shared_rows(&a.0, None).unwrap())]);
    for p in &mut peers {
        p.step(&mut a);
    }
    let mut submitted: [Vec<Intent>; 2] = [vec![], vec![]];
    let mut queue: Vec<Message> = vec![];
    for (id, event) in events {
        let id = *id;
        let p = &mut peers[id];
        trace.push(format!("{id} {event:?}"));
        match event {
            Exercise(case) => mutate(p, &mut submitted[id], id, *case),
            Save => save(p, &mut submitted[id], id),
            Poll => {
                if let Some(d) = p.db.poll_replication().unwrap() {
                    assert_eq!(d.route.authority, "a");
                    trace.push(format!("{d:?}"));
                    queue.push(Message {
                        peer: id,
                        dispatch: d,
                        reply: None,
                    });
                }
            }
            Offline(jitter_ms) => {
                if let Some(d) = p.db.poll_replication().unwrap() {
                    trace.push(format!("undelivered {d:?}"));
                    p.receive(
                        &d,
                        Response::NotDelivered {
                            jitter_ms: *jitter_ms,
                        },
                    );
                }
            }
            Timeout => p.timeout(),
            Restart => p.restart(),
            CrashAuthority => reopen(&mut a),
            Expire => {
                a.0.execute("UPDATE host SET floor=?", [head(&a.0)])
                    .unwrap();
            }
            Deliver(n) | Duplicate(n) | Drop(n) if !queue.is_empty() => {
                let index = n % queue.len();
                if matches!(event, Duplicate(_)) {
                    queue.push(queue[index].clone());
                }
                let mut msg = queue.remove(index);
                trace.push(format!("{msg:?}"));
                if !matches!(event, Drop(_)) {
                    if let Some(r) = msg.reply {
                        peers[msg.peer].receive(&msg.dispatch, r);
                    } else {
                        msg.reply = Some(answer(&mut a, &msg.dispatch).unwrap());
                        queue.push(msg);
                    }
                }
            }
            _ => (),
        }
        history
            .entry(head(&a.0))
            .or_insert_with(|| shared_rows(&a.0, None).unwrap());
        for (p, list) in peers.iter().zip(&submitted) {
            check(&a, p, list, &history);
        }
    }
    trace.push("restore delivery, advance clocks, drain B then C twice".into());
    for p in &mut peers {
        p.timeout();
        p.db.resume_replication().unwrap();
        p.drain(&mut a);
    }
    for (p, list) in peers.iter_mut().zip(&submitted) {
        p.drain(&mut a);
        history
            .entry(head(&a.0))
            .or_insert_with(|| shared_rows(&a.0, None).unwrap());
        check(&a, p, list, &history);
        for project in PROJECTS {
            let access = Access::ProjectReader(project);
            for list in [
                List::All,
                List::Next,
                List::History,
                List::Dropped,
                List::Reminders,
                List::MaybeLater,
            ] {
                assert_eq!(
                    p.db.rows(access, list).unwrap(),
                    a.rows(access, list).unwrap()
                );
            }
            assert_eq!(
                p.db.search_notes(access, "").unwrap(),
                a.search_notes(access, "").unwrap()
            );
        }
        for (id, event) in events {
            if let Event::Exercise(case) = event {
                verify_outcome(&p.db, *id, *case);
            }
        }
        assert!(!p.db.deletion_pending(Access::Owner).unwrap());
        assert_eq!(
            p.db.unseen(Access::Owner).unwrap(),
            a.unseen(Access::Owner).unwrap()
        );
        for i in list {
            assert!(matches!(
                p.state().status(&i.key()),
                Some(Status::Settled(Decision::Accepted(_)))
            ));
        }
        assert_eq!(
            p.state().replica().search("measure").len(),
            a.search_titles(Access::Owner, "measure").unwrap().len()
        );
        assert_eq!(
            p.state().replica().search("width").len(),
            a.search_notes(Access::Owner, "width").unwrap().len()
        );
    }
    assert_eq!(
        (head(&a.0) - start) as usize,
        submitted.iter().map(Vec::len).sum::<usize>()
    );
}

fn exercise(seeds: std::ops::Range<u64>, replay: Option<Schedule>) {
    let template = std::env::temp_dir().join(format!(
        "gtd-template-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    {
        let f = Fixture::new();
        drop(f.authority());
        drop(Library::open(template.with_extension("empty")).unwrap());
        fs::rename(f.path("a"), &template).unwrap();
    }
    for seed in seeds {
        let events = replay.clone().unwrap_or_else(|| schedule(seed));
        let mut trace = vec![];
        if let Err(error) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(&template, &events, &mut trace)
        })) {
            let path = format!("target/sync-{seed}.json");
            fs::create_dir_all("target").unwrap();
            let reason = error
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| error.downcast_ref::<&str>().copied());
            fs::write(&path,serde_json::to_vec_pretty(&serde_json::json!({"seed":seed,"initial":"two granted projects, A active, B and C isolated","events":events,"trace":trace,"failure":reason})).unwrap()).unwrap();
            panic!("failed seed {seed}, see {path}");
        }
    }
    fs::remove_file(template.with_extension("empty")).unwrap();
    fs::remove_file(template).unwrap();
}
#[test]
fn smoke() {
    exercise(0..SCENARIOS.len() as u64, None)
}
#[test]
#[ignore = "extended deterministic SQLite simulation"]
fn stress() {
    if let Ok(path) = std::env::var("GTD_SYNC_TRACE") {
        let json: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let seed = json["seed"].as_u64().unwrap();
        exercise(
            seed..seed + 1,
            Some(serde_json::from_value(json["events"].clone()).unwrap()),
        )
    } else if let Ok(seed) = std::env::var("GTD_SYNC_SEED") {
        let seed = seed.parse::<u64>().unwrap();
        exercise(seed..seed + 1, None)
    } else {
        std::thread::scope(|scope| {
            for start in (0..2048).step_by(512) {
                std::thread::Builder::new()
                    .name(format!("sync-{start}"))
                    .spawn_scoped(scope, move || exercise(start..start + 512, None))
                    .unwrap();
            }
        });
    }
}
