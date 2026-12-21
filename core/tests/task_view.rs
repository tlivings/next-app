#[path = "support/focus.rs"]
mod focus;

use gtd_core::{Access::*, task_view::*, *};

fn fixture() -> Library {
    let mut db = Library::open(":memory:").unwrap();
    focus::seed(&mut db);
    db
}

fn inspect(db: &Library, check: impl FnOnce(TaskView<'_>)) {
    let snapshot = db
        .read_snapshot(|q| TaskSnapshot::read(q, Owner, 10_000))
        .unwrap();
    check(snapshot.view(List::All));
}

fn ids<'a>(rows: impl IntoIterator<Item = &'a Task>) -> Vec<&'a str> {
    rows.into_iter().map(|t| t.id.as_str()).collect()
}

/// Isolate the lookup performed by virtual rows from Rune and SQLite timing.
#[test]
#[ignore = "manual task lookup benchmark"]
fn virtual_row_lookup_cost() {
    use std::{hint::black_box, time::Instant};

    for size in [320, 3_200, 32_000] {
        let rows = TaskRows {
            tasks: (0..size)
                .map(|i| Task {
                    id: format!("task-{i:05}"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let start = Instant::now();
        let index = TaskIndex::new(&rows);
        let build = start.elapsed();
        // Resolve 16 adjacent rows at evenly spaced offsets down the list.
        let ids: Vec<_> = (0..100)
            .flat_map(|page| (0..16).map(move |i| page * (size - 16) / 99 + i))
            .map(|i| rows.tasks[i].id.as_str())
            .collect();
        let start = Instant::now();
        for id in &ids {
            black_box(rows.tasks.iter().find(|t| t.id == *id).unwrap());
        }
        let scan = start.elapsed();
        let start = Instant::now();
        for id in &ids {
            black_box(index.get(&rows, id).unwrap());
        }
        eprintln!(
            "{size} tasks, 1600 lookups: scan {scan:?}, indexed {:?}, build {build:?}",
            start.elapsed()
        );
    }
}

fn edit(db: &mut Library, id: &str, edit: Edit, at: i64) {
    db.update(
        Owner,
        Update {
            operation_id: format!("change-{at}"),
            task_id: id.into(),
            edit,
        },
        at,
    )
    .unwrap();
}

#[test]
fn note_facets_use_one_entry_and_the_visible_parent() {
    let mut db = fixture();
    db.append(
        Agent,
        AppendNote {
            operation_id: "agent-update".into(),
            note_id: "estimate".into(),
            body: "Frame estimate".into(),
            task_id: Some("Window".into()),
            sources: vec!["https://example.org/frame".into()],
        },
        10_000,
    )
    .unwrap();
    let notes = db.search_notes(ProjectReader("Kitchen"), "").unwrap();
    assert!(notes.iter().all(|n| n.task_id.as_deref() != Some("Tea")));
    assert!(
        db.note(
            ProjectReader("Kitchen"),
            &db.task_notes(Owner, "Tea").unwrap()[0].id
        )
        .unwrap()
        .is_none()
    );
    inspect(&db, |view| {
        let task = view.action_target("Window").unwrap();
        let group = NoteOrder::default()
            .groups(notes.iter(), |_| "Kitchen")
            .remove(0);
        assert_eq!(group.len(), 2);
        assert_eq!(
            view.note_options(Facet::Author, notes.iter()),
            [
                Filter::Author("local-agent".into()),
                Filter::Author("local-owner".into())
            ]
        );
        let filters = [
            Filter::Author("local-agent".into()),
            Filter::Project("Kitchen".into()),
            Filter::NoteDay(true),
            Filter::Status(NoteStatus::Open),
        ];
        let view = TaskView {
            filters: &filters,
            ..view
        };
        assert!(view.matches_note(group[0], Some(task), "Kitchen", "frame"));
        assert!(!view.matches_note(group[1], Some(task), "Kitchen", "window"));
        assert!(!view.matches_note(group[0], None, "", "frame"));
        let text = copy::conversation(&group, Some("Window"), copy::Format::Markdown);
        assert!(text.starts_with("# Window\n\n### You"));
        assert!(text.ends_with("Frame estimate\n\nhttps://example.org/frame"));
    });
}

#[test]
fn focus_and_filters_do_not_change_sidebar_totals_or_leak_other_projects() {
    let db = fixture();
    let reader = ProjectReader("Kitchen");
    let membership = db.rows(reader, List::All).unwrap();
    let activity = db.activity(Owner, "", None, None, 50).unwrap();
    assert_eq!(ids(&membership), ["Tiles", "Window"]);
    assert!(matches!(
        db.read_snapshot(|q| TaskSnapshot::read(q, reader, 10_000)),
        Err(Error::Denied)
    ));
    assert_eq!(db.rows(reader, List::All).unwrap(), membership);
    assert_eq!(db.activity(Owner, "", None, None, 50).unwrap(), activity);
    inspect(&db, |mut v| {
        assert_eq!(ids(v.visible()), ["Tiles", "Window", "Tea"]);
        assert_eq!(v.count(List::All), 3);
        assert_eq!(v.count(List::History), 1);
        v.focus = Some("Home");
        assert_eq!(v.count(List::Next), 2);
        assert_eq!(v.count(List::History), 0);
        v.query = "  WIND ";
        v.filters = &[
            Filter::Next(true),
            Filter::Notes(true),
            Filter::Assigned(None),
        ];
        assert_eq!(ids(v.visible()), ["Window"]);
        assert_eq!(v.count(List::All), 2);
        assert!(v.action_target("Tea").is_none());
        v.focus = Some("Work");
        assert!(v.visible().next().is_none());
        assert_eq!(v.options(Facet::Project), [Filter::NoProject]);
        v.list = List::History;
        v.filters = &[Filter::NoProject, Filter::Today];
        v.query = "";
        assert_eq!(ids(v.visible()), ["Brief"]);
        assert!(!v.action_target("Brief").unwrap().disposition().editable());
        v.filters = &[Filter::Yesterday];
        assert_eq!(v.timeline().len(), 0);
    });
}

#[test]
fn reminders_count_once_and_selection_respects_disclosure() {
    let mut db = fixture();
    for (id, at) in [("Tea", 9000), ("Window", 10000), ("Tiles", 11000)] {
        edit(
            &mut db,
            id,
            Edit::SetReminder {
                expected_version: 0,
                at_ms: Some(at),
            },
            at,
        );
    }
    edit(&mut db, "Window", Edit::SetNext(false), 12000);
    edit(&mut db, "Tiles", Edit::SetNext(false), 13000);
    inspect(&db, |mut v| {
        v.list = List::Next;
        assert_eq!(ids(v.visible()), ["Tea"]);
        assert_eq!(v.count(List::Next), 2);
        assert_eq!(ids(v.selectable_tasks()), ["Tea", "Window"]);
        assert!(
            v.projection(v.action_target("Window").unwrap())
                .offers
                .settle
                .is_some()
        );
        assert!(v.action_target("Tiles").is_none());
        v.upcoming_open = true;
        assert_eq!(ids(v.selectable_tasks()), ["Tea", "Window", "Tiles"]);
        v.list = List::Reminders;
        assert_eq!(ids(v.visible()), ["Tiles"]);
        assert_eq!(v.count(List::Reminders), 1);
        assert_eq!(ids(v.selectable_tasks()), ["Tiles"]);
        assert!(v.action_target("Window").is_none());
        let task = v.action_target("Tiles").unwrap();
        let future = v.projection(task).offers;
        assert!(future.schedule.is_some() && future.settle.is_none() && !v.can_reorder(task));
        v.focus = Some("Home");
        assert_eq!(v.count(List::Next), 1);
        assert_eq!(ids(v.visible()), ["Tiles"]);
        v.clock_ms = 11000;
        assert_eq!(v.count(List::Reminders), 0);
        assert!(v.visible().next().is_none());
        assert_eq!(v.count(List::Next), 2);
        v.list = List::Next;
        assert_eq!(ids(v.selectable_tasks()), ["Window", "Tiles"]);
    });
}

#[test]
fn checked_slots_allow_inspection_and_reopen() {
    let mut db = fixture();
    let mut kept = vec![];
    inspect(&db, |v| kept = v.checked(|id| id == "Window"));
    edit(&mut db, "Window", Edit::CompleteTask { result: None }, 8);
    let path = Location::Project("Kitchen".into());
    inspect(&db, |v| {
        let mut v = TaskView { kept: &kept, ..v };
        assert_eq!(ids(v.visible()), ["Tiles", "Window", "Tea"]);
        assert_eq!(ids(v.selectable_tasks()), ["Tiles", "Window", "Tea"]);
        let task = v.action_target("Window").unwrap();
        assert!(!task.disposition().editable());
        assert!(
            v.projection(task)
                .offers
                .reopen
                .unwrap()
                .edit(&kept[0])
                .is_some()
        );
        assert_eq!(v.count(List::All), 2);
        v.kept = &[];
        v.scope = Some(&path);
        assert_eq!(ids(v.visible()), ["Tiles"]);
    });
}

#[test]
fn project_sections_hidden_later_and_dropped_actions() {
    let mut db = fixture();
    let revision = db.detail(Owner, "Tiles").unwrap().unwrap().revision;
    edit(
        &mut db,
        "Tiles",
        Edit::SetMaybeLater {
            revision,
            later: true,
        },
        7,
    );
    let revision = db.detail(Owner, "Tea").unwrap().unwrap().revision;
    edit(&mut db, "Tea", Edit::DropTask { revision }, 8);
    inspect(&db, |v| {
        let index = TaskIndex::new(v.data);
        for rows in [
            &v.data.tasks,
            &v.data.later_tasks,
            &v.data.history,
            &v.data.dropped,
        ] {
            assert!(!rows.is_empty());
            for task in rows {
                assert!(std::ptr::eq(index.get(v.data, &task.id).unwrap(), task));
            }
        }
        assert!(index.get(v.data, "missing").is_none());

        let scope = Location::Project("Kitchen".into());
        let mut v = TaskView {
            scope: Some(&scope),
            ..v
        };
        assert_eq!(ids(v.visible()), ["Window"]);
        assert_eq!(ids(v.matching_tasks()), ["Window", "Tiles"]);
        v.query = "til";
        let later = v.projection(v.action_target("Tiles").unwrap());
        assert!(
            later.disposition.editable()
                && later.offers.schedule.is_none()
                && later.offers.toggle_next.is_some()
        );
        v.scope = None;
        v.list = List::Dropped;
        v.query = "";
        let tea = v.action_target("Tea").unwrap();
        let offers = v.projection(tea).offers;
        assert_eq!(
            offers.toggle_next.unwrap().edit(),
            tea.dropped.as_ref().unwrap().restore(true)
        );
        assert!(offers.schedule.is_none() && offers.rename.is_none());
        assert!(
            offers.restore.is_some()
                && offers.toggle_next.is_some()
                && !tea.disposition().editable()
                && !v.can_reorder(tea)
        );
    });
}

#[test]
fn offers_capture_the_read_precondition_and_respect_access() {
    use offers::Audience::{AgentEditor, Reader};
    let mut db = fixture();
    let task = db.detail(Owner, "Tiles").unwrap().unwrap();
    assert!(task.projection(Reader, 10).offers.append_note.is_none());
    let offers = task.projection(AgentEditor, 10).offers;
    assert!(offers.toggle_next.is_none());
    let TaskWrite::Update(update) = offers
        .rename
        .unwrap()
        .command("rename".into(), "New".into())
    else {
        panic!()
    };
    edit(
        &mut db,
        "Tiles",
        Edit::RenameTask {
            expected: task.title.clone(),
            title: "Concurrent".into(),
        },
        11,
    );
    assert!(matches!(
        db.update(Access::Owner, update, 12),
        Err(Error::TitleConflict(_))
    ));
    edit(&mut db, "Tiles", Edit::CompleteTask { result: None }, 13);
    let done = db.detail(Access::Owner, "Tiles").unwrap().unwrap();
    let offers = done.projection(AgentEditor, 14).offers;
    assert!(offers.rename.is_none() && offers.complete.is_none() && offers.append_note.is_some());
}

#[test]
fn updated_and_custom_order_keep_project_sections_and_hidden_slots() {
    let mut db = fixture();
    edit(&mut db, "Window", Edit::SetNext(false), 8);
    db.set_sort(Owner, SortView::All, SortMode::Updated)
        .unwrap();
    inspect(&db, |v| {
        assert_eq!(ids(v.visible()), ["Window", "Tiles", "Tea"]);
        let scope = Location::Project("Kitchen".into());
        let project = TaskView {
            scope: Some(&scope),
            ..v
        };
        assert_eq!(ids(project.visible()), ["Tiles", "Window"]);
        let rows = project.matching_tasks();
        assert!(!project.same_section(rows[0], rows[1]));
    });
    db.execute(
        Owner,
        LibraryWrite::ReorderView(ReorderView {
            operation_id: "reverse".into(),
            view: SortView::All,
            source: MoveSource::One("Tiles".into()),
            anchor: "Window".into(),
            side: Placement::Before,
            visible: vec!["Window".into(), "Tiles".into()],
            mode: SortMode::Updated,
            grouped: true,
        }),
        9,
    )
    .unwrap();
    db.set_sort(Owner, SortView::All, SortMode::Custom).unwrap();
    inspect(&db, |v| {
        assert_eq!(ids(v.visible()), ["Tiles", "Window", "Tea"])
    });
}

#[test]
fn completed_timeline_combines_projects_and_tasks_in_date_order() {
    let mut db = fixture();
    for (id, at) in [("Window", 6), ("Tiles", 7)] {
        edit(&mut db, id, Edit::CompleteTask { result: None }, at);
    }
    db.close_project(
        Owner,
        CloseProject {
            operation_id: "close".into(),
            project_id: "Kitchen".into(),
        },
        8,
    )
    .unwrap();
    inspect(&db, |mut v| {
        v.list = List::History;
        assert_eq!(v.count(List::History), 4);
        v.focus = Some("Home");
        assert_eq!(v.count(List::History), 3);
        let row_ids: Vec<_> = v
            .timeline()
            .into_iter()
            .map(|item| match item {
                Completion::Project(p) => p.id.as_str(),
                Completion::Task(t) => t.id.as_str(),
            })
            .collect();
        assert_eq!(row_ids, ["Kitchen", "Tiles", "Window"]);
        let scope = Location::Project("Kitchen".into());
        let scoped = TaskView {
            scope: Some(&scope),
            ..v
        };
        assert_eq!(scoped.timeline().len(), 2);
        assert_eq!(ids(scoped.visible()), ["Tiles", "Window"]);
    });
}

#[test]
fn assigned_unseen_rows_and_selection_actions_are_scoped() {
    let mut db = fixture();
    let revision = db.detail(Owner, "Window").unwrap().unwrap().revision;
    edit(
        &mut db,
        "Window",
        Edit::SetAssignment {
            revision,
            assignment: Some("Sam".into()),
        },
        9,
    );
    db.append(
        Agent,
        AppendNote {
            operation_id: "progress".into(),
            note_id: "progress-note".into(),
            task_id: Some("Window".into()),
            body: "Ready".into(),
            sources: vec![],
        },
        10,
    )
    .unwrap();
    inspect(&db, |v| {
        let filters = [Filter::Assigned(Some("Sam".into())), Filter::Unseen];
        let mut v = TaskView {
            filters: &filters,
            focus: Some("Home"),
            ..v
        };
        assert_eq!(ids(v.visible()), ["Window"]);
        let selected = v.selectable_tasks();
        let offers = v.selection_offers(&selected);
        let drop = offers.drop_tasks.unwrap();
        assert_eq!(
            drop.commands(&["Tiles".into()].into(), || panic!()),
            Err(Error::Stale)
        );
        let commands = drop
            .commands(&["Window".into()].into(), || "drop".into())
            .unwrap();
        assert_eq!(commands[0].task_id, "Window");
        assert_eq!(
            commands[0].edit,
            Edit::DropTask {
                revision: selected[0].revision
            }
        );
        assert!(offers.edit.is_some() && offers.remove_next.is_some() && offers.restore.is_none());
        v.focus = Some("Work");
        assert!(v.visible().next().is_none());
        assert_eq!(v.options(Facet::Assignment), [Filter::Assigned(None)]);
        for invalid in [vec![], vec![selected[0], selected[0]]] {
            let offers = v.selection_offers(&invalid);
            assert!(
                offers.edit.is_none() && offers.make_next.is_none() && offers.restore.is_none()
            );
        }
        let mut filters = vec![Filter::Project("Kitchen".into()), Filter::Unseen];
        assert!(
            v.view()
                .reconcile(&mut filters, v.focus, v.projects, v.completed)
        );
        assert_eq!(filters, [Filter::Unseen]);
    });
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
}
