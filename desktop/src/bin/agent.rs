use gtd_core::{
    Access::ProjectReader,
    Admission, CaptureTask, Library, List, Queries, Snapshots,
    offers::{self, Audience, Offer},
};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "agent PROJECT_ID list [later|completed|dropped] | assigned NAME | search QUERY | capture OP_ID NEXT TITLE | show TASK_ID | offers TASK_ID | rename TASK_ID OP_ID EXPECTED TITLE | assign TASK_ID OP_ID REVISION NAME | note TASK_ID OP_ID TEXT | complete TASK_ID OP_ID REVISION NEXT RESULT";

fn show_offers(task: &gtd_core::Task, now: i64) {
    let o = task.projection(Audience::AgentEditor, now).offers;
    if let Some(r) = o.rename {
        println!("rename {:?} OP_ID {:?} TITLE", r.task_id, r.args.expected);
    }
    if let Some(a) = o.assign {
        println!("assign {:?} OP_ID {} NAME", a.task_id, a.args.revision);
    }
    if let Some(c) = o.complete {
        println!(
            "complete {:?} OP_ID {} {} RESULT",
            c.task_id, c.args.revision, c.args.next
        );
    }
    if let Some(n) = o.append_note {
        println!("note {:?} OP_ID TEXT", n.task_id);
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let Some((project, command)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let path = gtd::library_path();
    let mut db = Library::open_existing(&path).map_err(|e| {
        format!(
            "Cannot open {} ({e:?}). Open the library in Next first.",
            path.display()
        )
    })?;
    let command: Vec<_> = command.iter().map(String::as_str).collect();
    run(&mut db, project, &command).map_err(|e| match (&command[..], e) {
        (["search", _], gtd_core::Error::Storage(err)) => {
            format!("Search unavailable ({err}). Open this library in the latest Next build first.")
        }
        (_, e) => format!("{e:?}. {USAGE}"),
    })
}

fn run(db: &mut Library, project: &str, command: &[&str]) -> Result<(), gtd_core::Error> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    match *command {
        ["capture", op, next, title] => {
            let task = CaptureTask {
                operation_id: op.into(),
                task_id: format!("agent-{op}"),
                title: title.into(),
                next: next.parse().map_err(|_| gtd_core::Error::Invalid)?,
            };
            let id = task.task_id.clone();
            let outcome = db.agent_commands(Some(project)).execute(
                offers::CaptureOffer::for_collection(Audience::AgentEditor, Some(project))
                    .ok_or(gtd_core::Error::Denied)?
                    .command(task, None),
                now,
            )?;
            if outcome.admission == Admission::Pending {
                eprintln!("Pending {}", outcome.operation_id);
            }
            println!("{id}");
        }
        ["rename", id, op, expected, title] | ["assign", id, op, expected, title] => {
            let write = if command[0] == "rename" {
                Offer {
                    task_id: id,
                    args: offers::Rename { expected },
                }
                .command(op.into(), title.into())
            } else {
                Offer {
                    task_id: id,
                    args: offers::Assign {
                        revision: expected.parse().map_err(|_| gtd_core::Error::Invalid)?,
                    },
                }
                .command(op.into(), Some(title.into()))
            };
            let result = db
                .agent_commands(Some(project))
                .execute_projected(write, now)?;
            println!("{:?} {}", result.admission, result.operation_id);
            if let Some(Ok(Some(task))) = result.projection {
                show_offers(&task, now);
            } else {
                println!("Refresh with list");
            }
        }
        ["note", id, op, body] => {
            let note_id = format!("agent-{op}");
            let write = Offer {
                task_id: id,
                args: offers::Append,
            }
            .command(op.into(), note_id.clone(), body.into(), vec![]);
            let outcome = db.agent_commands(Some(project)).execute(write, now)?;
            match outcome.admission {
                Admission::Accepted {
                    sequence: Some(sequence),
                    revision: Some(revision),
                } => println!(
                    "{:?}",
                    gtd_core::NoteReceipt {
                        note_id,
                        operation_id: outcome.operation_id,
                        sequence,
                        revision
                    }
                ),
                status => println!("{status:?} {} {note_id}", outcome.operation_id),
            }
        }
        ["complete", id, op, revision, next, body] => {
            let write = Offer {
                task_id: id,
                args: offers::Complete {
                    revision: revision.parse().map_err(|_| gtd_core::Error::Invalid)?,
                    next: next.parse().map_err(|_| gtd_core::Error::Invalid)?,
                },
            }
            .command(op.into(), body.into());
            let outcome = db.agent_commands(Some(project)).execute(write, now)?;
            match outcome.admission {
                Admission::Accepted {
                    sequence: Some(sequence),
                    revision: Some(revision),
                } => println!(
                    "{:?}",
                    gtd_core::Change {
                        task_id: id.into(),
                        sequence,
                        revision
                    }
                ),
                status => println!("{status:?} {} {id}", outcome.operation_id),
            }
        }
        _ => return db.read_snapshot(|q| read(q, project, command, now)),
    }
    Ok(())
}

fn read(
    db: &dyn Queries,
    project: &str,
    command: &[&str],
    now: i64,
) -> Result<(), gtd_core::Error> {
    let scope = ProjectReader(project);
    match *command {
        ["list"] | ["list", "later" | "completed" | "dropped"] | ["assigned", _] => {
            let list = match *command {
                ["list", "later"] => List::MaybeLater,
                ["list", "completed"] => List::History,
                ["list", "dropped"] => List::Dropped,
                _ => List::All,
            };
            let info = db.projects(scope)?.pop().ok_or(gtd_core::Error::Missing)?;
            println!("Project {:?}", info.name);
            for task in db.rows(scope, list)? {
                if let ["assigned", name] = *command
                    && !task
                        .assigned_to
                        .as_deref()
                        .is_some_and(|a| a.eq_ignore_ascii_case(name.trim()))
                {
                    continue;
                }
                println!(
                    "{} revision={} next={} notes={} {:?} assigned_to={:?}",
                    task.id,
                    task.revision,
                    task.next,
                    task.note_count,
                    task.title,
                    task.assigned_to
                );
            }
        }
        ["search", query] => {
            let page = db.search(scope, query, None, None, 100)?;
            for hit in page.hits {
                println!(
                    "{:?} {:?} {} {:?} {:?}",
                    hit.group,
                    hit.kind,
                    hit.id,
                    hit.title.unwrap_or_default(),
                    hit.excerpt.unwrap_or_default()
                );
            }
            if page.more {
                println!("More matches available. Refine the search.");
            }
        }
        ["show", id] => {
            let task = db.detail(scope, id)?.ok_or(gtd_core::Error::Missing)?;
            println!("{task:?}");
            for note in db.task_notes(scope, id)? {
                println!("{} {} {:?}", note.local_time, note.actor, note.body);
            }
        }
        ["offers", id] => {
            let task = db.detail(scope, id)?.ok_or(gtd_core::Error::Missing)?;
            show_offers(&task, now);
        }
        _ => return Err(gtd_core::Error::Invalid),
    }
    Ok(())
}
