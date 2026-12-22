use super::*;
use gtd_core::CaptureTask;
use rune::{Env, KeyEvent, Mods, Runtime};
use std::time::{Duration, Instant};

fn fixture_apps(path: PathBuf) -> (App<Home>, App<CapturePanel>, App<Preferences>) {
    apps_with_sweeps(path, None)
}

fn apps(path: PathBuf) -> (App<Home>, App<CapturePanel>) {
    let (home, capture, _) = fixture_apps(path);
    (home, capture)
}

fn until<S: 'static>(rt: &mut Runtime<S>, ready: impl Fn(&S) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(&rt.state) {
        assert!(Instant::now() < deadline, "worker did not respond");
        std::thread::yield_now();
        rt.frame(1. / 60.);
    }
    rt.frame(1. / 60.);
}

fn click<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

#[test]
fn notification_settings_are_local_and_persist() {
    let path = std::env::temp_dir().join(id());
    Library::open(&path).unwrap();
    let (home, _panel, settings) = fixture_apps(path.clone());
    let _tasks = home.headless_runtime(SIZE, Env::default());
    let mut rt = settings.headless_runtime(SETTINGS, Env::default());
    until(&mut rt, |s| s.alerts.mask == 4);
    rt.state.alert_handle = TextEdit::new("@Alex");
    click(&mut rt, "alerts-4");
    until(&mut rt, |s| {
        s.alerts.mask == 0 && path.with_added_extension("alerts").is_file()
    });
    let (home, _panel, settings) = fixture_apps(path.clone());
    let _tasks = home.headless_runtime(SIZE, Env::default());
    let mut rt = settings.headless_runtime(SETTINGS, Env::default());
    until(&mut rt, |s| s.alerts.handle == "alex");
    assert_eq!(rt.state.alerts.mask, 0);
    click(&mut rt, "alert-handle");
    assert_eq!(rt.state.alert_handle.text, "alex");
    assert_eq!(rt.state.alerts.mask, 0);
}

#[test]
fn appearance_updates_all_windows_and_survives_restart() {
    use rune::ColorScheme::{Dark, Light, System};
    let path = std::env::temp_dir().join(id());
    Library::open(&path).unwrap();
    let mut expected = System;
    for (key, mode) in [
        ("appearance-dark", Dark),
        ("appearance-light", Light),
        ("appearance-system", System),
    ] {
        let (home, panel, settings) = fixture_apps(path.clone());
        let mut tasks = home.headless_runtime(SIZE, Env::default());
        let mut quick = panel.headless_runtime(PANEL, Env::default());
        let mut rt = settings.headless_runtime(SETTINGS, Env::default());
        rt.frame(0.);
        assert_eq!(tasks.state.appearance, expected);
        assert_eq!(quick.state.appearance, expected);
        assert_eq!(rt.state.appearance.mode, expected);
        click(&mut rt, key);
        assert_eq!(rt.state.appearance.mode, mode);
        until(&mut tasks, |s| s.appearance == mode);
        until(&mut quick, |s| s.appearance == mode);
        assert_eq!(appearance::dark(mode, true), mode != Light);
        assert_eq!(appearance::dark(mode, false), mode == Dark);
        expected = mode;
    }
    assert_eq!(
        appearance::Appearance::load(path.with_added_extension("appearance"), |_| {}).mode,
        System
    );
    let mut invalid =
        appearance::Appearance::load(path.join("missing"), |_| panic!("must not apply"));
    invalid.select(Dark);
    assert!(invalid.failed);
    assert_eq!(invalid.mode, System);
}

#[test]
fn capture_cancel_retry_and_reopen() {
    let root = std::env::temp_dir().join(id());
    std::fs::write(&root, "block directory creation").unwrap();
    let path = root.join("test.db");
    let (home, capture) = apps(path.clone());
    let mut list = home.headless_runtime(SIZE, Env::default());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    list.frame(0.);
    panel.frame(0.);
    click(&mut list, "open");
    panel.frame(0.);
    panel.key(Key::Text("Call Sam".into()).into());
    panel.frame(0.016);
    panel.key(Key::Enter.into());
    panel.frame(0.016);
    until(&mut panel, |s| !s.busy);
    assert!(panel.state.error.is_some());
    assert_eq!(panel.state.title.text, "Call Sam");
    let task_id = panel.state.draft.attempt().unwrap().task_id.clone();
    std::fs::remove_file(&root).unwrap();
    panel.key(Key::Enter.into());
    panel.frame(0.016);
    panel.key(Key::Enter.into());
    panel.frame(0.016);
    until(&mut panel, |s| !s.busy);
    assert_eq!(panel.state.title.text, "");
    until(&mut list, |s| s.data.tasks.len() == 1);
    assert_eq!(list.state.data.tasks[0].id, task_id);
    click(&mut list, "open");
    panel.frame(0.);
    panel.key(Key::Text("Discard".into()).into());
    panel.frame(0.016);
    panel.key(Key::Escape.into());
    panel.frame(0.016);
    assert_eq!(panel.state.title.text, "");
    assert!(!panel.state.busy);
    click(&mut list, "open");
    panel.frame(0.);
    panel.key(Key::Text("Buy tea".into()).into());
    panel.frame(0.016);
    panel.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    panel.frame(0.016);
    until(&mut panel, |s| !s.busy);
    until(&mut list, |s| s.data.tasks.len() == 2);
    drop((list, panel));
    let (home, _capture) = apps(path.clone());
    let mut list = home.headless_runtime(SIZE, Env::default());
    until(&mut list, |s| s.status.is_none());
    assert_eq!(list.state.data.tasks.len(), 2);
    let tea = &list.state.data.tasks[0];
    assert_eq!(tea.title, "Buy tea");
    let tea_key = format!("task-{}", tea.id);
    let sam_key = format!("task-{task_id}");
    assert!(list.find(&sam_key).is_some());
    click(&mut list, "next");
    assert!(list.find(&tea_key).is_some());
    assert!(list.find(&sam_key).is_none());
    click(&mut list, "all");
    click(&mut list, &format!("next-{task_id}"));
    until(&mut list, |s| !s.pending);
    assert!(list.state.data.tasks[1].next);
    assert_eq!(list.state.selection.focus.as_ref(), Some(&task_id));
    list.key(KeyEvent {
        key: Key::Up,
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    list.frame(0.016);
    until(&mut list, |s| !s.pending);
    assert!(!list.state.data.tasks[1].next);
    click(&mut list, "next");
    click(&mut list, &tea_key.replace("task-", "done-"));
    until(&mut list, |s| !s.pending);
    assert!(list.find(&tea_key).is_some());
    assert!(list.find(&tea_key.replace("task-", "checked-")).is_some());
    open_more_list(&mut list, "history");
    assert!(list.find("today").is_some());
    assert!(list.find(&tea_key).is_some());
    click(&mut list, &tea_key);
    assert!(list.find("details").is_some());
    assert!(list.find("created-date").is_some());
    list.key(Key::Escape.into());
    list.frame(0.016);
    assert!(list.find("details").is_none());
    click(&mut list, "all");
    click(&mut list, &sam_key);
    click(&mut list, "rename");
    list.key(Key::Text("Call Sam tomorrow".into()).into());
    list.frame(0.016);
    let mut other = Library::open(&path).unwrap();
    other
        .update(
            Owner,
            Update {
                operation_id: id(),
                task_id: task_id.clone(),
                edit: gtd_core::Edit::RenameTask {
                    expected: "Call Sam".into(),
                    title: "Call Pat".into(),
                },
            },
            200,
        )
        .unwrap();
    click(&mut list, "confirm");
    until(&mut list, |s| !s.pending);
    let d = list.state.draft.as_ref().unwrap();
    assert_eq!(d.edit.conflict.as_deref(), Some("Call Pat"));
    assert_eq!(d.text.text, "Call Sam tomorrow");
    click(&mut list, "confirm");
    until(&mut list, |s| !s.pending);
    assert_eq!(
        other.detail(Owner, &task_id).unwrap().unwrap().title,
        "Call Sam tomorrow"
    );
    click(&mut list, "task-note");
    enter(&mut list, "Booked");
    click(&mut list, "send-note");
    until(&mut list, |s| !s.pending);
    assert!(!list.state.detail().unwrap().next);
    click(&mut list, &format!("done-{task_id}"));
    until(&mut list, |s| !s.pending);
    assert!(list.state.data.history[0].result.is_none());
    assert_eq!(other.task_notes(Owner, &task_id).unwrap()[0].body, "Booked");
    drop(other);
    drop((list, _capture));
    let db = Library::open(&path).unwrap();
    assert_eq!(db.rows(Owner, List::History).unwrap().len(), 2);
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_the_dialog_header_requests_a_window_drag() {
    let (_, capture) = apps(":memory:".into());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    panel.frame(0.);
    let (x, y) = panel.find("drag").unwrap();
    panel.pointer_down(x, y);
    assert_eq!(
        panel.take_titlebar_action(),
        Some(rune::TitlebarAction::Drag)
    );
    panel.pointer_up(x, y);
    let (x, y) = panel.find("title").unwrap();
    panel.pointer_down(x, y);
    assert_eq!(panel.take_titlebar_action(), None);
}

#[test]
fn click_inspects_movement_reorders_and_escape_cancels() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    for title in ["Tea", "Sam", "Pat"] {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: title.into(),
                title: title.into(),
                next: true,
            },
            1,
        )
        .unwrap();
    }
    let (home, _capture) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Sam");
    assert!(rt.find("details").is_some());
    rt.frame(0.25);
    click(&mut rt, "next-Sam");
    until(&mut rt, |s| !s.pending);
    assert!(!rt.state.detail().unwrap().next);
    click(&mut rt, "next-Sam");
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "close");
    assert!(rt.find("details").is_none());
    let (x, y) = rt.find("task-Pat").unwrap();
    let (_, bottom) = rt.find("task-Tea").unwrap();
    for cancel in [true, false] {
        rt.pointer_down(x, y);
        rt.pointer_move(x + 2., y + 2.);
        rt.frame(0.016);
        assert!(rt.state.lift.is_none());
        rt.pointer_move(x, bottom);
        rt.frame(0.016);
        assert!(rt.state.lift.is_some());
        if cancel {
            rt.key(Key::Escape.into());
            rt.frame(0.016);
        }
        rt.pointer_up(x, bottom);
        rt.frame(0.016);
        until(&mut rt, |s| !s.pending);
        assert!(rt.state.lift.is_none());
        assert!(rt.find("details").is_none());
        let index = if cancel { 0 } else { 2 };
        assert_eq!(db.rows(Owner, List::All).unwrap()[index].id, "Pat");
    }
    click(&mut rt, "next");
    assert_eq!(rt.state.data.next_tasks[0].id, "Pat");
    click(&mut rt, "task-Pat");
    rt.key(KeyEvent {
        key: Key::Down,
        mods: Mods {
            alt: true,
            ..Mods::default()
        },
    });
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.rows(Owner, List::Next).unwrap()[1].id, "Pat");
    assert_eq!(rt.state.detail().unwrap().id, "Pat");
    drop((rt, db, _capture));
    std::fs::remove_file(path).unwrap();
}

fn enter(rt: &mut Runtime<Home>, value: &str) {
    rt.key(Key::Text(value.into()).into());
    rt.frame(0.016);
}

#[test]
fn task_note_return_keeps_focus_and_separates_drafts() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    for title in ["Kitchen", "Garden"] {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: title.into(),
                title: title.into(),
                next: false,
            },
            1,
        )
        .unwrap();
    }
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 2);
    click(&mut rt, "task-Kitchen");
    click(&mut rt, "task-note");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(!rt.state.pending);
    enter(&mut rt, "Keep this");
    click(&mut rt, "task-Garden");
    click(&mut rt, "task-note");
    enter(&mut rt, "Plant mint");
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    enter(&mut rt, "Water daily");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    let notes = db.task_notes(Owner, "Garden").unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[1].body, "Plant mint");
    assert_eq!(notes[0].body, "Water daily");
    click(&mut rt, "task-Kitchen");
    click(&mut rt, "task-note");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    enter(&mut rt, "Next thought");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    let notes = db.task_notes(Owner, "Kitchen").unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[1].body, "Keep this");
    assert_eq!(notes[0].body, "Next thought");
    assert!(db.rows(Owner, List::History).unwrap().is_empty());
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn task_note_history_follows_the_latest_save_as_the_field_grows() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime((1020., 680.), Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Window");
    click(&mut rt, "task-note");
    for i in 1..=8 {
        enter(&mut rt, &format!("Update {i}"));
        rt.key(Key::Enter.into());
        rt.frame(0.016);
    }
    until(&mut rt, |s| !s.pending);
    enter(&mut rt, &"Measure the opening again. ".repeat(5));
    rt.frame(0.5);
    let notes = db.task_notes(Owner, "Window").unwrap();
    assert_eq!(notes[0].body, "Update 8");
    let [_, y, _, h] = rt.presented(&format!("note-{}", notes[0].id)).unwrap().0;
    let [_, top, _, height] = rt.presented("details-scroll").unwrap().0;
    assert!(
        y >= top && y + h <= top + height + 1.,
        "{y} + {h} outside {top} + {height}"
    );
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn rename_draft_reopens_without_overwriting_a_new_title() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let task = db.detail(Owner, "Window").unwrap().unwrap();
    let draft = gtd_core::edit_draft::TitleDraft::new(&task);
    db.checkpoint_editors(
        Owner,
        &[gtd_core::edit_draft::EditorDraft::Title(
            draft,
            "My edit".into(),
        )],
    )
    .unwrap();
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Window".into(),
            edit: gtd_core::Edit::RenameTask {
                expected: task.title,
                title: "Remote".into(),
            },
        },
        now_ms(),
    )
    .unwrap();
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.draft.is_some());
    assert_eq!(rt.state.draft.as_ref().unwrap().text.text, "My edit");
    click(&mut rt, "confirm");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        rt.state.draft.as_ref().unwrap().edit.conflict.as_deref(),
        Some("Remote")
    );
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(!rt.state.pending);
    assert_eq!(db.detail(Owner, "Window").unwrap().unwrap().title, "Remote");
    click(&mut rt, "confirm");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.detail(Owner, "Window").unwrap().unwrap().title,
        "My edit"
    );
    drop((db, rt));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn task_note_delayed_save_keeps_later_typing_and_retries_the_same_write() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let (worker, requests) = mpsc::channel();
    rt.update(move |s, _| s.worker = worker);
    click(&mut rt, "task-Window");
    click(&mut rt, "task-note");
    for body in ["One", "Two"] {
        enter(&mut rt, body);
        rt.key(Key::Enter.into());
        rt.frame(0.016);
    }
    enter(&mut rt, "Three");
    let next = || loop {
        match requests.try_recv().unwrap() {
            Request::Editors(_) => continue,
            Request::Note(id, write) => break (id, write.operation_id().to_owned()),
            _ => panic!("expected a note"),
        }
    };
    let first = next();
    let second = next();
    assert_ne!(first, second);
    rt.update(move |s, tx| s.note_saved(&first.1, Ok(first.0), tx));
    assert!(rt.state.pending);
    rt.update(|s, tx| s.note_saved("obsolete", Err(Error::Missing), tx));
    assert!(rt.state.pending);
    let retry = second.1.clone();
    rt.update(move |s, tx| s.note_saved(&retry, Err(gtd_core::Error::Uncertain), tx));
    rt.frame(0.016);
    let draft = rt.state.journal.task_draft("Window").unwrap();
    assert_eq!(draft.body.text, "Two");
    assert!(draft.error.is_some());
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert_eq!(next(), second);
    rt.update(move |s, tx| s.note_saved(&second.1, Ok(second.0), tx));
    assert_eq!(
        rt.state.journal.task_draft("Window").unwrap().body.text,
        "Three"
    );
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn linked_notes_and_standalone_notes_survive_restart_and_search() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.capture(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "kitchen".into(),
            title: "Measure window".into(),
            next: true,
        },
        1,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 1);
    click(&mut rt, "task-kitchen");
    assert!(rt.find("created-date").is_some());
    click(&mut rt, "task-note");
    enter(&mut rt, "\n\nWidth");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift: true,
            ..Default::default()
        },
    });
    rt.frame(0.016);
    enter(&mut rt, "82 cm  \n");
    assert!(rt.find("note-sources").is_none());
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    let linked = db.task_notes(Owner, "kitchen").unwrap();
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].body, "Width\n82 cm");
    assert!(linked[0].sources.is_empty());
    assert_eq!(linked[0].actor, "local-owner");
    assert!(rt.find(&format!("note-{}", linked[0].id)).is_some());
    assert_eq!(rt.state.data.tasks[0].note_count, 1);
    click(&mut rt, "done-kitchen");
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "notes");
    click(&mut rt, "new-note");
    enter(&mut rt, "Discarded");
    rt.key(Key::Escape.into());
    rt.frame(0.016);
    click(&mut rt, "new-note");
    click(&mut rt, "save-note");
    assert!(rt.state.journal.composer.as_ref().unwrap().error.is_some());
    assert!(rt.find("note-sources").is_none());
    enter(&mut rt, "Support email");
    assert_eq!(
        rt.state.journal.composer.as_ref().unwrap().body.text,
        "Support email"
    );
    click(&mut rt, "save-note");
    until(&mut rt, |s| !s.pending);
    drop((rt, panel));
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "notes");
    assert_eq!(rt.state.journal.records.len(), 2);
    let standalone = &rt.state.journal.records[0];
    assert!(standalone.task_id.is_none());
    assert!(standalone.sources.is_empty());
    assert_eq!(standalone.actor, "local-owner");
    assert_eq!(standalone.body, "Support email");
    let note_key = format!("note-{}", standalone.id);
    assert!(rt.find(&note_key).is_some());
    click(&mut rt, "search");
    rt.frame(0.3);
    enter(&mut rt, "82 cm");
    assert!(rt.find(&note_key).is_none());
    click(&mut rt, &format!("parent-{}", linked[0].id));
    assert_eq!(rt.state.list, List::History);
    assert!(rt.find("details").is_some());
    click(&mut rt, &format!("note-{}", linked[0].id));
    assert!(rt.find("note-body").is_none());
    click(&mut rt, "edit-note");
    enter(&mut rt, "83 cm");
    click(&mut rt, "save-note");
    until(&mut rt, |s| !s.pending);
    assert!(
        db.task_notes(Owner, "kitchen").unwrap()[0]
            .body
            .contains("83 cm")
    );
    click(&mut rt, "close-note");
    click(&mut rt, "task-note");
    enter(&mut rt, "Final check");
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.task_notes(Owner, "kitchen").unwrap().len(), 2);
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    drop((db, rt, panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn note_counts_fit_between_long_titles_and_next_at_desktop_widths() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.create_area(
        Owner,
        gtd_core::CreateArea {
            operation_id: id(),
            id: "work".into(),
            name: "International product development and launch coordination".into(),
        },
        1,
    )
    .unwrap();
    for count in [1, 12, 10] {
        let task_id = format!("row{count}");
        db.capture_in(Owner, CaptureTask {
            operation_id: id(),
            task_id: task_id.clone(),
            title: "Confirm kitchen window measurements and request a revised estimate from the contractor".into(),
            next: count == 1,
        }, Location::Area("work".into()), 1).unwrap();
        for n in 0..count {
            db.append(
                if count == 10 {
                    gtd_core::Access::Agent
                } else {
                    Owner
                },
                gtd_core::AppendNote {
                    operation_id: id(),
                    note_id: id(),
                    task_id: Some(task_id.clone()),
                    body: format!("Measurement {n}"),
                    sources: vec![],
                },
                2,
            )
            .unwrap();
        }
    }
    for width in [540., 780., 850., 1120.] {
        let (home, _panel) = apps(path.clone());
        let mut rt = home.headless_runtime((width, 560.), Env::default());
        until(&mut rt, |s| s.data.tasks.len() == 3);
        click(&mut rt, "task-row12");
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        for id in ["row1", "row12", "row10"] {
            let bounds = |key: &str| rt.presented(&format!("{key}-{id}")).unwrap().0;
            let [_, y, _, height] = bounds("task");
            let [x, title_y, w, title_h] = bounds("title");
            let [area_x, area_y, area_w, area_h] = bounds("area-label");
            let [left, top, count_width, h] = bounds("count");
            let [arrow, _, _, _] = bounds("next");
            assert!(
                area_x + area_w + 4. <= left
                    && area_y + area_h <= y + height
                    && title_y + title_h <= area_y,
                "area overlaps at {width}"
            );
            assert!(
                x + w + 4. <= left && left + count_width + 4. <= arrow,
                "overlap at {width}"
            );
            assert!(
                top >= y + 4. && top + h <= y + height - 4.,
                "count outside row at {width}"
            );
        }
        let [x, y, w, h] = rt.presented("details").unwrap().0;
        let [_, top, _, height] = rt.presented("details-scroll").unwrap().0;
        let [date_x, date_y, _, date_h] = rt.presented("created-date").unwrap().0;
        let [left, field_y, field_w, field_h] = rt.presented("note-field").unwrap().0;
        let [_, send_y, _, send_h] = rt.presented("send-note").unwrap().0;
        let [hint_x, hint_y, hint_w, hint_h] = rt.presented("note-hint").unwrap().0;
        assert!((left - date_x).abs() < 1.);
        assert!((field_y + field_h / 2. - send_y - send_h / 2.).abs() < 1.);
        assert!((left + field_w / 2. - hint_x - hint_w / 2.).abs() < 1.);
        assert!(top + height <= field_y && field_y + field_h < hint_y);
        assert!(hint_y + hint_h < date_y);
        assert!((0.0..=16.0).contains(&(y + h - date_y - date_h)));
        for key in ["move-task", "task-note", "rename", "close"] {
            let [left, _, button_width, _] = rt.presented(key).unwrap().0;
            assert!(
                left >= x && left + button_width <= x + w + 0.5,
                "{key} exceeds panel at {width}"
            );
        }
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn edit_note_preserves_draft_on_conflict_and_replaces_only_after_review() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.append(
        Owner,
        gtd_core::AppendNote {
            note_id: "note".into(),
            operation_id: id(),
            body: "Original".into(),
            task_id: None,
            sources: vec![],
        },
        1,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "notes");
    click(&mut rt, "note-note");
    assert!(rt.find("note-body").is_none());
    click(&mut rt, "edit-note");
    rt.key(Key::Command('a').into());
    enter(&mut rt, "My correction");
    db.correct(
        Owner,
        gtd_core::CorrectNote {
            operation_id: id(),
            note_id: "note".into(),
            revision: 1,
            body: "Other edit".into(),
        },
        2,
    )
    .unwrap();
    click(&mut rt, "save-note");
    until(&mut rt, |s| !s.pending);
    let d = rt.state.journal.composer.as_ref().unwrap();
    assert_eq!(d.body.text, "My correction");
    assert_eq!(d.edit.conflict.as_deref(), Some("Other edit"));
    click(&mut rt, "save-note");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.note(Owner, "note").unwrap().unwrap().body,
        "My correction"
    );
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn saving_progress_preserves_next_across_a_concurrent_rename() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.capture(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "kitchen".into(),
            title: "Measure window".into(),
            next: true,
        },
        1,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 1);
    click(&mut rt, "task-kitchen");
    click(&mut rt, "task-note");
    enter(&mut rt, "Pending");
    db.update(
        Owner,
        gtd_core::Update {
            operation_id: id(),
            task_id: "kitchen".into(),
            edit: gtd_core::Edit::RenameTask {
                expected: "Measure window".into(),
                title: "Measure door".into(),
            },
        },
        2,
    )
    .unwrap();
    assert!(rt.find("save-put-back").is_none());
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("membership").is_none());
    assert!(rt.find("result").is_none());
    assert_eq!(rt.state.data.next_tasks[0].title, "Measure door");
    assert_eq!(rt.state.data.tasks[0].note_count, 1);
    assert_eq!(db.task_notes(Owner, "kitchen").unwrap()[0].body, "Pending");
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn manual_review_link_fits_beside_or_below_the_author() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "Check the trim");
    let sequence = db.unseen(Owner).unwrap()[0].sequence;
    for width in [820., 1120.] {
        let (home, _panel) = apps(path.clone());
        let mut rt = home.headless_runtime((width, 620.), Env::default());
        until(&mut rt, |s| s.data.unseen.contains_key("Window"));
        click(&mut rt, "task-Window");
        rt.frame(0.3);
        click(&mut rt, "jump-unseen");
        rt.frame(0.4);
        let note = rt
            .state
            .journal
            .records
            .iter()
            .find(|n| n.sequence == sequence)
            .unwrap();
        let [x, y, w, h] = rt.presented(&format!("author-{}", note.id)).unwrap().0;
        let [left, top, link_width, _] = rt.presented(&format!("seen-{sequence}")).unwrap().0;
        assert!(left >= x + w || top >= y + h, "overlap at {width}");
        assert!(left + link_width <= width);
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn thread_reviews_one_note_offline_without_clearing_its_neighbors() {
    for owner_copy in [true, false] {
        let path = std::env::temp_dir().join(id());
        let mut a = if owner_copy {
            let mut a = Library::open(":memory:").unwrap();
            a.create_project(
                Owner,
                gtd_core::CreateProject {
                    operation_id: id(),
                    id: "kitchen".into(),
                    name: "Kitchen".into(),
                    area_id: None,
                },
                1,
            )
            .unwrap();
            a
        } else {
            project_stores(&path, true)
        };
        a.capture_in(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: "Window".into(),
                title: "Measure window".into(),
                next: false,
            },
            gtd_core::Location::Project("kitchen".into()),
            1,
        )
        .unwrap();
        for body in ["First", "Second", "Third"] {
            agent_update(&mut a, "Window", body);
        }
        if owner_copy {
            initialize_owner_copy(&mut a, &path);
        } else {
            let mut b = Library::open_current(&path).unwrap();
            sync_pass(&mut a, &mut b, 10);
        }
        let original = a.unseen(Owner).unwrap();
        let sequence = original[1].sequence;
        let before = a.detail(Owner, "Window").unwrap();
        let (home, panel) = apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        until(&mut rt, |s| {
            s.data.unseen.get("Window").is_some_and(|v| v.len() == 3)
        });
        click(&mut rt, "task-Window");
        rt.frame(0.3);
        assert!(rt.find("updates").is_none());
        click(&mut rt, "task-note");
        enter(&mut rt, "My draft");
        click(&mut rt, "jump-unseen");
        rt.frame(0.4);
        assert_eq!(rt.state.data.unseen["Window"].len(), 3);
        click(&mut rt, &format!("seen-{sequence}"));
        until(&mut rt, |s| !s.pending);
        assert!(rt.state.note_detail().is_none());
        assert_eq!(
            rt.state.journal.task_draft("Window").unwrap().body.text,
            "My draft"
        );
        assert!(rt.find(&format!("seen-{sequence}")).is_none());
        assert_eq!(rt.state.data.unseen["Window"].len(), 2);
        drop((rt, panel));
        assert_eq!(a.unseen(Owner).unwrap(), original);
        let mut b = Library::open_current(&path).unwrap();
        b.restart_replication().unwrap();
        assert_eq!(
            b.unseen(Owner)
                .unwrap()
                .iter()
                .map(|e| e.sequence)
                .collect::<Vec<_>>(),
            [original[0].sequence, original[2].sequence]
        );
        agent_update(&mut a, "Window", "Later");
        sync_pass(&mut a, &mut b, 20);
        assert_eq!(a.unseen(Owner).unwrap(), b.unseen(Owner).unwrap());
        let unread = a.unseen(Owner).unwrap();
        assert_eq!(
            unread
                .iter()
                .map(|e| e.body.as_deref().unwrap())
                .collect::<Vec<_>>(),
            ["First", "Third", "Later"]
        );
        assert_eq!(
            a.detail(Owner, "Window").unwrap().unwrap().revision,
            before.unwrap().revision
        );
        drop(b);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn mark_seen_only_reviews_the_changes_in_the_panel() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.capture(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "tea".into(),
            title: "Buy tea".into(),
            next: false,
        },
        1,
    )
    .unwrap();
    let add = |db: &mut Library, body: &str| {
        db.append(
            gtd_core::Access::Agent,
            gtd_core::AppendNote {
                task_id: Some("tea".into()),
                operation_id: id(),
                note_id: id(),
                body: body.into(),
                sources: vec![],
            },
            2,
        )
        .unwrap()
    };
    add(&mut db, "Shop is open");
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| !s.data.tasks.is_empty());
    click(&mut rt, "task-tea");
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
    add(&mut db, "Closes at six");
    click(&mut rt, "mark-seen");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.data.unseen["tea"].len(), 1);
    assert_eq!(
        rt.state.data.unseen["tea"][0].body.as_deref(),
        Some("Closes at six")
    );
    click(&mut rt, "mark-seen");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("mark-seen").is_none());
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert_eq!(rt.state.data.tasks[0].note_count, 2);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn create_area_and_select_its_empty_list() {
    let path = std::env::temp_dir().join(id());
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "new-area");
    enter(&mut rt, "Home");
    click(&mut rt, "save-place");
    until(&mut rt, |s| !s.pending);
    let Some(key) = rt.state.org.focus.clone() else {
        panic!()
    };
    assert_eq!(
        Library::open(&path).unwrap().areas(Owner).unwrap()[0].name,
        "Home"
    );
    click(&mut rt, "area-selector");
    click(&mut rt, "everything");
    assert!(rt.state.org.focus.is_none());
    click(&mut rt, "area-selector");
    click(&mut rt, &format!("place-{key}"));
    assert_eq!(rt.state.visible().count(), 0);
    drop((rt, panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_capture_and_regroup_preserve_focus_and_area() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.create_area(
        Owner,
        gtd_core::CreateArea {
            operation_id: id(),
            id: "home".into(),
            name: "Home".into(),
        },
        1,
    )
    .unwrap();
    let (home, capture) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    panel.frame(0.);
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "new-project");
    enter(&mut rt, "Kitchen");
    click(&mut rt, "parent-home");
    click(&mut rt, "save-place");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        rt.state.org.project().unwrap().area_id.as_deref(),
        Some("home")
    );
    click(&mut rt, "open");
    panel.frame(0.);
    panel.key(Key::Text("Order glass".into()).into());
    panel.frame(0.016);
    click(&mut panel, "save");
    until(&mut rt, |s| !s.data.tasks.is_empty());
    assert!(rt.find("Everything else").is_some());
    let key = rt.state.data.tasks[0].id.clone();
    click(&mut rt, &format!("task-{key}"));
    rt.frame(0.25);
    click(&mut rt, &format!("next-{key}"));
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.data.tasks[0].next);
    assert!(rt.find("Next").is_some());
    assert_eq!(rt.state.detail().unwrap().id, key);
    assert_eq!(db.areas(Owner).unwrap()[0].count, 1);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn move_between_project_area_and_unfiled_survives_reopen() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.create_area(
        Owner,
        gtd_core::CreateArea {
            operation_id: id(),
            id: "home".into(),
            name: "Home".into(),
        },
        1,
    )
    .unwrap();
    db.create_project(
        Owner,
        gtd_core::CreateProject {
            operation_id: id(),
            id: "kitchen".into(),
            name: "Kitchen".into(),
            area_id: Some("home".into()),
        },
        2,
    )
    .unwrap();
    db.capture(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "tea".into(),
            title: "Buy tea".into(),
            next: true,
        },
        3,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-tea");
    click(&mut rt, "move-task");
    rt.key(Key::Escape.into());
    rt.frame(0.016);
    assert_eq!(rt.state.detail().unwrap().location(), Location::Unfiled);
    click(&mut rt, "move-task");
    click(&mut rt, "move-project-kitchen");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.org.areas[0].count, 1);
    click(&mut rt, "place-project-kitchen");
    click(&mut rt, "task-tea");
    click(&mut rt, "move-task");
    click(&mut rt, "move-area-home");
    click(&mut rt, "confirm-move");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.visible().count(), 0);
    assert!(rt.state.detail().is_none());
    click(&mut rt, "all");
    click(&mut rt, "area-selector");
    click(&mut rt, "place-home");
    click(&mut rt, "task-tea");
    click(&mut rt, "move-task");
    click(&mut rt, "move-unfiled");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.org.areas[0].count, 0);
    drop((rt, panel, db));
    let db = Library::open(&path).unwrap();
    assert_eq!(
        db.rows(Owner, List::Next).unwrap()[0].location(),
        Location::Unfiled
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[path = "../../core/tests/support/focus.rs"]
mod focus;

fn focus_fixture(path: &std::path::Path) -> Library {
    let mut db = Library::open(path).unwrap();
    focus::seed(&mut db);
    db
}

fn drag_to(rt: &mut Runtime<Home>, source: &str, target: &str) {
    let (x, y) = rt.find(source).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 6., y);
    rt.frame(0.016);
    assert!(rt.state.lift.is_some(), "not lifted {source}");
    let (a, b) = rt.find(target).unwrap();
    rt.pointer_move(a, b);
    rt.frame(0.016);
    assert!(
        matches!(
            rt.state.lift.as_ref().unwrap().target,
            Some(reorder::Zone::Area(_))
        ),
        "no drop target {target}"
    );
    rt.pointer_up(a, b);
    rt.frame(0.016);
    until(rt, |s| !s.pending);
}

#[test]
fn drop_task_and_project_on_area_choices() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    drag_to(&mut rt, "task-Tea", "place-Home");
    assert_eq!(
        db.detail(Owner, "Tea").unwrap().unwrap().area_id.as_deref(),
        Some("Home")
    );
    drag_to(&mut rt, "task-Tea", "everything");
    assert_eq!(db.detail(Owner, "Tea").unwrap().unwrap().area_id, None);
    drag_to(&mut rt, "task-Window", "place-Work");
    assert!(rt.find("confirm-move").is_some());
    click(&mut rt, "cancel-move");
    assert!(
        db.detail(Owner, "Window")
            .unwrap()
            .unwrap()
            .project_id
            .is_some()
    );
    click(&mut rt, "close");
    drag_to(&mut rt, "place-project-Kitchen", "place-Work");
    assert_eq!(
        db.detail(Owner, "Window")
            .unwrap()
            .unwrap()
            .area_id
            .as_deref(),
        Some("Work")
    );
    assert_eq!(rt.state.org.focus, None);
    assert!(rt.state.lift.is_none());
    drop((rt, db, panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn focus_filters_notes_and_history_and_completion_stays_until_navigation() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Tea");
    click(&mut rt, "task-area");
    click(&mut rt, "move-area-Work");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.detail(Owner, "Tea").unwrap().unwrap().area_id.as_deref(),
        Some("Work")
    );
    click(&mut rt, "next");
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    assert_eq!(rt.state.list, List::Next);
    assert_eq!(rt.state.visible().count(), 2);
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    let before = rt.find("task-Window").unwrap();
    click(&mut rt, "done-Window");
    until(&mut rt, |s| !s.pending);
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    assert_eq!(rt.find("task-Window").unwrap(), before);
    assert!(rt.find("checked-Window").is_some());
    assert_eq!(rt.state.rows(List::Next).count(), 1);
    click(&mut rt, "notes");
    assert_eq!(rt.state.focused_notes().count(), 2);
    click(&mut rt, "next");
    assert!(rt.find("task-Window").is_none());
    open_more_list(&mut rt, "history");
    assert!(rt.find("today").is_some());
    assert!(rt.find("task-Window").is_some());
    assert!(rt.find("task-Brief").is_none());
    click(&mut rt, "area-selector");
    click(&mut rt, "everything");
    assert!(rt.find("task-Brief").is_some());
    assert!(rt.find("task-Brief").unwrap().1 > rt.find("task-Window").unwrap().1);
    drop((rt, db, panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn checking_multiple_tasks_out_of_order_preserves_their_slots() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "next");
    let order = |s: &Home| s.visible().map(|t| t.id.clone()).collect::<Vec<_>>();
    let initial = order(&rt.state);
    for key in ["Window", "Tiles"] {
        click(&mut rt, &format!("done-{key}"));
        until(&mut rt, |s| !s.pending);
        assert_eq!(order(&rt.state), initial);
    }
    click(&mut rt, "all");
    click(&mut rt, "next");
    assert_eq!(order(&rt.state), ["Tea"]);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sidebar_areas_clear_window_buttons_and_open_automatically_on_drag() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    for width in [540., 850., 1120.] {
        let (home, _panel) = apps(path.clone());
        let mut rt = home.headless_runtime((width, 560.), Env::default());
        let inset = 92.;
        let mut chrome = rune::ChromeInsets::default();
        chrome.leading = inset;
        rt.set_chrome_insets(chrome);
        until(&mut rt, |s| s.status.is_none());
        let check = |rt: &Runtime<Home>| {
            let [left, y, w, _] = rt.presented("everything").unwrap().0;
            let [_, top, _, h] = rt.presented("place-Work").unwrap().0;
            assert!(y > 32. && left >= 0. && left + w <= width && top + h <= 560.);
        };
        assert!(rt.find("everything").is_none());
        click(&mut rt, "area-selector");
        check(&rt);
        rt.key(Key::Escape.into());
        rt.frame(0.3);
        assert!(rt.find("area-choices").is_none());
        let (x, y) = rt.find("task-Tiles").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 6., y);
        rt.frame(0.016);
        assert!(rt.state.lift.is_some());
        check(&rt);
        rt.key(Key::Escape.into());
        rt.pointer_up(x, y);
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_has_its_own_completion_and_scoped_history_after_restart() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "place-project-Kitchen");
    rt.frame(0.3);
    click(&mut rt, "project-settings");
    click(&mut rt, "complete-project");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.status.unwrap().contains("Finish or move"));
    assert_eq!(rt.state.visible().count(), 2);
    for key in ["done-Window", "done-Tiles"] {
        rt.frame(0.3);
        click(&mut rt, key);
        until(&mut rt, |s| !s.pending);
    }
    assert_eq!(db.projects(Owner).unwrap()[0].count, 0);
    assert!(rt.find("checked-Tiles").is_some());
    assert!(rt.find("place-project-Kitchen").is_some());
    click(&mut rt, "project-settings");
    click(&mut rt, "complete-project");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("project-completed").is_some());
    assert!(rt.find("project-settings").is_none());
    assert!(rt.find("complete-project").is_none());
    assert!(rt.find("area-label-heading").is_some());
    assert!(rt.find("area-label-Window").is_none());
    assert!(rt.find("place-project-Kitchen").is_none());
    assert!(rt.find("open").is_none());
    assert_eq!(rt.state.visible().count(), 2);
    drop((rt, panel));
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    open_more_list(&mut rt, "history");
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Work");
    assert!(rt.find("history-project-Kitchen").is_none());
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    rt.frame(0.3);
    assert!(rt.find("history-project-Kitchen").unwrap().1 < rt.find("task-Tiles").unwrap().1);
    click(&mut rt, "history-project-Kitchen");
    rt.frame(0.3);
    click(&mut rt, "task-Window");
    assert_eq!(
        rt.state.org.path(&rt.state.detail().unwrap().location()),
        "Home  /  Kitchen"
    );
    let note = &db.task_notes(Owner, "Window").unwrap()[0];
    assert!(rt.find(&format!("note-{}", note.id)).is_some());
    click(&mut rt, &format!("note-{}", note.id));
    assert!(rt.find("note-project").is_some());
    click(&mut rt, "close-note");
    click(&mut rt, "back-history");
    assert!(rt.find("history-project-Kitchen").is_some());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn completion_notes_keep_the_area_beside_the_title_and_open_read_only() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.update(
        Owner,
        gtd_core::Update {
            task_id: "Window".into(),
            operation_id: id(),
            edit: gtd_core::Edit::CompleteTask {
                result: Some(gtd_core::CompletionResult {
                    revision: 1,
                    next: true,
                    body: "Installed the replacement window.".into(),
                }),
            },
        },
        now_ms(),
    )
    .unwrap();
    let mut policy = db.retention_policy(Owner).unwrap();
    policy.completed = Some(365);
    let plan = db.preview_cleanup(Owner, policy, now_ms()).unwrap();
    db.set_retention(Owner, "enable-completed", &plan, now_ms())
        .unwrap();
    let note = db
        .task_notes(Owner, "Window")
        .unwrap()
        .into_iter()
        .find(|n| n.completion)
        .unwrap();
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "notes");
    rt.frame(0.3);
    let bounds = |key: &str| rt.presented(&format!("{key}-{}", note.id)).unwrap().0;
    let [x, y, w, h] = bounds("parent");
    let [left, top, _, height] = bounds("area-label-note");
    assert!(left >= x + w && top < y + h && top + height > y);
    let [_, line_y, _, line_h] = bounds("metadata");
    let [_, badge_y, _, badge_h] = bounds("result");
    assert!(badge_y >= line_y && badge_y + badge_h <= line_y + line_h);
    assert!(line_h < 30.);
    click(&mut rt, &format!("note-{}", note.id));
    assert!(rt.find("note-full-text").is_some());
    assert!(rt.find("edit-note").is_some());
    assert!(rt.find("note-expiry").is_some());
    click(&mut rt, "note-parent");
    rt.frame(0.3);
    assert!(rt.find("completion-expiry").is_some());
    drop((rt, _panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn everything_labels_direct_and_inherited_areas_until_focused() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let note = &db.task_notes(Owner, "Window").unwrap()[0];
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    for key in ["all", "next", "place-project-Kitchen"] {
        click(&mut rt, key);
        let project = key == "place-project-Kitchen";
        assert_eq!(rt.find("area-label-Window").is_none(), project, "{key}");
        assert_eq!(rt.find("area-label-heading").is_some(), project);
        if project {
            let [x, y, w, h] = rt.presented("view-title").unwrap().0;
            let [left, top, _, height] = rt.presented("area-label-heading").unwrap().0;
            assert!(left > x + w && left < x + w + 16.);
            assert!(top >= y && top < y + h && height < h);
        }
        let caption = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("area-label-sidebar-Kitchen"))
            .unwrap();
        assert_eq!(caption.text.as_deref(), Some("Home"));
        assert!(rt.find("area-label-Tea").is_none());
        click(&mut rt, "area-selector");
        click(&mut rt, "place-Home");
        assert!(rt.find("task-Window").is_some());
        assert!(rt.find("area-label-Window").is_none());
        assert!(rt.find("area-label-heading").is_none());
        assert!(rt.find("area-label-sidebar-Kitchen").is_none());
        click(&mut rt, "area-selector");
        click(&mut rt, "everything");
    }
    open_more_list(&mut rt, "history");
    assert!(rt.find("area-label-Brief").is_some());
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Work");
    assert!(rt.find("task-Brief").is_some());
    assert!(rt.find("area-label-Brief").is_none());
    click(&mut rt, "area-selector");
    click(&mut rt, "everything");
    click(&mut rt, "notes");
    let caption = format!("area-label-note-{}", note.id);
    assert!(rt.find(&caption).is_some());
    click(&mut rt, &format!("card-{}", note.id));
    click(&mut rt, &format!("note-{}", note.id));
    assert!(rt.find("note-project").is_some());
    click(&mut rt, "close-note");
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    assert!(rt.find(&format!("parent-{}", note.id)).is_some());
    assert!(rt.find(&caption).is_none());
    click(&mut rt, &format!("note-{}", note.id));
    assert!(rt.find("note-project").is_some());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn closing_a_project_during_toolbar_capture_preserves_the_unsaved_draft() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.create_project(
        Owner,
        gtd_core::CreateProject {
            operation_id: id(),
            id: "launch".into(),
            name: "Launch".into(),
            area_id: None,
        },
        1,
    )
    .unwrap();
    let (home, capture) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    panel.frame(0.);
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "place-project-launch");
    rt.frame(0.3);
    click(&mut rt, "open");
    panel.frame(0.);
    panel.key(Key::Text("Review".into()).into());
    panel.frame(0.016);
    db.close_project(
        Owner,
        gtd_core::CloseProject {
            operation_id: id(),
            project_id: "launch".into(),
        },
        2,
    )
    .unwrap();
    click(&mut panel, "save");
    until(&mut panel, |s| !s.busy);
    assert_eq!(panel.state.title.text, "Review");
    assert!(panel.state.error.unwrap().contains("without a project"));
    assert!(db.rows(Owner, List::All).unwrap().is_empty());
    click(&mut panel, "save");
    until(&mut panel, |s| !s.busy);
    assert_eq!(
        db.rows(Owner, List::All).unwrap()[0].location(),
        Location::Unfiled
    );
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_settings_open_expanded_and_escape_closes_the_inspector() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    for width in [540., 780., 850., 1120.] {
        let (home, _capture) = apps(path.clone());
        let mut rt = home.headless_runtime((width, 560.), Env::default());
        until(&mut rt, |s| s.status.is_none());
        click(&mut rt, "place-project-Kitchen");
        rt.frame(0.3);
        click(&mut rt, "task-Window");
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        assert!(rt.find("complete-project").is_none());
        let [x, y, w, h] = rt.presented("project-settings").unwrap().0;
        let [left, top, _, _] = rt.presented("list").unwrap().0;
        let [right, _, _, _] = rt.presented("details").unwrap().0;
        let [add_x, _, add_width, _] = rt.presented("open").unwrap().0;
        assert!(add_x + add_width <= right, "add button at {width}");
        assert!(
            x >= left && x + w <= right && y + h <= top,
            "toolbar at {width}"
        );
        click(&mut rt, "project-settings");
        rt.frame(0.3);
        assert!(rt.find("complete-project").is_some());
        assert!(rt.find("filter-menu").is_none());
        rt.key(Key::Escape.into());
        rt.frame(0.3);
        assert!(rt.find("complete-project").is_none());
        assert!(rt.find("project-details").is_none());
        assert!(rt.state.selection.ids.is_empty());
        click(&mut rt, "project-settings");
        click(&mut rt, "close-project-inspector");
        assert!(rt.find("complete-project").is_none());
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}

fn filter(rt: &mut Runtime<Home>, key: &str) {
    rt.frame(0.3);
    click(rt, "filters");
    rt.frame(0.3);
    click(rt, key);
    rt.frame(0.3);
    assert!(rt.state.controls.menu.is_none());
}

#[test]
fn controls_keep_project_and_area_independent_and_remember_each_view() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.capture_in(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "Lamp".into(),
            title: "Order lamp".into(),
            next: false,
        },
        Location::Area("Home".into()),
        6,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    assert!(rt.find("unfiled").is_none());
    filter(&mut rt, "filter-Project-No project");
    assert!(rt.presented("remove-Project").unwrap().0[2] < 150.);
    assert_eq!(rt.state.visible().count(), 2);
    assert!(rt.find("task-Tea").is_some());
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    assert_eq!(rt.state.visible().next().unwrap().id, "Lamp");
    assert_eq!(rt.state.visible().count(), 1);
    click(&mut rt, "area-selector");
    click(&mut rt, "everything");
    filter(&mut rt, "filter-Next-In Next");
    assert_eq!(rt.state.visible().next().unwrap().id, "Tea");
    assert_eq!(rt.state.visible().count(), 1);
    click(&mut rt, "remove-Next");
    assert_eq!(rt.state.visible().count(), 2);
    click(&mut rt, "next");
    assert_eq!(rt.state.visible().count(), 3);
    click(&mut rt, "search");
    rt.frame(0.2);
    enter(&mut rt, "wind");
    assert_eq!(rt.state.visible().count(), 1);
    assert!(rt.find("task-Window").is_some());
    click(&mut rt, "place-project-Kitchen");
    assert_eq!(rt.state.visible().count(), 2);
    click(&mut rt, "filters");
    assert!(rt.find("any-Project").is_none());
    rt.key(Key::Escape.into());
    rt.frame(0.2);
    click(&mut rt, "all");
    assert_eq!(rt.state.visible().count(), 2);
    rt.frame(0.3);
    click(&mut rt, "clear-filters");
    assert_eq!(rt.state.visible().count(), 4);
    click(&mut rt, "next");
    assert_eq!(rt.state.visible().count(), 1);
    rt.frame(0.3);
    click(&mut rt, "clear-search");
    assert_eq!(rt.state.visible().count(), 3);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn history_and_notes_use_local_controls() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    open_more_list(&mut rt, "history");
    assert!(rt.find("open").is_none());
    filter(&mut rt, "filter-Completed-Today");
    assert!(rt.find("task-Brief").is_none());
    click(&mut rt, "notes");
    assert!(rt.find("search").is_some());
    filter(&mut rt, "filter-Type-Standalone notes");
    assert!(rt.state.settings().active());
    let note = &db.task_notes(Owner, "Window").unwrap()[0];
    let parent = format!("parent-{}", note.id);
    assert!(rt.find(&parent).is_none());
    click(&mut rt, "remove-Type");
    assert!(rt.find(&parent).is_some());
    open_more_list(&mut rt, "history");
    assert!(rt.find("remove-Completed").is_some());
    rt.frame(0.3);
    click(&mut rt, "clear-filters");
    assert!(rt.find("task-Brief").is_some());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_filter_sets_capture_context_and_clears_when_outside_focus() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, capture) = apps(path.clone());
    let mut rt = home.headless_runtime((540., 340.), Env::default());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    panel.frame(0.);
    until(&mut rt, |s| s.status.is_none());
    filter(&mut rt, "filter-project-id-Kitchen");
    assert_eq!(rt.state.visible().count(), 2);
    click(&mut rt, "open");
    panel.frame(0.);
    assert_eq!(
        panel.state.target.as_ref().unwrap().location,
        Location::Project("Kitchen".into())
    );
    click(&mut panel, "cancel");
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Work");
    assert!(!rt.state.settings().active());
    click(&mut rt, "area-selector");
    click(&mut rt, "everything");
    click(&mut rt, "place-project-Kitchen");
    rt.frame(0.3);
    rt.key(Key::Command('f').into());
    rt.frame(0.3);
    enter(&mut rt, "Tiles");
    assert_eq!(rt.state.visible().count(), 1);
    click(&mut rt, "all");
    assert_eq!(rt.state.visible().count(), 3);
    click(&mut rt, "place-project-Kitchen");
    assert_eq!(rt.state.visible().count(), 1);
    drop((panel, rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn settings_open_separately_and_preserve_the_previous_view() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    for size in [(360., 340.), SETTINGS] {
        let (home, _capture, settings) = fixture_apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        let mut window = settings.headless_runtime(size, Env::default());
        until(&mut rt, |s| s.status.is_none());
        open_more_list(&mut rt, "history");
        let [_, y, _, h] = rt.presented("settings").unwrap().0;
        assert!((SIZE.1 - y - h - 12.).abs() < 1.);
        click(&mut rt, "settings");
        window.frame(0.3);
        assert!(rt.find("pairing").is_none());
        assert!(window.find("pairing").is_none());
        let [_, top, _, _] = window.presented("settings-device").unwrap().0;
        assert!(top >= 24.);
        assert!(window.find("device-preview").is_none());
        assert!(window.find("list").is_none());
        click(&mut window, "settings-library");
        window.frame(0.3);
        let mut last = 0.;
        assert!(window.find("authority").is_none());
        assert!(window.find("transfer").is_none());
        until(&mut window, |s| s.saved.is_some());
        window.frame(0.3);
        for key in ["inactivity-next", "inactivity-later", "retention"] {
            let [x, y, w, h] = window.presented(key).unwrap().0;
            assert!(x >= 0. && x + w <= size.0 && y >= last && h > 0.);
            last = y + h;
        }
        rt.key(Key::Command(',').into());
        rt.frame(0.3);
        assert_eq!(rt.state.list, List::History);
        assert!(rt.find("list").is_some());
        if size == SETTINGS {
            click(&mut window, "settings-done");
        } else {
            window.key(Key::Escape.into());
            window.frame(0.);
        }
        assert_eq!(window.take_shell_request(), Some(rune::Shell::Close));
        assert!(!rt.window_closed());
        click(&mut rt, "notes");
        assert!(rt.find("records").is_some());
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sidebar_navigation_discards_an_unsaved_project() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    let count = rt.state.org.projects.len();
    click(&mut rt, "more");
    for destination in [
        "next",
        "history",
        "notes",
        "place-project-Kitchen",
        "all",
        "settings",
    ] {
        click(&mut rt, "new-project");
        assert!(rt.state.org.draft.as_ref().unwrap().name.text.is_empty());
        enter(&mut rt, "Discard me");
        click(&mut rt, "parent-Home");
        assert!(rt.find("place-name").is_some());
        click(&mut rt, destination);
        assert!(rt.find("place-name").is_none());
        assert!(!rt.state.pending);
        assert_eq!(rt.state.org.projects.len(), count);
        match destination {
            "next" => assert_eq!(rt.state.list, List::Next),
            "history" => assert_eq!(rt.state.list, List::History),
            "notes" => assert!(rt.state.journal.browsing),
            "place-project-Kitchen" => assert_eq!(rt.state.org.project().unwrap().id, "Kitchen"),
            "all" => assert!(rt.state.org.scope.is_none() && rt.state.list == List::All),
            "settings" => assert!(rt.find("list").is_some()),
            _ => unreachable!(),
        }
    }
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sidebar_renames_and_deletes_an_area_without_losing_its_contents() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    click(&mut rt, "area-selector");
    let (x, y) = rt.find("place-Home").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.3);
    click(&mut rt, "rename-area");
    assert!(rt.find("area-dialog").is_none());
    let [_, y, _, h] = rt.presented("area-name").unwrap().0;
    assert!(y >= 48. && y + h <= SIZE.1);
    enter(&mut rt, "Work");
    click(&mut rt, "save-area-name");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("area-error").is_some());
    rt.key(Key::Escape.into());
    rt.frame(0.3);
    assert_eq!(db.areas(Owner).unwrap()[0].name, "Home");
    click(&mut rt, "area-selector");
    click(&mut rt, "area-menu-Home");
    click(&mut rt, "rename-area");
    enter(&mut rt, "House");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.areas(Owner).unwrap()[0].name, "House");
    assert_eq!(rt.state.org.focus.as_deref(), Some("Home"));
    click(&mut rt, "area-selector");
    click(&mut rt, "area-menu-Home");
    click(&mut rt, "delete-area");
    click(&mut rt, "cancel-area");
    assert_eq!(db.areas(Owner).unwrap().len(), 2);
    click(&mut rt, "area-selector");
    click(&mut rt, "area-menu-Home");
    click(&mut rt, "delete-area");
    click(&mut rt, "confirm-area");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.org.focus, None);
    assert!(rt.find("place-Home").is_none());
    assert!(rt.find("place-project-Kitchen").is_some());
    assert!(rt.find("task-Tea").is_some());
    assert_eq!(db.projects(Owner).unwrap()[0].area_id, None);
    assert_eq!(db.task_notes(Owner, "Window").unwrap()[0].area_id, None);
    click(&mut rt, "area-selector");
    click(&mut rt, "area-menu-Work");
    click(&mut rt, "delete-area");
    click(&mut rt, "confirm-area");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("area-selector").is_none());
    assert!(rt.find("new-area").is_some());
    assert_eq!(db.rows(Owner, List::History).unwrap()[0].area_id, None);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sync_badge_requires_a_clean_pass() {
    use gtd_core::replication::SyncReport;
    use sync::Badge;
    let mut report = SyncReport::default();
    assert_eq!(Badge::after_pass(&report), Badge::Synced);
    report.pending = 1;
    assert_eq!(Badge::after_pass(&report), Badge::NotSynced);
    for report in [
        SyncReport {
            conflicts: 1,
            ..report
        },
        SyncReport {
            denied: 1,
            ..report
        },
        SyncReport {
            uncertain: 1,
            ..report
        },
    ] {
        assert_eq!(Badge::after_pass(&report), Badge::Failed);
    }
}

#[test]
fn only_an_active_sync_rotates_and_quick_polls_do_not_flash() {
    use sync::{Badge, Connection};
    let path = std::env::temp_dir().join(id());
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::new(true, 2.));
    until(&mut rt, |s| s.status.is_none());
    rt.set_wall_time(UNIX_EPOCH);
    let (requests, _passes) = mpsc::sync_channel(1);
    rt.update(move |s, _| {
        s.connection.pairing = Some(sync::PairedLibrary {
            installation_id: "mac".into(),
            authority_id: "linux".into(),
            requests,
        });
        s.connection.health = Some(sync::Health {
            main: "Linux".into(),
            address: "127.0.0.1:1234".parse().unwrap(),
            connection: Connection::Connected,
            badge: Badge::Synced,
            last: None,
        });
        s.connection.started = Some(0);
    });
    rt.frame(0.);
    assert!(rt.find("synced").is_some());
    rt.advance_wall_time(Duration::from_millis(200));
    rt.frame(0.);
    assert!(rt.find("syncing").is_some());
    let pixels = |rt: &mut Runtime<Home>| rt.capture_subtree_pixels("sync-now").unwrap().rgba();
    let first = pixels(&mut rt);
    rt.frame(0.2);
    assert!(first != pixels(&mut rt));
    let bounds = rt.presented("sync-now").unwrap().0;
    for (connection, badge, key) in [
        (Connection::Offline, Badge::NotSynced, "not-synced"),
        (Connection::Connected, Badge::Failed, "sync-failed"),
        (Connection::Connected, Badge::Synced, "synced"),
        (Connection::Stopped, Badge::Failed, "sync-failed"),
    ] {
        rt.update(move |s, _| {
            s.connection.started = None;
            let h = s.connection.health.as_mut().unwrap();
            h.connection = connection;
            h.badge = badge;
            if connection == Connection::Stopped {
                s.connection.pairing = None;
            }
        });
        rt.frame(0.3);
        assert!(rt.find(key).is_some());
        assert!(rt.find("syncing").is_none());
        if connection == Connection::Stopped {
            assert!(rt.find("sync-now").is_none());
            assert!(rt.find("sync-stopped").is_some());
        } else {
            assert_eq!(rt.presented("sync-now").unwrap().0, bounds);
            let still = pixels(&mut rt);
            rt.frame(0.2);
            assert!(still == pixels(&mut rt));
        }
    }
    drop((rt, panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sync_now_only_requests_a_pass_for_a_paired_replica() {
    for size in [(540., 340.), SIZE] {
        let path = std::env::temp_dir().join(id());
        let (home, panel) = apps(path.clone());
        let handle = home.handle();
        let mut rt = home.headless_runtime(size, Env::new(false, 2.));
        until(&mut rt, |s| s.status.is_none());
        assert!(rt.find("sync-now").is_none());
        let (requests, passes) = mpsc::sync_channel(1);
        handle.update(move |s, _| {
            s.connection.pairing = Some(sync::PairedLibrary {
                installation_id: "mac".into(),
                authority_id: "mac".into(),
                requests,
            })
        });
        rt.frame(0.3);
        assert!(rt.find("sync-now").is_none());
        handle.update(|s, _| {
            s.connection.pairing.as_mut().unwrap().authority_id = "linux".into();
            s.connection.health = Some(sync::Health {
                main: "Linux".into(),
                address: "127.0.0.1:1234".parse().unwrap(),
                connection: sync::Connection::Connected,
                badge: sync::Badge::Synced,
                last: None,
            });
        });
        rt.frame(0.3);
        let [x, y, w, _] = rt.presented("settings").unwrap().0;
        let [sx, sy, sw, _] = rt.presented("sync-now").unwrap().0;
        let [left, _, width, _] = rt.presented("sidebar").unwrap().0;
        assert!(sx + sw <= left + width);
        assert!(x + w <= sx && sy == y);
        assert!(rt.find("sync-indicator").is_some());
        let status = rt.capture_subtree_pixels("sync-now").unwrap();
        let (w, h) = status.size();
        let left_padding = (h / 2 * w) as usize;
        assert_eq!(status.rgba()[left_padding * 4 + 3], 0);
        click(&mut rt, "sync-now");
        click(&mut rt, "sync-now");
        assert_eq!(passes.try_recv(), Ok(sync::SyncNow));
        assert!(passes.try_recv().is_err());
        handle.update(|s, _| s.connection.pairing = None);
        rt.frame(0.3);
        assert!(rt.find("sync-now").is_none());
        drop((rt, handle, panel));
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn sidebar_and_inspector_preserve_selection_and_use_the_same_next_command() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Window");
    let width = rt.presented("list").unwrap().0[2];
    click(&mut rt, "toggle-sidebar");
    assert!(rt.find("sidebar").is_none());
    assert!(rt.presented("list").unwrap().0[2] > width);
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    click(&mut rt, "toggle-sidebar");
    assert!(rt.find("place-project-Kitchen").is_some());
    click(&mut rt, "detail-next");
    until(&mut rt, |s| !s.pending);
    assert!(!rt.state.detail().unwrap().next);
    assert!(
        db.rows(Owner, List::Next)
            .unwrap()
            .iter()
            .all(|t| t.id != "Window")
    );
    click(&mut rt, "next-Window");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.detail().unwrap().next);
    click(&mut rt, "close");
    rt.frame(0.3);
    assert!(rt.find("details").is_none());
    assert!(rt.presented("list").unwrap().0[2] > width);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

fn task_menu(rt: &mut Runtime<Home>, key: &str) {
    rt.frame(0.3);
    let (x, y) = rt.find(key).unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.3);
    assert!(rt.find("task-menu").is_some());
}

#[test]
fn long_task_titles_grow_then_scroll_inside_the_editor() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Tiles");
    rt.frame(0.3);
    click(&mut rt, "rename");
    rt.frame(0.3);
    let height = |rt: &Runtime<Home>| rt.presented("rename-editor").unwrap().0[3];
    let initial = height(&rt);
    let title =
        "Ask the contractor to confirm the new measurements for the kitchen tiles before ordering";
    enter(&mut rt, title);
    rt.frame(0.3);
    assert!(height(&rt) > initial);
    let suffix = "W".repeat(180);
    enter(&mut rt, &suffix);
    rt.frame(0.3);
    let [_, top, _, h] = rt.presented("title-field").unwrap().0;
    let [_, edit_y, _, edit_h] = rt.presented("edit").unwrap().0;
    assert!(edit_y < top && (top..=top + h).contains(&(edit_y + edit_h)));
    let [_, y, _, _] = rt.presented("confirm").unwrap().0;
    assert!(y >= top + h);
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.detail(Owner, "Tiles").unwrap().unwrap().title,
        format!("{title}{suffix}")
    );
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn context_actions_target_the_clicked_task_and_recheck_deletion() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Window");
    task_menu(&mut rt, "task-Tiles");
    click(&mut rt, "rename-task");
    assert_eq!(rt.state.detail().unwrap().id, "Tiles");
    enter(&mut rt, "New tiles");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.detail(Owner, "Tiles").unwrap().unwrap().title,
        "New tiles"
    );
    task_menu(&mut rt, "task-Window");
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    click(&mut rt, "delete-task");
    click(&mut rt, "cancel-delete");
    assert!(rt.find("task-Window").is_some());
    task_menu(&mut rt, "task-Window");
    click(&mut rt, "delete-task");
    db.append(
        Owner,
        gtd_core::AppendNote {
            note_id: id(),
            operation_id: id(),
            body: "Another update".into(),
            sources: vec![],
            task_id: Some("Window".into()),
        },
        10,
    )
    .unwrap();
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.status.unwrap().contains("changed"));
    assert_eq!(db.task_notes(Owner, "Window").unwrap().len(), 2);
    task_menu(&mut rt, "task-Window");
    click(&mut rt, "delete-task");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.detail().is_none());
    assert!(rt.find("task-Window").is_none());
    assert_eq!(db.projects(Owner).unwrap()[0].count, 1);
    assert!(db.task_notes(Owner, "Window").unwrap().is_empty());
    open_more_list(&mut rt, "history");
    task_menu(&mut rt, "task-Brief");
    assert!(rt.find("rename-task").is_none());
    click(&mut rt, "delete-task");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(db.rows(Owner, List::History).unwrap().is_empty());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn notes_open_beside_the_list_and_discard_keeps_the_saved_text() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    for width in [540., 1280.] {
        let (home, _) = apps(path.clone());
        let mut rt = home.headless_runtime((width, 560.), Env::default());
        until(&mut rt, |s| s.status.is_none());
        click(&mut rt, "notes");
        assert!(rt.find("view-search").is_some());
        click(&mut rt, "search");
        rt.frame(0.3);
        assert!(rt.find("view-search").is_some());
        rt.key(Key::Escape.into());
        rt.frame(0.3);
        assert!(rt.find("view-search").is_some());
        let key = rt.state.journal.records[0].id.clone();
        click(&mut rt, &format!("card-{key}"));
        rt.frame(0.3);
        assert!(rt.find("conversation").is_some());
        let original = rt.state.journal.records[0].body.clone();
        click(&mut rt, &format!("note-{key}"));
        rt.frame(0.3);
        let [x, _, w, _] = rt.presented("records").unwrap().0;
        let [left, _, _, _] = rt.presented("note-inspector").unwrap().0;
        assert!(x + w <= left + 0.5);
        assert!(rt.find("note-body").is_none());
        click(&mut rt, "edit-note");
        enter(&mut rt, "unsaved");
        click(&mut rt, "cancel-note");
        assert!(rt.find("note-full-text").is_some());
        click(&mut rt, "close-note");
        assert!(rt.find("note-inspector").is_none());
        assert_eq!(db.note(Owner, &key).unwrap().unwrap().body, original);
    }
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn inspector_deletion_targets_only_the_reviewed_item() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    let key = db.task_notes(Owner, "Window").unwrap()[0].id.clone();
    click(&mut rt, "notes");
    click(&mut rt, &format!("card-{key}"));
    click(&mut rt, &format!("note-{key}"));
    assert!(rt.find("note-body").is_none());
    click(&mut rt, "edit-note");
    enter(&mut rt, "Keep my draft");
    click(&mut rt, "trash-note");
    rt.key(Key::Escape.into());
    rt.frame(0.3);
    assert_eq!(
        rt.state.journal.composer.as_ref().unwrap().body.text,
        "WindowKeep my draft"
    );
    click(&mut rt, "trash-note");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("note-inspector").is_none());
    assert!(db.note(Owner, &key).unwrap().is_none());
    assert_eq!(db.detail(Owner, "Window").unwrap().unwrap().note_count, 0);
    click(&mut rt, "all");
    click(&mut rt, "task-Window");
    click(&mut rt, "task-actions");
    click(&mut rt, "delete-task");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("details").is_none());
    assert!(db.detail(Owner, "Window").unwrap().is_none());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn previews_clamp_to_three_lines_and_reader_exposes_the_whole_note() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    let body = "First\nSecond\nThird\nFourth\nFifth";
    db.append(
        Owner,
        gtd_core::AppendNote {
            operation_id: id(),
            note_id: "long".into(),
            task_id: None,
            body: body.into(),
            sources: vec!["https://example.org".into()],
        },
        1,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "notes");
    rt.frame(0.3);
    assert_eq!(rt.presented("preview-long").unwrap().0[3], 60.);
    assert_eq!(rt.presented("entry-text-long").unwrap().0[3], 100.);
    click(&mut rt, "note-long");
    rt.frame(0.3);
    assert_eq!(rt.presented("note-full-text").unwrap().0[3], 100.);
    assert!(rt.find("note-project").is_none());
    assert!(rt.find("note-body").is_none());
    assert!(rt.find("linked-task").is_none());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click(&mut rt, "copy-note");
    assert_eq!(clipboard.text().unwrap().as_str(), body);
    click(&mut rt, "trash-note");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(db.note(Owner, "long").unwrap().is_none());
    assert!(rt.find("note-inspector").is_none());
    drop((db, rt, panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reminder_editor_and_next_sections_follow_the_saved_time() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.capture(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "tea".into(),
            title: "Buy tea".into(),
            next: false,
        },
        1,
    )
    .unwrap();
    let (home, _capture) = apps(path.clone());
    let handle = home.handle();
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 1);
    click(&mut rt, "task-tea");
    rt.frame(0.25);
    click(&mut rt, "reminder");
    rt.frame(0.1);
    click(&mut rt, "next-month");
    let day = rt.state.reminder.as_ref().unwrap().picker.month.first_day();
    click(&mut rt, &format!("day-{day}"));
    rt.key(Key::Escape.into());
    rt.frame(0.1);
    assert!(
        db.detail(Owner, "tea")
            .unwrap()
            .unwrap()
            .reminder_ms
            .is_none()
    );
    click(&mut rt, "reminder");
    click(&mut rt, "tomorrow");
    let day = rt.state.reminder.as_ref().unwrap().picker.day;
    click(&mut rt, "timed");
    click(&mut rt, "save-reminder");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.detail(Owner, "tea")
            .unwrap()
            .unwrap()
            .reminder_local
            .unwrap(),
        format!("{day} 09:00")
    );
    click(&mut rt, "next");
    rt.frame(0.25);
    assert!(rt.find("reminder-tea").is_none());
    assert_eq!(rt.state.task_view().surfaced_outside_next(), 0);
    handle.update(|s, _| s.clock_ms = s.data.tasks[0].reminder_ms.unwrap());
    rt.frame(0.);
    assert!(rt.find("surfaced").is_some());
    assert!(rt.find("upcoming").is_none());
    assert_eq!(rt.state.task_view().surfaced_outside_next(), 1);
    handle.update(|s, _| s.clock_ms = now_ms());
    rt.frame(0.);
    click(&mut rt, "upcoming");
    click(&mut rt, "reminder-tea");
    rt.frame(0.25);
    click(&mut rt, "edit-reminder");
    click(&mut rt, "today");
    click(&mut rt, "timed");
    click(&mut rt, "save-reminder");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("surfaced").is_some());
    assert!(rt.find("upcoming").is_none());
    assert!(rt.state.data.next_tasks.is_empty());
    click(&mut rt, "edit-reminder");
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "tea".into(),
            edit: gtd_core::Edit::SetReminder {
                expected_version: 2,
                at_ms: Some(1_600_000_000_000),
            },
        },
        now_ms(),
    )
    .unwrap();
    click(&mut rt, "reminder");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.status.unwrap().contains("Reminder changed"));
    assert!(rt.find("saved-reminder").is_some());
    let draft = rt.state.reminder.as_ref().unwrap();
    assert_eq!(
        draft.edit.conflict.as_ref(),
        Some(&rt.state.detail().unwrap().reminder_local)
    );
    assert_ne!(
        draft.picker.value().unwrap(),
        rt.state
            .detail()
            .unwrap()
            .reminder_local
            .as_deref()
            .unwrap()
    );
    assert_eq!(
        rt.state.detail().unwrap().reminder_ms,
        Some(1_600_000_000_000)
    );
    click(&mut rt, "reminder");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("surfaced").is_none());
    assert!(rt.state.detail().is_none());
    assert_eq!(
        Library::open(&path)
            .unwrap()
            .detail(Owner, "tea")
            .unwrap()
            .unwrap()
            .reminder_ms,
        None
    );
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn quick_capture_saves_a_day_or_time_and_resets_the_picker() {
    let path = std::env::temp_dir().join(id());
    let (home, capture) = apps(path.clone());
    let mut rt = capture.headless_runtime(EXPANDED_PANEL, Env::default());
    until(&mut rt, |s| s.today.is_some());
    let tomorrow = rt.state.today.unwrap().add_days(1).unwrap();
    let db = Library::open(&path).unwrap();
    for (title, timed, button) in [("Buy tea", false, "save"), ("Call Sam", true, "save-next")] {
        click(&mut rt, "title");
        rt.key(Key::Text(title.into()).into());
        click(&mut rt, "reminder");
        click(&mut rt, "tomorrow");
        if timed {
            click(&mut rt, "timed");
            click(&mut rt, "reminder-time-minute");
            rt.key(Key::Up.into());
            rt.frame(0.);
        }
        click(&mut rt, button);
        until(&mut rt, |s| !s.busy);
        assert!(rt.state.reminder.is_none());
        let tasks = db.search_titles(Owner, title).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].next, timed);
        assert_eq!(
            tasks[0].reminder_local,
            Some(if timed {
                format!("{tomorrow} 09:01")
            } else {
                tomorrow.to_string()
            })
        );
    }
    drop((rt, db, home));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn delivery_requires_positive_evidence_and_never_reposts() {
    let mut db = Library::open(":memory:").unwrap();
    for title in ["A", "B"] {
        db.capture_with_reminder(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: title.into(),
                title: title.into(),
                next: false,
            },
            Location::Unfiled,
            Some(gtd_core::Reminder::At(100)),
            1,
        )
        .unwrap();
    }
    let mut posts = vec![];
    assert!(!notifications::dispatch(&mut db, 99, |_| panic!()).unwrap());
    assert!(
        notifications::dispatch(&mut db, 100, |n| {
            posts.push(n);
            true
        })
        .unwrap()
    );
    assert_eq!(posts.len(), 2);
    assert!(!notifications::dispatch(&mut db, 101, |_| panic!()).unwrap());
    assert!(notifications::confirm(&mut db, vec![posts[0].id.clone()], 102).unwrap());
    assert_eq!(
        db.detail(Owner, "A").unwrap().unwrap().delivery,
        Some(gtd_core::Delivery::Confirmed)
    );
    assert_eq!(
        db.detail(Owner, "B").unwrap().unwrap().delivery,
        Some(gtd_core::Delivery::Uncertain)
    );
    assert!(!notifications::dispatch(&mut db, 103, |_| panic!()).unwrap());
}

#[test]
fn reminder_timeline_keeps_today_fixed_and_gaps_out_of_selection() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    for (key, day) in [
        ("first", "2030-12-21"),
        ("second", "2030-12-21"),
        ("last", "2031-01-04"),
    ] {
        db.capture_with_reminder(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: key.into(),
                title: key.into(),
                next: false,
            },
            Location::Unfiled,
            Some(gtd_core::Reminder::Day(day.into())),
            1,
        )
        .unwrap();
    }
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime((960., 620.), Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let now = db.local_reminder_ms("2030-12-18 10:00").unwrap();
    rt.update(move |s, _| {
        s.tick(now, "2030-12-18".into(), "2030-12-17".into(), Ok(vec![]));
    });
    click(&mut rt, "reminders");
    rt.frame(0.3);
    let today = rt.find("schedule-today").unwrap();
    assert!(today.1 < rt.find("quiet-2030-12-19").unwrap().1);
    assert!(rt.find("quiet-2030-12-20").unwrap().1 < rt.find("reminder-first").unwrap().1);
    assert!(rt.find("schedule-date-2030-12-21").is_some());
    assert!(rt.find("quiet-2030-12-22").is_none());
    click(&mut rt, "gap-2030-12-21");
    rt.frame(0.3);
    assert!(rt.find("quiet-2030-12-22").is_some());
    assert!(rt.find("month-2031-01-01").is_some());
    assert!(rt.state.selection.ids.is_empty());
    assert_eq!(rt.state.task_view().selectable_tasks().len(), 3);
    click(&mut rt, "gap-2030-12-21");
    rt.frame(0.3);
    assert!(rt.find("quiet-2030-12-22").is_none());
    click(&mut rt, "gap-2030-12-21");
    rt.frame(0.3);
    click(&mut rt, "reminder-second");
    selection_key(&mut rt, Key::Down, Mods::NONE);
    rt.frame(0.3);
    assert_eq!(rt.state.detail().unwrap().id, "last");
    assert!(rt.scroll_offset_f64("list").unwrap().1 > 0.);
    assert_eq!(rt.find("schedule-today").unwrap().1, today.1);
    let end = db.local_reminder_ms("2031-01-04 12:00").unwrap();
    rt.update(move |s, _| {
        s.tick(end, "2031-01-04".into(), "2031-01-03".into(), Ok(vec![]));
    });
    rt.frame(0.3);
    assert!(rt.find("schedule-today").is_some());
    assert!(rt.find("reminder-last").is_none());
    assert_eq!(rt.state.task_view().count(List::Reminders), 0);
    assert_eq!(rt.state.task_view().count(List::Next), 3);
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reminders_sidebar_scopes_sorts_and_removes_shelved_and_deleted_tasks() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for (name, at) in [
        ("Window", 2_000_000_000_000),
        ("Tea", 2_100_000_000_000),
        ("Tiles", 1),
    ] {
        db.update(
            Owner,
            Update {
                operation_id: id(),
                task_id: name.into(),
                edit: gtd_core::Edit::SetReminder {
                    expected_version: 0,
                    at_ms: Some(at),
                },
            },
            1,
        )
        .unwrap();
    }
    let (home, capture) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "reminders");
    assert_eq!(
        rt.state
            .visible()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["Window", "Tea"]
    );
    assert!(rt.find("scheduled").is_none());
    assert!(rt.find("surfaced").is_none());
    assert!(rt.find("reminder-Tiles").is_none());
    assert_eq!(rt.state.task_view().count(List::Reminders), 2);
    assert_eq!(rt.state.task_view().surfaced_outside_next(), 0);
    click(&mut rt, "next");
    assert!(rt.find("reminder-Tiles").is_some() && rt.find("task-Tiles").is_some());
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 3);
    click(&mut rt, "panel-bulk-delete");
    let Some(task_actions::TaskAction::BulkDelete(items)) = &rt.state.task_action else {
        panic!("missing preview")
    };
    assert_eq!(items.len(), 3);
    click(&mut rt, "cancel-delete");
    click(&mut rt, "reminders");
    assert!(rt.state.selection.ids.is_empty());
    click(&mut rt, "reminder-Window");
    selection_key(&mut rt, Key::Down, Mods::SHIFT);
    assert!(rt.state.selection.ids.contains("Tea"));
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    assert!(rt.find("reminder-Tea").is_none());
    assert!(rt.state.selection.ids.is_empty());
    click(&mut rt, "reminder-Window");
    rt.frame(0.25);
    click(&mut rt, "task-actions");
    click(&mut rt, "maybe-later");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("reminder-Window").is_none());
    assert!(rt.state.visible().next().is_none());
    click(&mut rt, "next");
    click(&mut rt, "reminder-Tiles");
    rt.frame(0.25);
    click(&mut rt, "task-actions");
    click(&mut rt, "delete-task");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.visible().next().is_none());
    click(&mut rt, "all");
    assert!(rt.find("later-group").is_none());
    assert!(rt.find("task-Window").is_none());
    assert_eq!(rt.state.rows(List::All).count(), 0);
    assert_eq!(rt.state.rows(List::MaybeLater).count(), 1);
    click(&mut rt, "place-project-Kitchen");
    click(&mut rt, "later-group");
    assert!(rt.find("task-Window").is_some());
    open_more_list(&mut rt, "later");
    click(&mut rt, "task-Window");
    rt.frame(0.25);
    click(&mut rt, "task-actions");
    click(&mut rt, "maybe-later");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("task-Window").is_none());
    click(&mut rt, "all");
    assert!(rt.find("task-Window").is_some());
    let task = db.detail(Owner, "Window").unwrap().unwrap();
    assert!(!task.maybe_later && !task.next && task.reminder_ms.is_none());
    assert_eq!(db.rows(Owner, List::Reminders).unwrap().len(), 1);
    drop((rt, capture, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn maybe_later_has_independent_search_and_promotes_to_next() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let task = db.detail(Owner, "Window").unwrap().unwrap();
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: task.id,
            edit: gtd_core::Edit::SetMaybeLater {
                revision: task.revision,
                later: true,
            },
        },
        10,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.later_tasks.len() == 1);
    click(&mut rt, "more");
    assert!(rt.find("later").unwrap().1 < rt.find("history").unwrap().1);
    assert_eq!(rt.state.rows(List::All).count(), 2);
    rt.key(Key::Command('f').into());
    rt.frame(0.3);
    enter(&mut rt, "Window");
    assert!(rt.state.visible().next().is_none());
    open_more_list(&mut rt, "later");
    assert!(!rt.state.settings().active());
    click(&mut rt, "next-Window");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.visible().next().is_none());
    click(&mut rt, "next");
    assert!(rt.find("task-Window").is_some());
    click(&mut rt, "all");
    assert_eq!(rt.state.visible().next().unwrap().id, "Window");
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn surfaced_actions_reschedule_promote_and_dismiss_the_displayed_occurrence() {
    use gtd_core::Reminder;
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    for (task, next) in [("Tea", false), ("Sam", true), ("Book", false)] {
        db.capture_with_reminder(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: task.into(),
                title: task.into(),
                next,
            },
            Location::Unfiled,
            Some(Reminder::Day("2020-01-15".into())),
            1,
        )
        .unwrap();
    }
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime((820., 800.), Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "next");
    click(&mut rt, "reminder-Tea");
    rt.frame(0.3);
    assert!(rt.find("edit-reminder").is_some());
    for action in [
        "dismiss-reminder",
        "remind-later",
        "reminder-make-next",
        "maybe-later",
        "keep-active",
    ] {
        assert!(rt.find(action).is_none());
    }
    click(&mut rt, "task-actions");
    click(&mut rt, "remind-later");
    rt.frame(0.3);
    let picker = &rt.state.reminder.as_ref().unwrap().picker;
    let tomorrow = picker.today.add_days(1).unwrap();
    assert_eq!(picker.day, tomorrow);
    assert!(!picker.timed);
    click(&mut rt, "save-reminder");
    until(&mut rt, |s| !s.pending);
    let task = db.detail(Owner, "Tea").unwrap().unwrap();
    assert_eq!(task.reminder_day, Some(tomorrow.to_string()));
    assert!(!task.next);
    assert!(rt.find("dismiss-reminder").is_none());
    assert!(rt.find("upcoming").is_some());
    click(&mut rt, "reminder-Sam");
    rt.frame(0.3);
    click(&mut rt, "task-actions");
    assert!(rt.find("reminder-make-next").is_none());
    click(&mut rt, "dismiss-reminder");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("reminder-Sam").is_none());
    assert!(rt.find("task-Sam").is_some());
    task_menu(&mut rt, "reminder-Book");
    click(&mut rt, "reminder-make-next");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("task-Book").is_some());
    assert!(rt.find("surfaced").is_none());
    let after = Library::open(&path).unwrap();
    let chosen = after.rows(Owner, List::Next).unwrap();
    assert_eq!(chosen.len(), 2);
    assert!(chosen.iter().all(|task| task.reminder_ms.is_none()));
    assert_eq!(after.rows(Owner, List::Reminders).unwrap().len(), 1);
    drop((rt, panel, db, after));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn stale_dismiss_leaves_a_replacement_visible() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.capture_with_reminder(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "Tea".into(),
            title: "Tea".into(),
            next: false,
        },
        Location::Unfiled,
        Some(gtd_core::Reminder::At(1)),
        1,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 1);
    click(&mut rt, "next");
    click(&mut rt, "reminder-Tea");
    rt.frame(0.3);
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Tea".into(),
            edit: gtd_core::Edit::SetReminder {
                expected_version: 1,
                at_ms: Some(2),
            },
        },
        3,
    )
    .unwrap();
    click(&mut rt, "task-actions");
    click(&mut rt, "dismiss-reminder");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.status.is_some());
    assert_eq!(rt.state.detail().unwrap().reminder_ms, Some(2));
    assert_eq!(
        db.detail(Owner, "Tea").unwrap().unwrap().reminder_ms,
        Some(2)
    );
    click(&mut rt, "task-actions");
    click(&mut rt, "dismiss-reminder");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.detail().is_none());
    let task = db.detail(Owner, "Tea").unwrap().unwrap();
    assert!(task.reminder_ms.is_none() && task.completed_ms.is_none() && !task.next);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn inactivity_settings_save_independently_and_reload_after_a_conflict() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, _capture, settings) = fixture_apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut window = settings.headless_runtime(SETTINGS, Env::default());
    window.frame(0.);
    click(&mut window, "settings-library");
    until(&mut window, |s| s.saved.is_some());
    window.frame(0.3);
    assert_eq!(window.state.draft, gtd_core::InactivityPolicy::default());
    for _ in 0..3 {
        click(&mut window, "inactivity-next-minus");
    }
    assert_eq!(window.state.draft.next_days, Some(1));
    click(&mut window, "inactivity-later-toggle");
    window.frame(0.3);
    assert!(window.find("inactivity-later-plus").is_none());
    assert_eq!(db.inactivity_policy(Owner).unwrap().later_days, Some(14));
    click(&mut window, "inactivity-save");
    until(&mut window, |s| !s.pending);
    let saved = Library::open(&path)
        .unwrap()
        .inactivity_policy(Owner)
        .unwrap();
    assert_eq!((saved.next_days, saved.later_days), (Some(1), None));
    until(&mut rt, |s| s.inactivity == saved);

    window.frame(0.3);
    click(&mut window, "inactivity-next-toggle");
    click(&mut window, "inactivity-later-toggle");
    window.frame(0.3);
    click(&mut window, "inactivity-later-plus");
    assert_eq!(window.state.draft.next_days, None);
    assert_eq!(window.state.draft.later_days, Some(15));
    db.set_inactivity_policy(
        Owner,
        gtd_core::SetInactivityPolicy {
            operation_id: id(),
            expected_revision: saved.revision,
            next_days: Some(8),
            later_days: Some(28),
        },
        now_ms(),
    )
    .unwrap();
    click(&mut window, "inactivity-save");
    until(&mut window, |s| !s.pending);
    assert!(window.state.status.unwrap().contains("changed elsewhere"));
    assert_eq!(window.state.draft.next_days, Some(8));
    assert_eq!(window.state.draft, db.inactivity_policy(Owner).unwrap());
    assert!(!window.state.dirty());
}

#[test]
fn opening_the_task_menu_leaves_eligibility_unchanged() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Tea");
    rt.frame(0.3);
    let before = rt.state.detail().unwrap();
    let sequence = before.activity_sequence;
    assert_eq!(
        before.inactivity_action(rt.state.inactivity, rt.state.clock_ms),
        Some(gtd_core::InactivityAction::Shelve)
    );
    click(&mut rt, "task-actions");
    assert!(rt.find("keep-active").is_none());
    click(&mut rt, "dismiss-task-action");
    let after = db.detail(Owner, "Tea").unwrap().unwrap();
    assert_eq!(after.activity_sequence, sequence);
    assert_eq!(
        after.inactivity_action(rt.state.inactivity, rt.state.clock_ms),
        Some(gtd_core::InactivityAction::Shelve)
    );
}

#[test]
fn library_rules_align_day_controls_and_keep_actions_visible() {
    let path = std::env::temp_dir().join(id());
    let _db = focus_fixture(&path);
    for size in [(360., 540.), SETTINGS] {
        let (_home, _capture, settings) = fixture_apps(path.clone());
        let mut rt = settings.headless_runtime(size, Env::default());
        rt.frame(0.);
        click(&mut rt, "settings-library");
        until(&mut rt, |s| s.saved.is_some());
        rt.frame(0.3);
        click(&mut rt, "retention-toggle");
        click(&mut rt, "inactivity-next-minus");
        click(&mut rt, "inactivity-next-minus");
        assert_eq!(rt.state.draft.next_days, Some(1));
        let [_, footer, _, height] = rt.presented("inactivity-actions").unwrap().0;
        assert!((footer + height - size.1).abs() < 1.);
        for suffix in ["minus", "value", "plus"] {
            let [left, _, width, _] = rt
                .presented(&format!("inactivity-next-{suffix}"))
                .unwrap()
                .0;
            for rule in ["inactivity-later", "retention"] {
                let [x, y, w, h] = rt.presented(&format!("{rule}-{suffix}")).unwrap().0;
                assert_eq!((left, width), (x, w));
                assert!(x + w <= size.0 && y + h <= footer);
            }
        }
        let (save_x, _) = rt.find("inactivity-save").unwrap();
        click(&mut rt, "inactivity-save");
        until(&mut rt, |s| s.preview().is_some());
        rt.frame(0.3);
        let [x, _, w, _] = rt.presented("retention-confirm").unwrap().0;
        assert!(x + w < save_x);
    }
}

#[test]
fn settings_retry_after_the_library_becomes_available() {
    let root = std::env::temp_dir().join(id());
    std::fs::write(&root, "block library creation").unwrap();
    let (_, _, settings) = fixture_apps(root.join("test.db"));
    let mut window = settings.headless_runtime(SETTINGS, Env::default());
    until(&mut window, |s| !s.loading_clients);
    window.frame(0.3);
    assert!(window.state.access_status.is_some());
    assert!(window.find("mcp-enabled").is_none());
    click(&mut window, "settings-library");
    until(&mut window, |s| !s.pending);
    window.frame(0.3);
    assert!(window.state.saved.is_none());
    assert!(window.find("inactivity-save").is_none());
    std::fs::remove_file(&root).unwrap();
    click(&mut window, "inactivity-retry");
    until(&mut window, |s| s.saved.is_some());
    window.frame(0.3);
    click(&mut window, "inactivity-next-toggle");
    assert!(window.state.dirty());
    click(&mut window, "settings-device");
    until(&mut window, |s| s.access.is_some());
    window.frame(0.3);
    assert!(window.find("mcp-enabled").is_some());
    assert!(window.find("settings-done").is_none());
    click(&mut window, "review-library");
    assert!(window.state.dirty());
    click(&mut window, "settings-done");
    assert!(!window.state.dirty());
}

const DAY_MS: i64 = 86_400_000;

fn sweep_fixture(path: &std::path::Path, tasks: &[(&str, i64)]) -> Library {
    let mut db = Library::open(path).unwrap();
    for &(name, created) in tasks {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: name.into(),
                title: name.into(),
                next: true,
            },
            created,
        )
        .unwrap();
    }
    db
}

#[test]
fn startup_and_policy_save_apply_inactivity_and_show_the_reason_until_restored() {
    let path = std::env::temp_dir().join(id());
    let db = sweep_fixture(
        &path,
        &[("Tea", DAY_MS), ("Sam", 12 * DAY_MS), ("Pat", 13 * DAY_MS)],
    );
    let (home, _, settings) = apps_with_sweeps(path, Some(inactivity::Sweeps::new(|| 15 * DAY_MS)));
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut window = settings.headless_runtime(SETTINGS, Env::default());
    until(&mut rt, |s| s.status.is_none());
    assert_eq!(rt.state.data.later_tasks.len(), 1);
    assert_eq!(rt.state.data.next_tasks.len(), 1);
    assert_eq!(rt.state.data.next_tasks[0].id, "Pat");
    assert_eq!(rt.state.data.tasks.len(), 2);
    open_more_list(&mut rt, "later");
    click(&mut rt, "task-Tea");
    rt.frame(0.3);
    assert!(rt.find("auto-shelved").is_some());
    assert!(rt.find("reverse-inactivity").is_some());
    assert!(rt.state.automation.removed_from_next.contains("Sam"));
    click(&mut rt, "activity");
    click(&mut rt, "feed-all");
    search_ready(&mut rt);
    let changes: Vec<_> = rt
        .state
        .find
        .page
        .hits
        .iter()
        .filter_map(|e| e.event.as_ref())
        .filter(|e| e.automatic())
        .collect();
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().any(|e| e.action == "moved to Maybe Later"));
    assert!(changes.iter().any(|e| e.action == "removed from Next"));
    click(&mut rt, "close-feed");

    window.frame(0.);
    click(&mut window, "settings-library");
    until(&mut window, |s| s.saved.is_some());
    window.frame(0.3);
    click(&mut window, "inactivity-next-minus");
    window.frame(0.3);
    click(&mut window, "inactivity-save");
    until(&mut window, |s| !s.pending);
    until(&mut rt, |s| s.data.next_tasks.is_empty());
    assert_eq!(db.rows(Owner, List::All).unwrap().len(), 2);
    assert!(!db.detail(Owner, "Pat").unwrap().unwrap().next);
    click(&mut rt, "task-actions");
    click(&mut rt, "maybe-later");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.data.later_tasks.is_empty());
    assert!(!db.detail(Owner, "Tea").unwrap().unwrap().auto_shelved);
}

#[test]
fn periodic_inactivity_waits_for_a_draft_and_retries_on_the_next_tick() {
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering::SeqCst},
    };
    let path = std::env::temp_dir().join(id());
    let db = sweep_fixture(&path, &[("Tea", DAY_MS)]);
    let due = 15 * DAY_MS;
    let now = Arc::new(AtomicI64::new(due - 15 * 60_000));
    let clock = now.clone();
    let sweeps = inactivity::Sweeps::new(move || clock.load(SeqCst));
    let (home, _, _) = apps_with_sweeps(path, Some(sweeps));
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Tea");
    rt.frame(0.3);
    click(&mut rt, "rename");
    enter(&mut rt, "Revised");
    now.store(due, SeqCst);
    for _ in 0..2 {
        rt.state.status = Some("Loading…");
        rt.state.worker.send(Request::Refresh).unwrap();
        until(&mut rt, |s| s.status.is_none());
    }
    assert_eq!(rt.state.draft.as_ref().unwrap().text.text, "Revised");
    assert!(db.rows(Owner, List::MaybeLater).unwrap().is_empty());
    click(&mut rt, "discard");
    now.store(due + 15_000, SeqCst);
    rt.state.worker.send(Request::Refresh).unwrap();
    until(&mut rt, |s| s.data.later_tasks.len() == 1);
    assert!(rt.state.detail().is_none());
    assert!(rt.state.data.tasks.is_empty());
    assert!(db.detail(Owner, "Tea").unwrap().unwrap().auto_shelved);
}

#[test]
fn refresh_closes_the_menu_when_the_task_moves_out_of_view() {
    let path = std::env::temp_dir().join(id());
    let mut db = sweep_fixture(&path, &[("Tea", DAY_MS)]);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Tea");
    rt.frame(0.3);
    click(&mut rt, "task-actions");
    assert!(rt.find("task-menu").is_some());
    let now = 15 * DAY_MS;
    let candidate = db
        .inactivity_candidates(Owner, now, 1)
        .unwrap()
        .pop()
        .unwrap();
    db.apply_inactivity(Owner, candidate, now).unwrap();
    rt.state.worker.send(Request::Refresh).unwrap();
    until(&mut rt, |s| s.data.later_tasks.len() == 1);
    assert!(rt.state.task_action.is_none());
    assert!(rt.find("task-menu").is_none());
}

#[test]
fn inspector_restore_returns_a_former_next_task_to_all_with_notes() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _capture) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Window");
    rt.frame(0.25);
    click(&mut rt, "task-actions");
    click(&mut rt, "drop-task");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("task-Window").is_none());
    assert_eq!(db.rows(Owner, List::Dropped).unwrap()[0].note_count, 1);
    open_more_list(&mut rt, "dropped");
    click(&mut rt, "task-Window");
    rt.frame(0.25);
    assert!(rt.find("retention-Window").is_some());
    for key in ["restore-Window", "next-Window", "trash-task", "detail-next"] {
        assert!(rt.find(key).is_some());
    }
    for key in ["done-Window", "rename", "move-task"] {
        assert!(rt.find(key).is_none());
    }
    click(&mut rt, "restore-dropped");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.visible().next().is_none());
    click(&mut rt, "all");
    assert!(rt.find("task-Window").is_some());
    let restored = db.detail(Owner, "Window").unwrap().unwrap();
    assert!(!restored.next && restored.dropped.is_none());
    assert_eq!(restored.note_count, 1);
    assert_eq!(restored.project_id.as_deref(), Some("Kitchen"));
}

#[test]
fn dropped_row_and_inspector_use_the_normal_next_controls() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for key in ["Window", "Tiles", "Tea"] {
        db.update(
            Owner,
            Update {
                operation_id: id(),
                task_id: key.into(),
                edit: gtd_core::Edit::DropTask { revision: 1 },
            },
            6,
        )
        .unwrap();
    }
    let (home, _capture) = apps(path);
    let mut rt = home.headless_runtime((880., 600.), Env::default());
    until(&mut rt, |s| s.data.dropped.len() == 3);
    open_more_list(&mut rt, "dropped");
    click(&mut rt, "restore-Window");
    until(&mut rt, |s| !s.pending);
    assert!(!db.rows(Owner, List::All).unwrap()[0].next);
    click(&mut rt, "next-Tiles");
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].id, "Tiles");
    click(&mut rt, "task-Tea");
    rt.frame(0.25);
    click(&mut rt, "trash-task");
    assert!(rt.find("confirm-delete").is_some());
    click(&mut rt, "cancel-delete");
    assert_eq!(db.rows(Owner, List::Dropped).unwrap().len(), 1);
    click(&mut rt, "detail-next");
    until(&mut rt, |s| !s.pending);
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
    assert_eq!(db.rows(Owner, List::Next).unwrap().len(), 2);
}

fn modified_click(rt: &mut Runtime<Home>, key: &str, mods: Mods) {
    rt.physical_input(rune::PhysicalInput::Modifiers(mods));
    click(rt, key);
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::NONE));
    rt.frame(0.);
}

#[test]
fn command_click_toggles_rows_and_completes_only_the_selection() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    assert!(rt.find("bulk-actions").is_none());
    assert!(rt.find("select").is_none());
    click(&mut rt, "task-Tea");
    modified_click(&mut rt, "task-Window", Mods::CMD);
    modified_click(&mut rt, "task-Tiles", Mods::CMD);
    modified_click(&mut rt, "task-Window", Mods::CMD);
    assert!(rt.state.detail().is_none());
    assert!(rt.find("done-Tea").is_some());
    assert_eq!(rt.state.selection.ids.len(), 2);
    click(&mut rt, "panel-bulk-complete");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.selection.ids.is_empty());
    assert_eq!(rt.state.selection.focus.as_deref(), Some("Window"));
    assert!(rt.find("checked-Tea").is_some());
    assert!(rt.find("checked-Tiles").is_some());
    assert_eq!(db.rows(Owner, List::All).unwrap()[0].id, "Window");
    assert_eq!(db.rows(Owner, List::History).unwrap().len(), 3);
    assert_eq!(db.search_notes(Owner, "").unwrap().len(), 4);
}

#[test]
fn modified_click_range_filter_and_navigation_scope_selection() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let keys = rt
        .state
        .visible()
        .map(|t| format!("task-{}", t.id))
        .collect::<Vec<_>>();
    modified_click(&mut rt, &keys[0], Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 1);
    modified_click(&mut rt, &keys[2], Mods::SHIFT);
    assert_eq!(rt.state.selection.ids.len(), 3);
    filter(&mut rt, "filter-project-id-Kitchen");
    assert_eq!(rt.state.selection.ids.len(), 2);
    click(&mut rt, "panel-bulk-delete");
    click(&mut rt, "cancel-delete");
    assert_eq!(db.rows(Owner, List::All).unwrap().len(), 3);
    click(&mut rt, "panel-bulk-delete");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.rows(Owner, List::All).unwrap()[0].id, "Tea");
    assert_eq!(db.search_notes(Owner, "").unwrap().len(), 2);
    click(&mut rt, "clear-filters");
    click(&mut rt, "task-Tea");
    assert_eq!(rt.state.detail().unwrap().id, "Tea");
    click(&mut rt, "next");
    assert!(rt.state.selection.ids.is_empty());
}

#[test]
fn notes_can_be_selected_and_deleted_without_deleting_tasks() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "notes");
    let first = db.search_notes(Owner, "").unwrap().remove(0);
    modified_click(&mut rt, &format!("note-{}", first.id), Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 1);
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 4);
    assert!(rt.find("panel-bulk-complete").is_none());
    click(&mut rt, "panel-bulk-delete");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(db.search_notes(Owner, "").unwrap().is_empty());
    assert_eq!(db.rows(Owner, List::All).unwrap().len(), 3);
}

#[test]
fn selection_cancels_without_activity_and_bulk_drop_restores_to_all() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let before = db.detail(Owner, "Tea").unwrap();
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Tea");
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.selection.ids.is_empty());
    assert!(rt.find("details").is_none());
    assert!(rt.find("bulk-actions").is_none());
    assert_eq!(db.detail(Owner, "Tea").unwrap(), before);
    click(&mut rt, "more");
    for (view, action) in [
        ("all", "panel-bulk-drop"),
        ("dropped", "panel-bulk-restore"),
    ] {
        click(&mut rt, view);
        rt.key(Key::Command('a').into());
        rt.frame(0.);
        assert_eq!(rt.state.selection.ids.len(), 3);
        click(&mut rt, action);
        until(&mut rt, |s| !s.pending);
        assert!(rt.state.selection.ids.is_empty());
    }
    assert_eq!(db.rows(Owner, List::All).unwrap().len(), 3);
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
}

fn save_capture(panel: &mut Runtime<CapturePanel>, title: &str) {
    panel.frame(0.1);
    panel.key(Key::Text(title.into()).into());
    panel.frame(0.016);
    panel.key(Key::Enter.into());
    panel.frame(0.016);
    until(panel, |s| !s.busy);
    assert!(panel.state.error.is_none());
    assert!(panel.state.title.text.is_empty());
}

#[test]
fn project_toolbar_and_global_quick_entry_save_to_distinct_destinations() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, capture) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    panel.frame(0.);
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    click(&mut rt, "place-project-Kitchen");
    click(&mut rt, "open");
    panel.frame(0.);
    assert!(panel.state.heading().contains("Home  /  Kitchen"));
    save_capture(&mut panel, "Order glass");
    until(&mut rt, |s| s.visible().any(|t| t.title == "Order glass"));
    rt.key(Key::Command('n').into());
    rt.frame(0.);
    panel.frame(0.);
    assert!(panel.state.heading().contains("Home  /  Kitchen"));
    save_capture(&mut panel, "Order hinges");
    until(&mut rt, |s| s.visible().any(|t| t.title == "Order hinges"));
    panel.state.quick_entry();
    panel.frame(0.);
    assert_eq!(panel.state.heading(), "Quick entry");
    save_capture(&mut panel, "Call Sam");
    until(&mut rt, |s| {
        s.data.tasks.iter().any(|t| t.title == "Call Sam")
    });
    assert!(rt.state.visible().all(|t| t.title != "Call Sam"));
    drop((db, rt, panel));
    let db = Library::open(&path).unwrap();
    for title in ["Order glass", "Order hinges"] {
        let project = &db.search_titles(Owner, title).unwrap()[0];
        assert_eq!(project.location(), Location::Project("Kitchen".into()));
        assert_eq!(project.area_id.as_deref(), Some("Home"));
    }
    let quick = &db.search_titles(Owner, "Call Sam").unwrap()[0];
    assert_eq!(quick.location(), Location::Unfiled);
    assert!(!quick.next && quick.reminder_ms.is_none());
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn toolbar_combines_view_defaults_with_area_or_project_filter() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, capture) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut panel = capture.headless_runtime(EXPANDED_PANEL, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    until(&mut panel, |s| s.today.is_some());
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    click(&mut rt, "next");
    click(&mut rt, "open");
    panel.frame(0.);
    assert!(panel.find("save-next").is_none());
    assert!(panel.state.heading().contains("Next"));
    save_capture(&mut panel, "Buy paint");
    until(&mut rt, |s| s.visible().any(|t| t.title == "Buy paint"));
    assert_eq!(
        db.rows(Owner, List::Next).unwrap()[0].location(),
        Location::Area("Home".into())
    );
    click(&mut rt, "reminders");
    filter(&mut rt, "filter-project-id-Kitchen");
    click(&mut rt, "open");
    panel.frame(0.);
    assert!(panel.state.reminder.is_some());
    assert!(panel.find("save-next").is_some());
    save_capture(&mut panel, "Check paint");
    let scheduled = &db.rows(Owner, List::Reminders).unwrap()[0];
    assert_eq!(scheduled.location(), Location::Project("Kitchen".into()));
    assert!(!scheduled.next);
    click(&mut rt, "place-project-Kitchen");
    filter(&mut rt, "filter-Next-In Next");
    rt.key(Key::Command('n').into());
    rt.frame(0.);
    save_capture(&mut panel, "Order brushes");
    let task = &db.search_titles(Owner, "Order brushes").unwrap()[0];
    assert_eq!(task.location(), Location::Project("Kitchen".into()));
    assert!(task.next && task.reminder_ms.is_none());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

fn selection_rows(rt: &Runtime<Home>) -> Vec<String> {
    rt.state
        .visible()
        .map(|task| format!("task-{}", task.id))
        .collect()
}

fn selection_key(rt: &mut Runtime<Home>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

#[test]
fn selection_reverses_ranges_and_keeps_rows_and_inspector_in_place() {
    for width in [540., 1120.] {
        let path = std::env::temp_dir().join(id());
        let db = focus_fixture(&path);
        let (home, _) = apps(path);
        let mut rt = home.headless_runtime((width, 740.), Env::default());
        until(&mut rt, |s| s.data.tasks.len() == 3);
        let rows = selection_rows(&rt);
        click(&mut rt, &rows[0]);
        let fields = ["list", "done-Tea", "next-Tea", "title-Tea"];
        let bounds = fields.map(|key| rt.presented(key).unwrap().0);
        let panel = rt.presented("details").unwrap().0;
        modified_click(&mut rt, &rows[2], Mods::SHIFT);
        assert_eq!(rt.state.selection.ids.len(), 3);
        assert_eq!(rt.presented("selection-details").unwrap().0, panel);
        assert_eq!(fields.map(|key| rt.presented(key).unwrap().0), bounds);
        modified_click(&mut rt, &rows[1], Mods::SHIFT);
        assert_eq!(rt.state.selection.ids.len(), 2);
        assert!(!rt.state.selection.ids.contains(&rows[2][5..]));
        modified_click(&mut rt, &rows[1], Mods::CMD);
        assert_eq!(rt.state.detail().unwrap().id, rows[0][5..]);
        assert_eq!(rt.presented("details").unwrap().0, panel);
        modified_click(&mut rt, &rows[2], Mods::CMD);
        click(&mut rt, &rows[1]);
        assert_eq!(rt.state.detail().unwrap().id, rows[1][5..]);
        assert!(rt.find("select").is_none());
        let [x, y, _, h] = rt.presented("list").unwrap().0;
        rt.pointer_down(x + 20., y + h - 15.);
        rt.pointer_up(x + 20., y + h - 15.);
        rt.frame(0.);
        assert!(rt.state.selection.ids.is_empty());
        assert!(rt.find("details").is_none());
        assert_eq!(db.rows(Owner, List::All).unwrap().len(), 3);
    }
}

#[test]
fn selection_keyboard_reverses_across_anchor_and_respects_text_focus() {
    let path = std::env::temp_dir().join(id());
    let _db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let rows = selection_rows(&rt);
    click(&mut rt, &rows[1]);
    selection_key(&mut rt, Key::Down, Mods::SHIFT);
    assert_eq!(rt.state.selection.ids.len(), 2);
    selection_key(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(rt.state.detail().unwrap().id, rows[1][5..]);
    selection_key(&mut rt, Key::Up, Mods::SHIFT);
    assert!(rt.state.selection.ids.contains(&rows[0][5..]));
    assert!(!rt.state.selection.ids.contains(&rows[2][5..]));
    selection_key(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(rt.state.detail().unwrap().id, rows[1][5..]);
    click(&mut rt, "rename");
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    enter(&mut rt, "Replacement");
    assert_eq!(rt.state.draft.as_ref().unwrap().text.text, "Replacement");
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 3);
    assert!(rt.find("select").is_none());
    assert!(rt.find("bulk-actions").is_none());
    assert!(rt.find("selection-details").is_some());
    assert!(rt.find("selection-count").is_none());
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.selection.ids.is_empty());
    assert!(rt.find("selection-details").is_none());
    assert!(rt.find("selection-count").is_none());
    click(&mut rt, "search");
    enter(&mut rt, "Tea");
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    enter(&mut rt, "Tiles");
    assert_eq!(rt.state.settings().query.text, "Tiles");
    assert!(rt.state.selection.ids.is_empty());
}

#[test]
fn selection_scrolls_to_the_keyboard_endpoint_and_preserves_disjoint_ranges() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    const COUNT: usize = 96;
    for n in 0..COUNT {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: n.to_string(),
                title: format!("Item {n}"),
                next: n + 1 < COUNT,
            },
            1,
        )
        .unwrap();
    }
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == COUNT);
    click(&mut rt, "next");
    click(&mut rt, "all");
    let rows = selection_rows(&rt);
    assert!(rt.presented(&rows[COUNT - 1]).is_none());
    assert_eq!(
        rt.presented(&rows[0]).unwrap().0[1],
        rt.presented("list").unwrap().0[1]
    );
    click(&mut rt, &rows[0]);
    modified_click(&mut rt, &rows[3], Mods::CMD);
    modified_click(&mut rt, &rows[5], Mods::CMD | Mods::SHIFT);
    assert_eq!(rt.state.selection.ids.len(), 4);
    modified_click(&mut rt, &rows[4], Mods::CMD | Mods::SHIFT);
    assert_eq!(rt.state.selection.ids.len(), 3);
    assert!(rt.state.selection.ids.contains(&rows[0][5..]));
    for _ in 4..COUNT - 1 {
        selection_key(&mut rt, Key::Down, Mods::SHIFT);
    }
    rt.frame(0.3);
    let [_, y, _, h] = rt.presented("list").unwrap().0;
    let [_, last, _, height] = rt.presented(&rows[COUNT - 1]).unwrap().0;
    assert!(
        last >= y && last + height <= y + h + 1.,
        "{last} {height} {y} {h}"
    );
    assert_eq!(rt.state.selection.ids.len(), COUNT - 3);
    selection_key(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.detail().unwrap().id, rows[COUNT - 2][5..]);
}

#[test]
fn selection_context_and_inspector_preserve_scope_after_stale_delete() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Window");
    modified_click(&mut rt, "done-Tea", Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 2);
    let (x, y) = rt.find("task-Window").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.3);
    assert!(rt.find("bulk-menu").is_some());
    click(&mut rt, "bulk-delete");
    db.append(
        Owner,
        gtd_core::AppendNote {
            note_id: id(),
            operation_id: id(),
            body: "New note".into(),
            sources: vec![],
            task_id: Some("Window".into()),
        },
        10,
    )
    .unwrap();
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.status.unwrap().contains("Nothing changed"));
    assert_eq!(rt.state.selection.ids.len(), 2);
    assert_eq!(db.rows(Owner, List::All).unwrap().len(), 3);
    click(&mut rt, "panel-bulk-delete");
    click(&mut rt, "confirm-delete");
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.rows(Owner, List::All).unwrap()[0].id, "Tiles");
    assert_eq!(rt.state.selection.focus.as_deref(), Some("Tiles"));
}

#[test]
fn selection_notes_follow_keyboard_and_escape_clears() {
    let path = std::env::temp_dir().join(id());
    let _db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "notes");
    selection_key(&mut rt, Key::Down, Mods::NONE);
    let first = rt.state.note_detail().unwrap().id.clone();
    let bounds = rt.presented("note-inspector").unwrap().0;
    selection_key(&mut rt, Key::Down, Mods::SHIFT);
    assert_eq!(rt.presented("selection-details").unwrap().0, bounds);
    assert!(rt.find("panel-bulk-complete").is_none());
    assert!(rt.find("panel-bulk-delete").is_some());
    selection_key(&mut rt, Key::Up, Mods::SHIFT);
    assert_eq!(rt.state.note_detail().unwrap().id, first);
    selection_key(&mut rt, Key::Down, Mods::SHIFT);
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.selection.ids.is_empty());
    assert!(rt.find("selection-details").is_none());
    assert!(rt.find("select").is_none());
}

#[test]
fn task_feedback_keeps_targets_stable_and_respects_reduced_motion() {
    for reduced in [false, true] {
        let path = std::env::temp_dir().join(id());
        let db = focus_fixture(&path);
        let (home, _) = apps(path);
        let mut rt = home.headless_runtime(SIZE, Env::new(!reduced, 1.));
        rt.set_system_reduced_motion(reduced);
        until(&mut rt, |s| s.data.tasks.len() == 3);
        click(&mut rt, "task-Tea");
        rt.frame(0.04);
        let (bounds, opacity) = rt.presented("details").unwrap();
        if reduced {
            assert_eq!(opacity, 1.);
        } else {
            assert!((0.0..1.0).contains(&opacity));
        }
        let preview = "done-Tea/check-preview";
        assert_eq!(rt.presented(preview).unwrap().1, 0.);
        let target = rt.find("done-Tea").unwrap();
        rt.pointer_move(target.0, target.1);
        for _ in 0..15 {
            rt.frame(1. / 60.);
        }
        assert_eq!(rt.presented("details"), Some((bounds, 1.)));
        assert_eq!(rt.find("done-Tea"), Some(target));
        assert!(rt.presented(preview).unwrap().1 > 0.);
        assert_eq!(rt.presented("done-Tiles/check-preview").unwrap().1, 0.);
        assert!(
            db.detail(Owner, "Tea")
                .unwrap()
                .unwrap()
                .completed_ms
                .is_none()
        );
        click(&mut rt, "done-Tea");
        until(&mut rt, |s| !s.pending);
        assert_eq!(rt.find("checked-Tea").unwrap().1, target.1);
        assert!(rt.find("done-Tea").is_none());
        assert!(
            db.rows(Owner, List::History)
                .unwrap()
                .iter()
                .any(|t| t.id == "Tea")
        );
    }
}

#[test]
fn selection_survives_row_actions_and_filters_to_one_inspector() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let tint = "next-Tea/next-tint";
    assert!(rt.find(tint).is_some());
    click(&mut rt, "task-Tea");
    modified_click(&mut rt, "next-Window", Mods::CMD);
    assert!(db.detail(Owner, "Window").unwrap().unwrap().next);
    click(&mut rt, "next-Tea");
    until(&mut rt, |s| !s.pending);
    assert!(!db.detail(Owner, "Tea").unwrap().unwrap().next);
    assert!(rt.find(tint).is_none());
    assert_eq!(rt.state.selection.ids.len(), 2);
    click(&mut rt, "panel-bulk-next");
    until(&mut rt, |s| !s.pending);
    assert!(db.detail(Owner, "Tea").unwrap().unwrap().next);
    assert!(rt.presented(tint).unwrap().1 < 1.);
    rt.frame(0.2);
    assert_eq!(rt.presented(tint).unwrap().1, 1.);
    click(&mut rt, "task-Tea");
    modified_click(&mut rt, "task-Window", Mods::CMD);
    filter(&mut rt, "filter-project-id-Kitchen");
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    assert!(rt.find("selection-details").is_none());
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 2);
    assert!(!rt.state.selection.ids.contains("Tea"));
    click(&mut rt, "done-Window");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.detail().unwrap().id, "Tiles");
    assert_eq!(db.rows(Owner, List::All).unwrap().len(), 2);
}

#[test]
fn external_agent_update_appears_in_the_open_inspector_without_losing_the_draft() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Window");
    click(&mut rt, "rename");
    enter(&mut rt, "Draft name");
    db.append_in_project(
        gtd_core::Access::Agent,
        "Kitchen",
        gtd_core::AppendNote {
            task_id: Some("Window".into()),
            operation_id: id(),
            note_id: id(),
            body: "Checked the window".into(),
            sources: vec![],
        },
        now_ms(),
    )
    .unwrap();
    until(&mut rt, |s| s.data.unseen.contains_key("Window"));
    assert_eq!(rt.state.draft.as_ref().unwrap().text.text, "Draft name");
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    assert!(rt.find("mark-seen").is_some());
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
}

#[test]
fn review_scans_five_and_can_send_or_return_any_visible_pick() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    for index in 0..10 {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: format!("item-{index}"),
                title: format!("Task {index}"),
                next: false,
            },
            now_ms(),
        )
        .unwrap();
    }
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 10);
    click(&mut rt, "review");
    until(&mut rt, |s| s.review_task().is_some() && !s.pending);
    let page = |s: &Home| {
        s.review_items()
            .iter()
            .take(5)
            .map(|it| it.task_id.clone())
            .collect::<Vec<_>>()
    };
    let first = page(&rt.state);
    assert_eq!(first.len(), 5);
    for key in [
        "sidebar",
        "view-controls",
        "search",
        "open",
        "review-next-list",
    ] {
        assert!(rt.find(key).is_some(), "{key}");
    }
    for task in &first[1..] {
        assert!(rt.find(&format!("review-next-{task}")).is_some());
    }
    click(&mut rt, "review-others");
    let second = page(&rt.state);
    assert!(second.iter().all(|id| !first.contains(id)));
    click(&mut rt, "review-shuffle");
    assert!(db.rows(Owner, List::Next).unwrap().is_empty());
    let shown = page(&rt.state);
    click(&mut rt, &format!("review-task-{}", shown[2]));
    assert_eq!(rt.state.review_task().unwrap().id, shown[2]);
    click(&mut rt, &format!("review-next-{}", shown[4]));
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].id, shown[4]);
    assert_eq!(rt.state.review_task().unwrap().id, shown[2]);
    let remaining = page(&rt.state);
    click(&mut rt, "notes");
    assert!(rt.find("notes-pane").is_some());
    click(&mut rt, "review");
    assert_eq!(page(&rt.state), remaining);
    assert_eq!(rt.state.review_task().unwrap().id, shown[2]);
    assert!(rt.find("review-undo").is_some());
    selection_key(&mut rt, Key::Up, Mods::NONE);
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.rows(Owner, List::Next).unwrap().len(), 2);
    click(&mut rt, &format!("review-return-{}", shown[4]));
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.review_task().unwrap().id, shown[4]);
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].id, shown[2]);
    click(&mut rt, "review-open-next");
    assert_eq!(rt.state.list, List::Next);
    assert!(!rt.state.review.active);
}

#[test]
fn rediscover_resumes_the_same_task_and_undo_works_across_relaunch() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for task in ["Window", "Tiles"] {
        db.update(
            Owner,
            Update {
                task_id: task.into(),
                operation_id: id(),
                edit: gtd_core::Edit::SetMaybeLater {
                    revision: db.detail(Owner, task).unwrap().unwrap().revision,
                    later: true,
                },
            },
            10,
        )
        .unwrap();
    }
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.later_tasks.len() == 2);
    click(&mut rt, "review");
    until(&mut rt, |s| s.review_task().is_some() && !s.pending);
    click(&mut rt, "filters");
    assert!(rt.find("area-choices").is_some());
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    click(&mut rt, "search");
    assert!(rt.state.find.open());
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    assert!(rt.state.review.active);
    let first = rt.state.review_task().unwrap().id.clone();
    let actions = rt.presented("review-keep").unwrap().0;
    selection_key(&mut rt, Key::Escape, Mods::NONE);
    assert!(!rt.state.review.active);
    click(&mut rt, "review");
    assert_eq!(rt.state.review_task().unwrap().id, first);
    selection_key(&mut rt, Key::Left, Mods::NONE);
    until(&mut rt, |s| !s.pending);
    let second = rt.state.review_task().unwrap().id.clone();
    assert_ne!(second, first);
    assert_eq!(rt.presented("review-keep").unwrap().0, actions);
    assert_eq!(db.rows(Owner, List::Dropped).unwrap()[0].id, first);
    drop((rt, panel));
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime((540., 480.), Env::default());
    until(&mut rt, |s| s.data.dropped.len() == 1);
    click(&mut rt, "review");
    assert_eq!(rt.state.review_task().unwrap().id, second);
    selection_key(&mut rt, Key::Command('z'), Mods::CMD);
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.review_task().unwrap().id, first);
    assert!(rt.state.review_task().unwrap().maybe_later);
    click(&mut rt, "review-next");
    until(&mut rt, |s| !s.pending);
    assert!(db.detail(Owner, &first).unwrap().unwrap().next);
    click(&mut rt, "review-switch");
    assert!(rt.find(&format!("review-return-{first}")).is_some());
    selection_key(&mut rt, Key::Left, Mods::NONE);
    assert!(!rt.state.pending);
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
    click(&mut rt, "review-switch");
    selection_key(&mut rt, Key::Right, Mods::NONE);
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.review_task().is_none());
    click(&mut rt, "review-undo");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.review_task().unwrap().id, second);
}

#[test]
fn notes_review_can_keep_a_candidate_as_reference_and_undo() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Tea".into(),
            edit: gtd_core::Edit::SetNext(false),
        },
        10,
    )
    .unwrap();
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "review");
    until(&mut rt, |s| !s.pending);
    let current = rt.state.review_task().unwrap().id.clone();
    click(&mut rt, "review-convert");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.review.active);
    assert!(rt.state.review_items().iter().all(|i| i.task_id != current));
    assert!(db.detail(Owner, &current).unwrap().is_none());
    click(&mut rt, "undo-conversion");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.review_task().unwrap().id, current);
}

#[test]
fn rediscover_respects_area_focus_and_refuses_a_stale_drop() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "review");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("review-drop").is_none());
    click(&mut rt, "all");
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Tea".into(),
            edit: gtd_core::Edit::SetNext(false),
        },
        10,
    )
    .unwrap();
    until(&mut rt, |s| s.review_window().is_some_and(|w| w.available));
    click(&mut rt, "review");
    click(&mut rt, "review-more");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.review_task().unwrap().id, "Tea");
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.review_task().is_none());
    click(&mut rt, "area-selector");
    click(&mut rt, "everything");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.review_task().unwrap().id, "Tea");
    db.append(
        gtd_core::Access::Agent,
        gtd_core::AppendNote {
            task_id: Some("Tea".into()),
            operation_id: id(),
            note_id: id(),
            body: "New context".into(),
            sources: vec![],
        },
        now_ms(),
    )
    .unwrap();
    click(&mut rt, "review-drop");
    until(&mut rt, |s| !s.pending);
    assert!(rt.state.status.unwrap().contains("changed"));
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
    assert!(rt.state.review_task().is_none());
}

fn open_more_list(rt: &mut Runtime<Home>, key: &str) {
    if !rt.state.controls.more_open {
        click(rt, "more");
        rt.frame(0.2);
    }
    click(rt, key);
}

fn library_shortcut(rt: &mut Runtime<Home>) {
    selection_key(
        rt,
        Key::Command('f'),
        Mods {
            cmd: true,
            shift: true,
            ..Default::default()
        },
    );
    rt.frame(0.2);
    assert!(rt.find("library-query").is_some());
}

fn search_for(rt: &mut Runtime<Home>, query: &str) {
    library_shortcut(rt);
    rt.key(Key::Command('a').into());
    enter(rt, query);
    search_ready(rt);
    assert_eq!(rt.state.find.input.text, query);
}

fn search_ready(rt: &mut Runtime<Home>) {
    until(rt, |s| !s.find.loading);
    assert!(!rt.state.find.failed);
    rt.frame(0.2);
}

#[test]
fn library_search_escape_preserves_selection_and_contextual_query() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Window");
    modified_click(
        &mut rt,
        "task-Tiles",
        Mods {
            cmd: true,
            ..Default::default()
        },
    );
    let selected = rt.state.selection.ids.clone();
    search_for(&mut rt, "Kitch");
    assert_eq!(rt.state.find.current().unwrap().id, "Kitchen");
    rt.key(Key::Down.into());
    rt.frame(0.16);
    assert_eq!(rt.state.find.index, 1);
    enter(&mut rt, " ");
    assert!(rt.find("search-preview").is_some());
    rt.key(Key::Escape.into());
    rt.frame(0.1);
    assert!(rt.state.find.open() && !rt.state.find.preview);
    rt.key(Key::Escape.into());
    rt.frame(0.2);
    assert_eq!(rt.state.selection.ids, selected);
    assert!(!rt.state.find.open());
    click(&mut rt, "place-project-Kitchen");
    rt.key(Key::Command('f').into());
    rt.frame(0.2);
    enter(&mut rt, "Brief");
    assert_eq!(rt.state.visible().count(), 0);
    click(&mut rt, "search-library");
    search_ready(&mut rt);
    assert_eq!(rt.state.find.input.text, "Brief");
    assert_eq!(
        rt.state.find.current().unwrap().group,
        gtd_core::SearchGroup::Completed
    );
    rt.key(Key::Escape.into());
    rt.frame(0.2);
    assert_eq!(rt.state.settings().query.text, "Brief");
    assert_eq!(rt.state.org.project().unwrap().id, "Kitchen");
    drop((db, rt));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn library_search_opens_each_destination_and_preserves_the_query() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime((540., 480.), Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    search_for(&mut rt, "Kitchen");
    rt.key(Key::Enter.into());
    rt.frame(0.2);
    assert_eq!(rt.state.org.project().unwrap().id, "Kitchen");
    library_shortcut(&mut rt);
    search_ready(&mut rt);
    assert_eq!(rt.state.find.input.text, "Kitchen");
    click(&mut rt, "find-Tasks");
    search_ready(&mut rt);
    let task = rt.state.find.current().unwrap().id.clone();
    click(&mut rt, "hit-0");
    assert_eq!(rt.state.detail().unwrap().id, task);
    assert!(rt.state.org.scope.is_none());
    search_for(&mut rt, "Window");
    click(&mut rt, "find-Notes");
    search_ready(&mut rt);
    click(&mut rt, "hit-0");
    assert_eq!(rt.state.note_detail().unwrap().body, "Window");
    search_for(&mut rt, "Brief");
    click(&mut rt, "find-Completed");
    search_ready(&mut rt);
    rt.key(Key::Enter.into());
    rt.frame(0.2);
    assert_eq!(rt.state.list, List::History);
    assert_eq!(rt.state.detail().unwrap().id, "Brief");
    drop((db, rt));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn library_search_handles_area_override_refresh_and_fast_typing() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    search_for(&mut rt, "Brief");
    assert!(rt.state.find.page.hits.is_empty());
    click(&mut rt, "find-everywhere");
    search_ready(&mut rt);
    assert_eq!(rt.state.find.page.hits.len(), 2);
    assert_eq!(rt.state.org.focus.as_deref(), Some("Home"));
    click(&mut rt, "find-scope");
    rt.frame(0.2);
    click(&mut rt, "find-area-Work");
    search_ready(&mut rt);
    assert_eq!(rt.state.find.area.as_deref(), Some("Work"));
    click(&mut rt, "clear-library");
    rt.frame(0.2);
    for ch in "agent evidence".chars() {
        enter(&mut rt, &ch.to_string());
    }
    search_ready(&mut rt);
    assert_eq!(rt.state.find.input.text, "agent evidence");
    assert!(rt.state.find.page.hits.is_empty());
    db.append(
        gtd_core::Access::Agent,
        gtd_core::AppendNote {
            operation_id: id(),
            note_id: "late".into(),
            task_id: Some("Brief".into()),
            body: "Agent evidence".into(),
            sources: vec![],
        },
        10,
    )
    .unwrap();
    rt.key(Key::Command('r').into());
    until(&mut rt, |s| {
        s.find.current().is_some_and(|h| h.id == "late")
    });
    rt.key(Key::Enter.into());
    rt.frame(0.2);
    assert_eq!(rt.state.note_detail().unwrap().id, "late");
    assert_eq!(rt.state.org.focus.as_deref(), Some("Work"));
    assert!(rt.state.data.unseen.contains_key("Brief"));
    drop((db, rt));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn library_search_completed_project_its_tasks_and_dropped_are_separate() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for (key, edit) in [
        ("Window", gtd_core::Edit::CompleteTask { result: None }),
        ("Tiles", gtd_core::Edit::DropTask { revision: 1 }),
        (
            "Tea",
            gtd_core::Edit::SetMaybeLater {
                revision: 1,
                later: true,
            },
        ),
    ] {
        db.update(
            Owner,
            Update {
                operation_id: id(),
                task_id: key.into(),
                edit,
            },
            7,
        )
        .unwrap();
    }
    db.close_project(
        Owner,
        gtd_core::CloseProject {
            operation_id: id(),
            project_id: "Kitchen".into(),
        },
        8,
    )
    .unwrap();
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.org.completed.len() == 1);
    search_for(&mut rt, "Kitchen");
    click(&mut rt, "find-Completed");
    search_ready(&mut rt);
    assert_eq!(rt.state.find.page.hits.len(), 2);
    click(&mut rt, "hit-0");
    assert_eq!(rt.state.org.completed_project().unwrap().id, "Kitchen");
    assert!(rt.find("task-Window").is_some());
    search_for(&mut rt, "Window");
    click(&mut rt, "find-Completed");
    search_ready(&mut rt);
    click(&mut rt, "hit-0");
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    assert_eq!(rt.state.list, List::History);
    for (query, list) in [("Tiles", List::Dropped), ("Tea", List::MaybeLater)] {
        search_for(&mut rt, query);
        click(&mut rt, "find-Tasks");
        search_ready(&mut rt);
        click(&mut rt, "hit-0");
        assert_eq!(rt.state.list, list);
        assert_eq!(rt.state.detail().unwrap().id, query);
    }
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn library_search_pages_navigates_and_clears_without_leaking_keys() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for i in 0..45 {
        db.capture_in(
            Owner,
            CaptureTask {
                task_id: id(),
                operation_id: id(),
                title: format!("New entry {i}"),
                next: false,
            },
            Location::Project("Kitchen".into()),
            10,
        )
        .unwrap();
    }
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime((540., 340.), Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 48);
    search_for(&mut rt, "Kitchen");
    assert!(rt.find("all-Tasks").is_some());
    click(&mut rt, "all-Tasks");
    assert_eq!(rt.state.find.group, Some(gtd_core::SearchGroup::Tasks));
    search_ready(&mut rt);
    assert!(rt.state.find.page.more);
    assert_eq!(rt.state.find.page.hits.len(), 40);
    for _ in 0..40 {
        rt.key(Key::Down.into());
        rt.frame(0.02);
    }
    search_ready(&mut rt);
    assert_eq!(rt.state.find.page.hits.len(), 47);
    assert!(!rt.state.find.page.more);
    rt.key(Key::Tab.into());
    search_ready(&mut rt);
    assert_eq!(rt.state.find.group, Some(gtd_core::SearchGroup::Projects));
    click(&mut rt, "clear-library");
    assert!(rt.state.find.page.hits.is_empty());
    enter(&mut rt, "Kitchen");
    rt.key(Key::Escape.into());
    rt.frame(0.2);
    assert!(!rt.state.find.open());
    assert!(rt.state.selection.ids.is_empty());
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn library_search_updates_standalone_notes_and_keeps_drafts_safe() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.append(
        Owner,
        gtd_core::AppendNote {
            operation_id: id(),
            note_id: "loose".into(),
            task_id: None,
            body: "Reference sketch".into(),
            sources: vec![],
        },
        9,
    )
    .unwrap();
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    search_for(&mut rt, "sketch");
    assert_eq!(rt.state.find.current().unwrap().id, "loose");
    db.correct(
        Owner,
        gtd_core::CorrectNote {
            operation_id: id(),
            note_id: "loose".into(),
            revision: 1,
            body: "Reference drawing".into(),
        },
        10,
    )
    .unwrap();
    rt.key(Key::Command('r').into());
    until(&mut rt, |s| s.find.page.hits.is_empty() && !s.find.loading);
    rt.key(Key::Command('a').into());
    enter(&mut rt, "drawing");
    search_ready(&mut rt);
    rt.key(Key::Enter.into());
    rt.frame(0.2);
    assert_eq!(rt.state.note_detail().unwrap().body, "Reference drawing");
    click(&mut rt, "new-note");
    rt.frame(0.2);
    enter(&mut rt, "Keep my work");
    selection_key(
        &mut rt,
        Key::Command('f'),
        Mods {
            cmd: true,
            shift: true,
            ..Default::default()
        },
    );
    assert!(!rt.state.find.open());
    assert_eq!(
        rt.state.journal.composer.as_ref().unwrap().body.text,
        "Keep my work"
    );
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sidebar_disclosures_preserve_context_and_reveal_search_destinations() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let order = [
        "all",
        "next",
        "reminders",
        "notes",
        "review",
        "more",
        "later",
        "history",
        "dropped",
        "toggle-projects",
        "place-project-Kitchen",
    ];
    for key in &order[6..9] {
        assert!(rt.find(key).is_none());
    }
    click(&mut rt, "more");
    rt.frame(0.3);
    let positions = order.map(|key| rt.find(key).unwrap().1);
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    click(&mut rt, "place-project-Kitchen");
    click(&mut rt, "task-Window");
    click(&mut rt, "toggle-projects");
    click(&mut rt, "more");
    rt.frame(0.2);
    assert!(rt.find("place-project-Kitchen").is_none());
    assert!(rt.find("new-project").is_some());
    assert!(rt.find("history").is_none());
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    search_for(&mut rt, "Brief");
    rt.key(Key::Enter.into());
    rt.frame(0.3);
    assert!(rt.find("history").is_some());
    assert!(rt.find("place-project-Kitchen").is_none());
    search_for(&mut rt, "Kitchen");
    rt.key(Key::Enter.into());
    rt.frame(0.3);
    assert!(rt.find("place-project-Kitchen").is_some());
    click(&mut rt, "toggle-projects");
    click(&mut rt, "new-project");
    assert!(rt.find("place-name").is_some());
    click(&mut rt, "cancel-place");
    click(&mut rt, "toggle-projects");
    assert!(rt.find("place-project-Kitchen").is_some());
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

fn agent_update(db: &mut Library, task: &str, body: &str) {
    db.append(
        gtd_core::Access::Agent,
        gtd_core::AppendNote {
            operation_id: id(),
            note_id: id(),
            task_id: Some(task.into()),
            body: body.into(),
            sources: vec![],
        },
        now_ms(),
    )
    .unwrap();
}

#[test]
fn feed_groups_previews_scopes_and_advances_only_after_acknowledgement() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Tea", "First");
    agent_update(&mut db, "Window", "Measure again");
    agent_update(&mut db, "Window", "Oak");
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 2);
    selection_key(
        &mut rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            shift: true,
            ..Default::default()
        },
    );
    rt.frame(0.2);
    assert!(rt.find("activity-feed").is_some());
    assert!(rt.state.find.unseen_only());
    assert_eq!(rt.state.find.page.hits.len(), 2);
    rt.key(Key::Down.into());
    enter(&mut rt, " ");
    assert!(rt.find("search-preview").is_some());
    assert_eq!(
        rt.state.find.current().unwrap().title.as_deref(),
        Some("Tea")
    );
    rt.key(Key::Escape.into());
    rt.frame(0.2);
    click(&mut rt, "find-scope");
    rt.frame(0.2);
    click(&mut rt, "find-area-Home");
    assert_eq!(rt.state.find.page.hits.len(), 1);
    click(&mut rt, "feed-all");
    search_ready(&mut rt);
    assert_eq!(rt.state.find.page.hits.len(), 6);
    click(&mut rt, "close-feed");
    assert_eq!(db.unseen(Owner).unwrap().len(), 3);
    assert_eq!(rt.state.org.focus, None);
    click(&mut rt, "activity");
    assert!(rt.state.find.unseen_only());
    rt.frame(0.2);
    rt.key(Key::Enter.into());
    rt.frame(0.2);
    assert_eq!(
        rt.state.selection.single().map(String::as_str),
        Some("Window")
    );
    agent_update(&mut db, "Window", "Late");
    click(&mut rt, "mark-next");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        rt.state.selection.single().map(String::as_str),
        Some("Window")
    );
    assert_eq!(rt.state.data.unseen["Window"].len(), 1);
    click(&mut rt, "mark-next");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.selection.single().map(String::as_str), Some("Tea"));
    assert!(rt.find("mark-next").is_none());
    click(&mut rt, "mark-seen");
    until(&mut rt, |s| !s.pending);
    assert!(db.unseen(Owner).unwrap().is_empty());
    click(&mut rt, "activity");
    assert!(rt.state.find.unseen_only());
    assert!(rt.state.find.page.hits.is_empty());
    click(&mut rt, "close-feed");
    click(&mut rt, "task-activity");
    assert!(!rt.state.find.unseen_only());
    search_ready(&mut rt);
    assert_eq!(rt.state.find.page.hits.len(), 3);
    assert!(
        rt.state
            .find
            .page
            .hits
            .iter()
            .all(|h| h.event.as_ref().unwrap().task_id == "Tea")
    );
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn activity_search_and_filters_reach_completed_and_shelved_changes() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "Cutout");
    agent_update(&mut db, "Tiles", "Ceramic");
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Tiles".into(),
            edit: gtd_core::Edit::SetMaybeLater {
                revision: 1,
                later: true,
            },
        },
        now_ms(),
    )
    .unwrap();
    db.update(
        gtd_core::Access::Agent,
        Update {
            operation_id: id(),
            task_id: "Tea".into(),
            edit: gtd_core::Edit::CompleteTask { result: None },
        },
        now_ms(),
    )
    .unwrap();
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 3);
    filter(&mut rt, "filter-Activity-Unseen changes");
    assert_eq!(
        rt.state
            .visible()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["Window"]
    );
    click(&mut rt, "activity");
    click(&mut rt, "search-activity");
    enter(&mut rt, "agent ceramic");
    search_ready(&mut rt);
    assert_eq!(rt.state.find.page.hits.len(), 1);
    click(&mut rt, "hit-0");
    assert_eq!(rt.state.list, List::MaybeLater);
    assert_eq!(
        rt.state.selection.single().map(String::as_str),
        Some("Tiles")
    );
    assert!(rt.find("mark-next").is_none());
    search_for(&mut rt, "completed");
    click(&mut rt, "find-Activity");
    search_ready(&mut rt);
    assert_eq!(rt.state.find.page.hits.len(), 2);
    rt.key(Key::Enter.into());
    rt.frame(0.2);
    assert_eq!(rt.state.list, List::History);
    assert_eq!(rt.state.selection.single().map(String::as_str), Some("Tea"));
    assert!(rt.find("mark-seen").is_some());
    assert_eq!(db.unseen(Owner).unwrap().len(), 3);
    let sequence = rt.state.data.unseen["Tea"][0].sequence;
    click(&mut rt, &format!("seen-{sequence}"));
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.list, List::History);
    assert!(rt.find("mark-seen").is_none());
    assert_eq!(db.unseen(Owner).unwrap().len(), 2);
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn project_and_area_defaults_overrides_filters_rename_and_reopen() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let save = |rt: &mut Runtime<Home>, value: &str| {
        rt.frame(0.3);
        rt.key(Key::Command('a').into());
        enter(rt, value);
        assert_eq!(rt.state.management.as_ref().unwrap().input.text, value);
        rt.key(Key::Enter.into());
        rt.frame(0.02);
        until(rt, |s| !s.pending);
        rt.frame(0.3);
        assert!(
            rt.state.management.is_none(),
            "save {value}: {:?}",
            rt.state.management.as_ref().unwrap().error
        );
    };
    click(&mut rt, "area-selector");
    let (x, y) = rt.find("place-Home").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.3);
    click(&mut rt, "assign-area");
    save(&mut rt, "Sam");
    assert_eq!(
        db.detail(Owner, "Window")
            .unwrap()
            .unwrap()
            .assigned_to
            .as_deref(),
        Some("Sam")
    );
    click(&mut rt, "place-project-Kitchen");
    rt.frame(0.3);
    for (action, value) in [
        ("rename-project", "New kitchen"),
        ("assign-project", "codex"),
    ] {
        click(&mut rt, "project-settings");
        click(&mut rt, action);
        save(&mut rt, value);
    }
    assert_eq!(rt.state.org.heading(), Some("New kitchen"));
    click(&mut rt, "task-Window");
    click(&mut rt, "assign-task");
    save(&mut rt, "Alex");
    assert_eq!(
        rt.state.detail().unwrap().assigned_to.as_deref(),
        Some("Alex")
    );
    click(&mut rt, "assign-task");
    click(&mut rt, "unassign");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.detail().unwrap().assigned_to, None);
    click(&mut rt, "assign-task");
    click(&mut rt, "inherit");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        rt.state.detail().unwrap().assigned_to.as_deref(),
        Some("codex")
    );
    filter(&mut rt, "filter-Assigned to-codex");
    assert_eq!(rt.state.visible().count(), 2);
    for key in ["done-Window", "done-Tiles"] {
        click(&mut rt, key);
        until(&mut rt, |s| !s.pending);
        rt.frame(0.3);
    }
    click(&mut rt, "project-settings");
    click(&mut rt, "complete-project");
    until(&mut rt, |s| !s.pending);
    open_more_list(&mut rt, "history");
    rt.frame(0.3);
    click(&mut rt, "history-project-Kitchen");
    rt.frame(0.3);
    click(&mut rt, "reopen-project");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.org.project().unwrap().count, 0);
    click(&mut rt, "project-settings");
    click(&mut rt, "assign-project");
    save(&mut rt, "Sam");
    assert_eq!(
        db.detail(Owner, "Tiles")
            .unwrap()
            .unwrap()
            .assigned_to
            .as_deref(),
        Some("codex")
    );
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn agents_are_only_offered_for_individual_tasks() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.save_participant(
        Owner,
        gtd_core::Participant {
            handle: "bot".into(),
            name: "Reviewer".into(),
            agent: true,
        },
    )
    .unwrap();
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3 && !s.people.is_empty());
    click(&mut rt, "place-project-Kitchen");
    rt.frame(0.3);
    click(&mut rt, "project-settings");
    click(&mut rt, "assign-project");
    let refuse = |rt: &mut Runtime<Home>, name: &str| {
        rt.frame(0.3);
        assert!(rt.find("recent-0").is_none());
        enter(rt, name);
        click(rt, "save-management");
        assert!(rt.state.management.as_ref().unwrap().error.is_some());
        click(rt, "cancel-management");
    };
    refuse(&mut rt, "Reviewer");
    click(&mut rt, "task-Window");
    modified_click(&mut rt, "task-Tiles", Mods::CMD);
    click(&mut rt, "panel-bulk-assign");
    refuse(&mut rt, "@bot");
    click(&mut rt, "task-Window");
    click(&mut rt, "assign-task");
    rt.frame(0.3);
    assert_eq!(rt.state.selected_tasks()[0].id, "Window");
    click(&mut rt, "recent-0");
    assert!(rt.state.management.is_none(), "picker did not submit");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.detail(Owner, "Window")
            .unwrap()
            .unwrap()
            .assignee_id
            .as_deref(),
        Some("bot")
    );
    assert_eq!(
        db.detail(Owner, "Tiles").unwrap().unwrap().assignee_id,
        None
    );
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn bulk_assign_move_and_shelve_affect_only_selected_rows() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    for key in ["panel-bulk-assign", "panel-bulk-move", "panel-bulk-later"] {
        rt.frame(0.3);
        click(&mut rt, "task-Window");
        modified_click(&mut rt, "task-Tiles", Mods::CMD);
        click(&mut rt, key);
        rt.frame(0.3);
        match key {
            "panel-bulk-assign" => {
                enter(&mut rt, "Sam");
                click(&mut rt, "save-management");
            }
            "panel-bulk-move" => click(&mut rt, "destination-0"),
            _ => {}
        }
        until(&mut rt, |s| !s.pending);
    }
    let later = db.rows(Owner, List::MaybeLater).unwrap();
    assert_eq!(later.len(), 2);
    assert!(
        later
            .iter()
            .all(|t| t.assigned_to.as_deref() == Some("Sam") && t.location() == Location::Unfiled)
    );
    assert_eq!(db.rows(Owner, List::All).unwrap()[0].id, "Tea");
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn completed_cleanup_is_optional_reviewable_and_independent_of_dropped_tasks() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (_home, _capture, settings) = fixture_apps(path.clone());
    let mut rt = settings.headless_runtime(SETTINGS, Env::default());
    rt.frame(0.);
    click(&mut rt, "settings-library");
    until(&mut rt, |s| s.saved.is_some());
    assert_eq!(rt.state.retention_draft.completed, None);
    click(&mut rt, "completed-retention-toggle");
    rt.frame(0.2);
    assert_eq!(rt.state.retention_draft.completed, Some(365));
    click(&mut rt, "completed-retention-value");
    rt.frame(0.1);
    rt.key(Key::Text("180".into()).into());
    rt.frame(0.1);
    click(&mut rt, "inactivity-save");
    until(&mut rt, |s| s.preview().is_some());
    let preview = rt.state.preview().unwrap();
    assert_eq!(preview.completed_count(), 1);
    assert_eq!(preview.completed_note_count(), 1);
    assert_eq!(preview.due(), 1);
    // A late response for the previous draft cannot authorize different days.
    let prior = rt.state.retention_draft;
    let late = db.preview_cleanup(Owner, prior, now_ms()).unwrap();
    rt.state.retention_draft.completed = Some(90);
    rt.state.preview_ready(prior, late);
    assert!(rt.state.preview().is_none());
    rt.state.retention_draft = prior;
    click(&mut rt, "retention-cancel");
    assert_eq!(db.retention_policy(Owner).unwrap().completed, None);
    click(&mut rt, "inactivity-save");
    until(&mut rt, |s| s.preview().is_some());
    click(&mut rt, "retention-confirm");
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.retention_policy(Owner).unwrap().completed, Some(180));
    assert_eq!(db.retention_days(Owner).unwrap(), None);
    click(&mut rt, "completed-retention-toggle");
    click(&mut rt, "inactivity-save");
    until(&mut rt, |s| s.preview().is_some());
    click(&mut rt, "retention-confirm");
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.retention_policy(Owner).unwrap().completed, None);
    db.run_maintenance(Owner, now_ms(), 64).unwrap();
    assert!(db.detail(Owner, "Brief").unwrap().is_some());
}

#[test]
fn retention_preview_is_cancelable_and_stale_scope_requires_another_confirmation() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (_home, _capture, settings) = fixture_apps(path.clone());
    let mut rt = settings.headless_runtime(SETTINGS, Env::default());
    rt.frame(0.);
    click(&mut rt, "settings-library");
    until(&mut rt, |s| s.saved.is_some());
    for action in ["cancel", "race", "confirm", "off"] {
        rt.frame(0.3);
        if action == "race" || action == "confirm" {
            click(&mut rt, "inactivity-next-plus");
        }
        click(&mut rt, "retention-toggle");
        rt.frame(0.2);
        if action != "off" {
            assert_eq!(rt.state.retention_draft.dropped, Some(90));
            click(&mut rt, "retention-plus");
            assert_eq!(rt.state.retention_draft.dropped, Some(91));
        } else {
            assert!(rt.find("retention-plus").is_none());
        }
        click(&mut rt, "inactivity-save");
        until(&mut rt, |s| s.preview().is_some());
        rt.frame(0.3);
        if action == "cancel" {
            click(&mut rt, "retention-cancel");
            rt.frame(0.2);
            click(&mut rt, "inactivity-reset");
            assert_eq!(db.retention_days(Owner).unwrap(), None);
            continue;
        }
        if action == "race" {
            db.update(
                Owner,
                Update {
                    operation_id: id(),
                    task_id: "Tea".into(),
                    edit: gtd_core::Edit::DropTask { revision: 1 },
                },
                now_ms(),
            )
            .unwrap();
        }
        click(&mut rt, "retention-confirm");
        until(&mut rt, |s| !s.pending);
        let enabled = action == "confirm";
        assert_eq!(
            db.inactivity_policy(Owner).unwrap().next_days,
            Some(if action == "race" { 3 } else { 4 })
        );
        assert_eq!(db.retention_days(Owner).unwrap(), enabled.then_some(91));
        assert_eq!(
            db.rows(Owner, List::Dropped).unwrap()[0]
                .dropped
                .as_ref()
                .unwrap()
                .expires_ms
                .is_some(),
            enabled
        );
    }
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn capture_assignment_resets_and_expiry_runs_on_restart() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    let (home, capture) = apps(path.clone());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    panel.frame(0.3);
    click(&mut panel, "title");
    panel.key(Key::Text("Teapot".into()).into());
    panel.frame(0.1);
    click(&mut panel, "capture-assignment");
    panel.key(Key::Text("Sam".into()).into());
    panel.frame(0.1);
    click(&mut panel, "save");
    until(&mut panel, |s| !s.busy);
    assert!(panel.state.assignee.text.is_empty());
    let task = db.rows(Owner, List::All).unwrap().pop().unwrap();
    assert_eq!(task.assigned_to.as_deref(), Some("Sam"));
    drop((home, panel));
    let now = now_ms();
    let plan = db.preview_retention(Owner, Some(30), now).unwrap();
    db.set_retention(Owner, "enable", &plan, now).unwrap();
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: task.id.clone(),
            edit: gtd_core::Edit::DropTask { revision: 1 },
        },
        now,
    )
    .unwrap();
    let due = now + 30 * 86_400_000i64;
    let (home, _, _) = apps_with_sweeps(path.clone(), Some(inactivity::Sweeps::new(move || due)));
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    assert!(db.detail(Owner, &task.id).unwrap().is_none());
    click(&mut rt, "activity");
    click(&mut rt, "feed-all");
    search_ready(&mut rt);
    assert!(rt.find("last-cleanup").is_some());
    drop((rt, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn outside_click_discards_only_the_task_title_draft() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "task-Window");
    rt.frame(0.3);
    let (x, y) = rt.find("done-Tea").unwrap();
    click(&mut rt, "rename");
    enter(&mut rt, "Discard this title");
    click(&mut rt, "edit");
    assert!(rt.state.draft.is_some());
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.3);
    assert!(rt.state.draft.is_none());
    assert_eq!(rt.state.detail().unwrap().title, "Window");
    assert!(!rt.state.pending);
    assert!(
        db.detail(Owner, "Tea")
            .unwrap()
            .unwrap()
            .completed_ms
            .is_none()
    );
    assert_eq!(db.detail(Owner, "Window").unwrap().unwrap().revision, 1);
    click(&mut rt, "rename");
    enter(&mut rt, "Saved title");
    click(&mut rt, "confirm");
    until(&mut rt, |s| s.draft.is_none());
    assert_eq!(
        db.detail(Owner, "Window").unwrap().unwrap().title,
        "Saved title"
    );
}

#[test]
fn retained_maybe_later_reopens_in_its_previous_list() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let task = db.detail(Owner, "Tiles").unwrap().unwrap();
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: task.id,
            edit: gtd_core::Edit::SetMaybeLater {
                revision: task.revision,
                later: true,
            },
        },
        10,
    )
    .unwrap();
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.later_tasks.len() == 1);
    open_more_list(&mut rt, "later");
    click(&mut rt, "done-Tiles");
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "task-Tiles");
    assert!(rt.find("task-note").is_some());
    click(&mut rt, "checked-Tiles");
    until(&mut rt, |s| !s.pending);
    assert!(db.detail(Owner, "Tiles").unwrap().unwrap().maybe_later);
    assert!(rt.find("done-Tiles").is_some());
}

#[test]
fn retained_task_accepts_notes_reopens_and_completes_again() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "next");
    click(&mut rt, "done-Window");
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "task-Window");
    let count = rt.state.detail().unwrap().note_count;
    click(&mut rt, "task-note");
    rt.key(Key::Text("After completion".into()).into());
    rt.frame(0.016);
    click(&mut rt, "send-note");
    until(&mut rt, |s| {
        !s.pending && s.detail().is_some_and(|t| t.note_count == count + 1)
    });
    click(&mut rt, "checked-Window");
    until(&mut rt, |s| !s.pending);
    let reopened = db.detail(Owner, "Window").unwrap().unwrap();
    assert!(reopened.next && reopened.completed_ms.is_none());
    assert_eq!(reopened.note_count, count + 1);
    click(&mut rt, "done-Window");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.rows(Owner, List::History)
            .unwrap()
            .iter()
            .filter(|t| t.id == "Window")
            .count(),
        1
    );
}

#[test]
fn reminders_reveal_the_task_and_complete_from_the_list_or_inspector() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for (name, at) in [("Window", 1), ("Tea", 2_100_000_000_000)] {
        db.update(
            Owner,
            Update {
                task_id: name.into(),
                operation_id: id(),
                edit: gtd_core::Edit::SetReminder {
                    expected_version: 0,
                    at_ms: Some(at),
                },
            },
            1,
        )
        .unwrap();
    }
    let (home, _) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "next");
    rt.frame(0.3);
    click(&mut rt, "reminder-Window");
    rt.frame(0.3);
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    click(&mut rt, "show-reminder-task");
    assert_eq!(rt.state.list, List::All);
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    assert!(rt.find("task-Window").is_some());
    click(&mut rt, "reminders");
    rt.frame(0.3);
    click(&mut rt, "complete-reminder-Tea");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("checked-reminder-Tea").is_some());
    click(&mut rt, "reminder-Tea");
    assert!(rt.find("task-note").is_some());
    click(&mut rt, "checked-reminder-Tea");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.detail(Owner, "Tea").unwrap().unwrap().reminder_ms,
        Some(2_100_000_000_000)
    );
    click(&mut rt, "complete-reminder-Tea");
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "next");
    rt.frame(0.3);
    click(&mut rt, "reminder-Window");
    rt.frame(0.3);
    click(&mut rt, "complete-reminder-task");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("checked-reminder-Window").is_some());
    for name in ["Tea", "Window"] {
        let task = db.detail(Owner, name).unwrap().unwrap();
        assert!(task.completed_ms.is_some());
        assert!(task.reminder_ms.is_none());
    }
}

#[test]
fn feed_marks_only_scoped_updates_through_the_displayed_sequence() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Tea", "First");
    agent_update(&mut db, "Window", "Second");
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 2);
    click(&mut rt, "activity");
    assert!(rt.state.find.unseen_only());
    rt.frame(0.2);
    click(&mut rt, "find-scope");
    rt.frame(0.2);
    click(&mut rt, "find-area-Home");
    rt.frame(0.2);
    let task = rt
        .state
        .find
        .current()
        .unwrap()
        .event
        .as_ref()
        .unwrap()
        .task_id
        .clone();
    agent_update(&mut db, &task, "Late");
    click(&mut rt, "feed-mark-seen");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.data.unseen[&task].len(), 1);
    assert_eq!(db.unseen(Owner).unwrap().len(), 2);
    click(&mut rt, "close-feed");
    click(&mut rt, "activity");
    assert!(rt.state.find.unseen_only());
    rt.frame(0.2);
    click(&mut rt, "feed-mark-seen");
    until(&mut rt, |s| !s.pending);
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert!(rt.state.find.page.hits.is_empty());
    assert!(rt.find("feed-mark-seen").is_none());
}

#[test]
fn notes_mixed_types_and_inclusive_date_range() {
    use crate::controls::Filter;
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "Today");
    let day = db.local_date(now_ms()).unwrap();
    let note = gtd_core::AppendNote {
        operation_id: id(),
        note_id: id(),
        task_id: None,
        body: "Also today".into(),
        sources: vec![],
    };
    db.execute(
        Owner,
        TaskWrite::FileNote(note, gtd_core::NoteTarget::Project("Kitchen".into())).into(),
        now_ms(),
    )
    .unwrap();
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 1);
    click(&mut rt, "notes");
    filter(&mut rt, "filter-Type-Project notes");
    assert_eq!(rt.state.note_groups().len(), 1);
    filter(&mut rt, "filter-Type-Linked to tasks");
    rt.state.settings_mut().filters.push(Filter::NoteRange {
        start: day.clone(),
        end: day,
        label: "Today only".into(),
    });
    assert_eq!(rt.state.note_groups().iter().flatten().count(), 2);
    rt.state
        .settings_mut()
        .filters
        .push(Filter::Author("local-agent".into()));
    assert_eq!(rt.state.note_groups().len(), 1);
    assert_eq!(rt.state.note_groups()[0][0].body, "Today");
}

#[test]
fn title_only_conversion_is_not_a_message() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.capture(
        Owner,
        gtd_core::CaptureTask {
            operation_id: id(),
            task_id: "empty".into(),
            title: "New reference".into(),
            next: false,
        },
        9,
    )
    .unwrap();
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 4);
    for key in ["task-empty", "task-actions", "convert-note"] {
        click(&mut rt, key);
    }
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "open-converted");
    let first = rt.state.note_groups()[0][0];
    assert!(first.title_only);
    assert!(rt.find(&format!("preview-{}", first.id)).is_none());
    assert!(
        rt.state
            .entry_groups()
            .iter()
            .flatten()
            .all(|n| !n.title_only)
    );
    assert!(rt.find("task-note").is_some());
    click(&mut rt, "task-note");
    enter(&mut rt, "First real entry");
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.entry_groups()[0].len(), 1);
}

#[test]
fn notes_conversion_keeps_unseen_and_supports_explicit_review() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "Review this");
    let seq = db.unseen(Owner).unwrap()[0].sequence;
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    until(&mut rt, |s| s.data.unseen.len() == 1);
    for key in ["task-Window", "task-actions", "convert-note"] {
        click(&mut rt, key);
    }
    until(&mut rt, |s| !s.pending);
    for key in [
        "open-converted",
        "notes-unseen",
        "copy-conversation",
        "copy",
    ] {
        click(&mut rt, key);
    }
    assert!(clipboard.text().unwrap().contains("Review this"));
    assert_eq!(rt.state.conversations().1, 1);
    assert_eq!(
        db.unseen(Owner).unwrap()[0].area_id.as_deref(),
        Some("Home")
    );
    click(&mut rt, &format!("seen-{seq}"));
    until(&mut rt, |s| !s.pending);
    assert!(db.unseen(Owner).unwrap().is_empty());
    assert!(db.detail(Owner, "Window").unwrap().is_none());
}

#[test]
fn notes_inline_replies_keep_drafts_separate_across_switches_and_restart() {
    use gtd_core::{AppendNote, NoteSubject, NoteTarget};
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for (key, target) in [
        ("direct", NoteTarget::Project("Kitchen".into())),
        (
            "Kitchen",
            NoteTarget::Independent {
                location: Location::Unfiled,
                title: Some("Dimensions".into()),
            },
        ),
    ] {
        db.execute(
            Owner,
            TaskWrite::FileNote(
                AppendNote {
                    operation_id: id(),
                    note_id: key.into(),
                    body: "Original".into(),
                    task_id: None,
                    sources: vec![],
                },
                target,
            )
            .into(),
            now_ms(),
        )
        .unwrap();
    }
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "notes");
    for (key, text) in [("Kitchen", "Width"), ("direct", "Project draft")] {
        click(&mut rt, &format!("card-{key}"));
        click(&mut rt, "task-note");
        enter(&mut rt, text);
    }
    click(&mut rt, "card-Kitchen");
    assert_eq!(rt.state.task_note_input().text, "Width");
    click(&mut rt, "task-note");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::SHIFT,
    });
    rt.frame(0.016);
    enter(&mut rt, "Depth");
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    enter(&mut rt, "Height");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    let entries = db.search_notes(Owner, "Dimensions").unwrap();
    assert_eq!(entries[0].body, "Height");
    assert_eq!(entries[1].body, "Width\nDepth");
    assert_eq!(entries.len(), 3);
    drop((rt, panel));
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| {
        s.journal
            .thread_draft(&NoteSubject::Project("Kitchen".into()))
            .is_some()
    });
    click(&mut rt, "notes");
    click(&mut rt, "card-direct");
    assert_eq!(rt.state.task_note_input().text, "Project draft");
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.search_notes(Owner, "Project draft").unwrap()[0].subject,
        NoteSubject::Project("Kitchen".into())
    );
}

#[test]
fn project_inspector_restores_drafts_and_disclosure_after_task_selection() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "place-project-Kitchen");
    click(&mut rt, "task-Window");
    click(&mut rt, "task-Window");
    assert!(rt.find("project-details").is_none());
    click(&mut rt, "project-heading");
    assert!(rt.find("assign-project").is_none());
    click(&mut rt, "task-note");
    enter(&mut rt, "Project draft");
    click(&mut rt, "task-Window");
    click(&mut rt, "task-note");
    enter(&mut rt, "Window draft");
    click(&mut rt, "task-Window");
    assert!(rt.find("project-details").is_some());
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    let notes = db.search_notes(Owner, "Project draft").unwrap();
    assert_eq!(
        notes[0].subject,
        gtd_core::NoteSubject::Project("Kitchen".into())
    );
    click(&mut rt, &format!("note-{}", notes[0].id));
    assert!(rt.find("note-inspector").is_some());
    rt.key(Key::Escape.into());
    rt.frame(0.3);
    click(&mut rt, "project-fields");
    click(&mut rt, "task-Window");
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.search_notes(Owner, "Window draft").unwrap()[0]
            .task_id
            .as_deref(),
        Some("Window")
    );
    click(&mut rt, "close");
    assert!(rt.find("assign-project").is_some());
    click(&mut rt, "project-area");
    click(&mut rt, "project-area-Work");
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.projects(Owner)
            .unwrap()
            .iter()
            .find(|p| p.id == "Kitchen")
            .unwrap()
            .area_id
            .as_deref(),
        Some("Work")
    );
    click(&mut rt, "project-inspector");
    click(&mut rt, "project-inspector");
    assert!(rt.find("assign-project").is_none());
}

#[test]
fn notes_project_updates_topics_copy_and_convert() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "place-project-Kitchen");
    click(&mut rt, "project-heading");
    click(&mut rt, "project-actions");
    click(&mut rt, "project-notes");
    assert!(rt.find("task-composer").is_some());
    enter(&mut rt, "Ready for review");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.search_notes(Owner, "Ready for review").unwrap()[0].subject,
        gtd_core::NoteSubject::Project("Kitchen".into())
    );
    for (button, body) in [("new-note", "Width 120"), ("task-note", "Depth 60")] {
        click(&mut rt, button);
        if button == "new-note" {
            click(&mut rt, "note-title");
            enter(&mut rt, "Cabinet");
            click(&mut rt, "note-body");
            enter(&mut rt, body);
            click(&mut rt, "save-note");
        } else {
            assert!(rt.find("task-composer").is_some());
            enter(&mut rt, body);
            rt.key(Key::Enter.into());
            rt.frame(0.016);
        }
        until(&mut rt, |s| !s.pending);
        assert!(rt.state.journal.composer.is_none());
    }
    assert_eq!(db.search_notes(Owner, "Cabinet").unwrap().len(), 2);
    assert!(matches!(
        rt.state.note_groups()[0][0].subject,
        gtd_core::NoteSubject::Project(_)
    ));
    click(&mut rt, "pick-conversations");
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::CMD,
    });
    rt.frame(0.);
    click(&mut rt, "copy-picked");
    let output = clipboard.text().unwrap();
    assert!(
        output.contains("Ready for review") && output.contains("Cabinet\n\nWidth 120\n\nDepth 60"),
        "{output:?}"
    );
    click(&mut rt, "end-picking");
    click(&mut rt, "task-note");
    enter(&mut rt, "Still typing");
    click(&mut rt, "convert-task");
    assert!(rt.find("conversion-preview").is_some());
    click(&mut rt, "cancel-convert-task");
    assert_eq!(rt.state.task_note_input().text, "Still typing");
    click(&mut rt, "convert-task");
    click(&mut rt, "confirm-convert-task");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.task_note_input().text, "Still typing");
    let task = rt.state.detail().unwrap();
    assert_eq!(task.title, "Cabinet");
    assert_eq!(task.project_id.as_deref(), Some("Kitchen"));
    assert_eq!(task.note_count, 2);
    click(&mut rt, "task-actions");
    click(&mut rt, "convert-note");
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "open-converted");
    assert_eq!(rt.state.task_note_input().text, "Still typing");
    click(&mut rt, "undo-conversion");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.detail().unwrap().title, "Cabinet");
    click(&mut rt, "place-project-Kitchen");
    click(&mut rt, "project-settings");
    click(&mut rt, "project-actions");
    click(&mut rt, "markdown-project");
    let output = clipboard.text().unwrap();
    assert!(
        output.contains("- [ ] Cabinet")
            && output.contains("Ready for review")
            && !output.contains("Depth 60"),
        "{output:?}"
    );
}

#[test]
fn notes_quick_capture_switches_without_losing_text() {
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut panel = panel.headless_runtime(PANEL, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    panel.state.quick_entry();
    panel.frame(0.);
    panel.key(Key::Text("First".into()).into());
    panel.frame(0.);
    click(&mut panel, "capture-kind");
    assert!(panel.find("save-next").is_none());
    click(&mut panel, "quick-note-title");
    panel.key(Key::Text("Reference".into()).into());
    panel.frame(0.);
    click(&mut panel, "title");
    panel.key(Key::Enter.into());
    panel.key(Key::Text("Second".into()).into());
    panel.frame(0.);
    click(&mut panel, "save");
    until(&mut panel, |s| !s.busy);
    let notes = db.search_notes(Owner, "Reference").unwrap();
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].body.contains("First")
            && notes[0].body.contains("Second")
            && notes[0].body.contains('\n')
    );
    assert!(notes[0].task_id.is_none());
    assert!(!panel.state.draft.is_note());
}

#[test]
fn notes_project_update_preserves_search_and_opens_project() {
    let path = std::env::temp_dir().join(id());
    let _db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    for key in [
        "place-project-Kitchen",
        "project-heading",
        "project-actions",
        "project-notes",
        "view-search",
    ] {
        click(&mut rt, key);
    }
    enter(&mut rt, "Window");
    click(&mut rt, "add-project-note");
    enter(&mut rt, "Direct update");
    click(&mut rt, "send-note");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.settings().needle(), "window");
    assert!(rt.find("open-conversation-project").is_some());
    click(&mut rt, "notes");
    let key = rt
        .state
        .note_groups()
        .into_iter()
        .find(|g| matches!(g[0].subject, gtd_core::NoteSubject::Project(_)))
        .unwrap()[0]
        .id
        .clone();
    click(&mut rt, &format!("card-{key}"));
    click(&mut rt, "open-conversation-project");
    assert_eq!(rt.state.org.project().unwrap().id, "Kitchen");
    click(&mut rt, "project-heading");
    click(&mut rt, "project-actions");
    click(&mut rt, "project-notes");
    assert_eq!(rt.state.settings().needle(), "window");
}

#[test]
fn notes_correction_moves_subject_but_keeps_entry_order() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "Original");
    agent_update(&mut db, "Window", "Second");
    agent_update(&mut db, "Tiles", "Third");
    let note = db.search_notes(Owner, "Original").unwrap().remove(0);
    db.correct(
        Owner,
        gtd_core::CorrectNote {
            operation_id: id(),
            note_id: note.id,
            revision: note.revision,
            body: "Edited".into(),
        },
        99,
    )
    .unwrap();
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "notes");
    let groups = rt.state.note_groups();
    assert_eq!(groups[0][0].body, "Second");
    assert_eq!(groups[0][1].body, "Edited");
    assert_eq!(groups[1][0].body, "Third");
    let first = format!("card-{}", groups[0][0].id);
    let second = format!("pick-{}", groups[1][0].id);
    modified_click(&mut rt, &first, Mods::CMD);
    modified_click(&mut rt, &second, Mods::SHIFT);
    assert_eq!(rt.state.journal.picked.as_ref().unwrap().len(), 2);
    assert!(rt.state.selection.ids.is_empty());
    let entry = rt.state.note_groups()[0][0].id.clone();
    click(&mut rt, &format!("note-{entry}"));
    assert!(rt.state.journal.picked.is_none());
    assert_eq!(rt.state.note_detail().unwrap().body, "Second");
}

#[test]
fn notes_title_hit_selects_only_the_subject() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Window".into(),
            edit: gtd_core::Edit::RenameTask {
                expected: "Window".into(),
                title: "Measure frame".into(),
            },
        },
        5,
    )
    .unwrap();
    agent_update(&mut db, "Window", "Private estimate");
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "notes");
    click(&mut rt, "view-search");
    enter(&mut rt, "Measure");
    let key = format!("card-{}", rt.state.note_groups()[0][0].id);
    click(&mut rt, &key);
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert!(rt.state.selection.ids.is_empty());
    assert!(rt.find("panel-bulk-delete").is_none());
    click(&mut rt, "copy-picked");
    assert_eq!(clipboard.text().unwrap().as_str(), "Measure frame");
    click(&mut rt, "markdown-picked");
    let selected = clipboard.text().unwrap();
    click(&mut rt, "end-picking");
    click(&mut rt, "copy-conversation");
    click(&mut rt, "copy-markdown");
    assert_eq!(clipboard.text().unwrap(), selected);
    assert!(selected.contains("Task · ") && !selected.contains("Private"));
}

#[test]
fn notes_sort_filter_and_copy_only_matching_entries() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Tiles", "Measure tile");
    agent_update(&mut db, "Window", "Measure frame");
    agent_update(&mut db, "Tiles", "Private estimate");
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    until(&mut rt, |s| s.data.unseen.len() == 2);
    click(&mut rt, "notes");
    filter(&mut rt, "filter-project-id-Kitchen");
    click(&mut rt, "view-search");
    enter(&mut rt, "Measure");
    let titles = |s: &Home| {
        s.note_groups()
            .iter()
            .map(|g| g[0].task_title.clone().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&rt.state), ["Tiles", "Window"]);
    click(&mut rt, "pick-conversations");
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::CMD,
    });
    rt.frame(0.);
    click(&mut rt, "copy-picked");
    assert_eq!(rt.state.journal.picked.as_ref().unwrap().len(), 2);
    assert!(clipboard.text().unwrap().contains("Measure frame"));
    assert!(!clipboard.text().unwrap().contains("Private estimate"));
    click(&mut rt, "copy-picked-all");
    assert!(clipboard.text().unwrap().contains("Private estimate"));
    click(&mut rt, "end-picking");
    sort_by(&mut rt, "sort-created");
    sort_by(&mut rt, "sort-ascending");
    assert_eq!(titles(&rt.state), ["Window", "Tiles"]);
    sort_by(&mut rt, "sort-title");
    assert_eq!(titles(&rt.state), ["Tiles", "Window"]);
    click(&mut rt, "copy-conversation");
    click(&mut rt, "copy");
    assert_eq!(clipboard.text().unwrap().as_str(), "Tiles\n\nMeasure tile");
    click(&mut rt, "copy-conversation");
    click(&mut rt, "copy-entire");
    assert!(
        clipboard
            .text()
            .unwrap()
            .ends_with("Measure tile\n\nPrivate estimate")
    );
    assert!(rt.state.controls.menu.is_none());
    rt.frame(0.3);
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(rt.state.journal.picked.as_ref().unwrap().len(), 2);
    click(&mut rt, "end-picking");
    selection_key(&mut rt, Key::Down, Mods::NONE);
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 2);
    click(&mut rt, "panel-copy");
    assert_eq!(
        clipboard.text().unwrap().as_str(),
        "Measure tile\n\nMeasure frame"
    );
    click(&mut rt, "panel-copy-markdown");
    let text = clipboard.text().unwrap();
    assert!(text.starts_with("# Tiles") && text.contains("# Window") && !text.contains("Private"));
    assert_eq!(db.unseen(Owner).unwrap().len(), 3);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn copy_tasks_keeps_visible_order_and_history_is_explicit() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "Measure frame");
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    until(&mut rt, |s| s.data.unseen.len() == 1);
    click(&mut rt, "task-Window");
    selection_key(&mut rt, Key::Command('c'), Mods::CMD);
    assert_eq!(clipboard.text().unwrap().as_str(), "Window");
    selection_key(&mut rt, Key::Command('c'), Mods::CMD | Mods::SHIFT);
    assert_eq!(clipboard.text().unwrap().as_str(), "- [ ] Window");
    click(&mut rt, "task-actions");
    click(&mut rt, "copy-with-notes");
    let text = clipboard.text().unwrap();
    assert!(text.contains("Project: Kitchen") && text.contains("Area: Home"));
    assert!(text.ends_with("Measure frame"));
    assert!(rt.state.task_action.is_none());
    rt.frame(0.3);
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    click(&mut rt, "panel-copy-markdown");
    let expected = selection_rows(&rt)
        .iter()
        .map(|key| format!("- [ ] {}", &key[5..]))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(clipboard.text().unwrap().as_str(), expected);
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn jump_to_newest_tracks_overflow_without_marking_history_seen() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Tea", "Short");
    for i in 0..16 {
        agent_update(&mut db, "Window", &format!("Long thread {i}"));
    }
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 2);
    click(&mut rt, "task-Window");
    for view in ["details", "conversation"] {
        if view == "conversation" {
            click(&mut rt, "notes");
        }
        rt.frame(0.3);
        assert!(rt.scroll_max_f64("details-scroll").unwrap().1 > 0.);
        click(&mut rt, "jump-newest");
        rt.frame(0.3);
        assert_eq!(
            rt.scroll_offset_f64("details-scroll").unwrap().1,
            rt.scroll_max_f64("details-scroll").unwrap().1
        );
        assert!(rt.find("jump-newest").is_some());
    }
    assert_eq!(db.unseen(Owner).unwrap().len(), 17);
    click(&mut rt, "mark-seen");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("jump-newest").is_some());
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
    let tea = &db.task_notes(Owner, "Tea").unwrap()[0].id;
    click(&mut rt, &format!("card-{tea}"));
    rt.frame(0.3);
    rt.frame(0.3);
    assert_eq!(rt.scroll_max_f64("details-scroll").unwrap().1, 0.);
    assert!(rt.find("jump-newest").is_none());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn notes_conversations_share_manual_review_and_keep_drafts_on_their_tasks() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Tea", "Try jasmine");
    agent_update(&mut db, "Window", "Measure twice");
    agent_update(&mut db, "Window", "Check trim");
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 2);
    click(&mut rt, "notes");
    rt.frame(0.3);
    let tea = db.task_notes(Owner, "Tea").unwrap()[0].id.clone();
    let window = db.task_notes(Owner, "Window").unwrap();
    let card = format!("card-{}", window[0].id);
    assert!(rt.find(&format!("card-{}", window[1].id)).is_none());
    assert!(rt.find("unread-Window").is_some());
    click(&mut rt, "notes-unseen");
    assert_eq!(rt.state.note_groups().len(), 2);
    click(&mut rt, "task-note");
    enter(&mut rt, "Order glass");
    click(&mut rt, &format!("card-{tea}"));
    rt.frame(0.3);
    assert_eq!(rt.state.journal.conversation.as_deref(), Some("Tea"));
    click(&mut rt, "task-note");
    enter(&mut rt, "Loose leaf");
    click(&mut rt, &card);
    rt.frame(0.3);
    assert_eq!(db.unseen(Owner).unwrap().len(), 3);
    click(&mut rt, &format!("seen-{}", window[0].sequence));
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        rt.state.data.unseen["Window"][0].sequence,
        window[1].sequence
    );
    assert_eq!(rt.state.data.unseen["Window"].len(), 1);
    click(&mut rt, "task-note");
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        db.task_notes(Owner, "Window").unwrap()[0].body,
        "Order glass"
    );
    assert_eq!(db.unseen(Owner).unwrap().len(), 2);
    click(&mut rt, "mark-seen");
    until(&mut rt, |s| !s.pending);
    assert!(rt.find("unread-Window").is_none());
    assert_eq!(rt.state.note_groups().len(), 1);
    assert_eq!(db.unseen(Owner).unwrap()[0].task_id, "Tea");
    click(&mut rt, &format!("card-{tea}"));
    click(&mut rt, "open-conversation-task");
    assert_eq!(rt.state.detail().unwrap().id, "Tea");
    assert_eq!(rt.state.task_note_input().text, "Loose leaf");
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn notes_group_by_parent_and_reader_opens_the_task() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "First");
    agent_update(&mut db, "Tea", "Other");
    agent_update(&mut db, "Window", "Last");
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 2);
    click(&mut rt, "notes");
    let groups = rt.state.note_groups();
    assert_eq!(groups[0][0].body, "Last");
    assert_eq!(groups[0][1].body, "First");
    let other = groups[0][0].id.clone();
    let id = groups[0][1].id.clone();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(rt.find(&format!("parent-{id}")).is_none());
    click(&mut rt, &format!("note-{id}"));
    rt.frame(0.2);
    assert!(rt.find("note-task-status").is_some());
    assert!(rt.find("note-project").is_some());
    click(&mut rt, "copy-note");
    assert_eq!(clipboard.text().unwrap().as_str(), "First");
    click(&mut rt, &format!("related-{other}"));
    assert_eq!(rt.state.note_detail().unwrap().body, "Last");
    assert!(rt.state.journal.browsing);
    assert_eq!(rt.state.data.unseen.len(), 2);
    click(&mut rt, "note-parent");
    assert_eq!(rt.state.detail().unwrap().id, "Window");
    assert!(!rt.state.journal.browsing);
}

#[test]
fn day_fields_replace_on_click_and_format_on_blur() {
    let path = std::env::temp_dir().join(id());
    let _db = focus_fixture(&path);
    let (_, _, settings) = fixture_apps(path);
    let mut rt = settings.headless_runtime(SETTINGS, Env::default());
    rt.frame(0.);
    click(&mut rt, "settings-library");
    until(&mut rt, |s| s.saved.is_some());
    click(&mut rt, "retention-toggle");
    for key in ["inactivity-later", "retention", "inactivity-next"] {
        click(&mut rt, &format!("{key}-value"));
        rt.frame(0.1);
        rt.key(Key::Text("60".into()).into());
        rt.frame(0.1);
        assert_eq!(rt.state.day_edit.as_ref().unwrap().input.text, "60");
        click(&mut rt, &format!("{key}-plus"));
        assert!(rt.state.day_edit.is_none());
    }
    assert_eq!(rt.state.draft.next_days, Some(61));
    assert_eq!(rt.state.draft.later_days, Some(61));
    assert_eq!(rt.state.retention_draft.dropped, Some(61));
    click(&mut rt, "retention-value");
    rt.frame(0.1);
    rt.key(Key::Text("0".into()).into());
    rt.frame(0.1);
    rt.key(Key::Enter.into());
    rt.frame(0.1);
    assert!(rt.state.day_edit.is_none());
    assert_eq!(rt.state.retention_draft.dropped, Some(61));
    click(&mut rt, "retention-value");
    rt.frame(0.1);
    rt.key(Key::Text("60".into()).into());
    rt.frame(0.1);
    click(&mut rt, "inactivity-save");
    until(&mut rt, |s| s.preview().is_some());
    assert_eq!(rt.state.preview().unwrap().days, Some(60));
}

#[test]
fn project_capture_and_note_use_the_same_worker_offline_and_on_the_authority() {
    for offline in [false, true] {
        let path = std::env::temp_dir().join(id());
        let mut a = project_stores(&path, offline);
        let (home, capture, _) = desktop_apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        let mut panel = capture.headless_runtime(PANEL, Env::default());
        panel.frame(0.);
        until(&mut rt, |s| s.status.is_none());
        click(&mut rt, "place-project-kitchen");
        click(&mut rt, "open");
        save_capture(&mut panel, "Glass");
        until(&mut rt, |s| s.data.tasks.len() == 1);
        let task = rt.state.data.tasks[0].id.clone();
        click(&mut rt, &format!("task-{task}"));
        click(&mut rt, "task-note");
        enter(&mut rt, "37 inches");
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        });
        rt.frame(0.016);
        until(&mut rt, |s| !s.pending);
        drop((rt, panel));
        let mut db = Library::open_current(&path).unwrap();
        assert_eq!(db.task_notes(Owner, &task).unwrap()[0].body, "37 inches");
        if offline {
            assert!(a.detail(Owner, &task).unwrap().is_none());
            db.restart_replication().unwrap();
            sync_pass(&mut a, &mut db, 200);
            assert_eq!(db.replication_state().unwrap().replica().cursor(), Some(2));
        }
        assert_eq!(
            a.detail(Owner, &task).unwrap().unwrap().actor,
            "local-owner"
        );
        assert_eq!(a.task_notes(Owner, &task).unwrap().len(), 1);
        assert!(a.unseen(Owner).unwrap().is_empty());
        drop((a, db));
        std::fs::remove_file(path).unwrap();
    }
}

fn project_stores(path: &std::path::Path, offline: bool) -> Library {
    use gtd_core::replication::outbox::Policy;

    let mut a = Library::open(if offline {
        std::path::Path::new(":memory:")
    } else {
        path
    })
    .unwrap();
    a.create_project(
        Owner,
        gtd_core::CreateProject {
            operation_id: id(),
            id: "kitchen".into(),
            name: "Kitchen".into(),
            area_id: None,
        },
        1,
    )
    .unwrap();
    let route = a
        .grant_replication(Owner, "kitchen", "b", &["local-owner", "local-agent"])
        .unwrap();
    if offline {
        let mut b = Library::open(path).unwrap();
        b.initialize_replica(
            Owner,
            route,
            "Kitchen",
            &[8; 32],
            Policy {
                timeout_ms: 10,
                retry_ms: 1,
                max_delay_ms: 5,
                max_attempts: 3,
            },
        )
        .unwrap();
        let d = b.poll_replication().unwrap().unwrap();
        b.receive_replication(&d, a.replication_request("b", &d, 1).unwrap())
            .unwrap();
    }

    a
}

#[test]
fn offline_drop_restore_and_pending_delete_refresh_without_delivery() {
    let path = std::env::temp_dir().join(id());
    let mut a = project_stores(&path, true);
    a.capture_in(
        Owner,
        gtd_core::CaptureTask {
            operation_id: id(),
            task_id: "Window".into(),
            title: "Window".into(),
            next: true,
        },
        gtd_core::Location::Project("kitchen".into()),
        1,
    )
    .unwrap();
    let mut b = Library::open_current(&path).unwrap();
    let d = b.poll_replication().unwrap().unwrap();
    b.receive_replication(&d, a.replication_request("b", &d, 2).unwrap())
        .unwrap();
    {
        let (home, _) = apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        until(&mut rt, |s| s.data.tasks.len() == 1);
        click(&mut rt, "task-Window");
        rt.frame(0.25);
        click(&mut rt, "task-actions");
        click(&mut rt, "drop-task");
        until(&mut rt, |s| !s.pending && s.data.dropped.len() == 1);
        assert!(rt.find("task-Window").is_none());
        open_more_list(&mut rt, "dropped");
        click(&mut rt, "restore-Window");
        until(&mut rt, |s| !s.pending && s.data.dropped.is_empty());
        click(&mut rt, "all");
        task_menu(&mut rt, "task-Window");
        click(&mut rt, "delete-task");
        click(&mut rt, "confirm-delete");
        until(&mut rt, |s| !s.pending);
        assert_eq!(rt.state.status, Some("Deletion pending confirmation."));
        assert!(rt.find("task-Window").is_some());
    }
    assert_eq!(a.detail(Owner, "Window").unwrap().unwrap().revision, 1);
    assert_eq!(b.detail(Owner, "Window").unwrap().unwrap().revision, 3);
    b.restart_replication().unwrap();
    {
        let (home, _) = apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        until(&mut rt, |s| s.data.tasks.len() == 1);
        assert_eq!(rt.state.status, Some("Deletion pending confirmation."));
    }
    for _ in 0..20 {
        let d = b.poll_replication().unwrap().unwrap();
        let response = a.replication_request("b", &d, 100).unwrap();
        b.receive_replication(&d, response).unwrap();
        if !b.deletion_pending(Owner).unwrap() {
            break;
        }
    }
    assert!(!b.deletion_pending(Owner).unwrap());
    for db in [&a, &b] {
        assert!(db.detail(Owner, "Window").unwrap().is_none());
    }
    drop(b);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn offline_move_switches_projects_before_any_delivery() {
    let path = std::env::temp_dir().join(id());
    let mut a = Library::open(":memory:").unwrap();
    for project in ["kitchen", "bedroom"] {
        a.create_project(
            Owner,
            gtd_core::CreateProject {
                operation_id: id(),
                id: project.into(),
                name: project.into(),
                area_id: None,
            },
            1,
        )
        .unwrap();
    }
    a.capture_in(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "tea".into(),
            title: "Buy tea".into(),
            next: true,
        },
        Location::Project("kitchen".into()),
        2,
    )
    .unwrap();
    let grant = a
        .grant_projects(Owner, &["kitchen", "bedroom"], "b", &["local-owner"])
        .unwrap();
    let mut b = Library::open(&path).unwrap();
    b.initialize_projects(
        Owner,
        grant,
        &[8; 32],
        gtd_core::replication::outbox::Policy {
            timeout_ms: 10,
            retry_ms: 1,
            max_delay_ms: 5,
            max_attempts: 3,
        },
    )
    .unwrap();
    let d = b.poll_replication().unwrap().unwrap();
    b.receive_replication(&d, a.replication_request("b", &d, 3).unwrap())
        .unwrap();
    {
        let (home, _) = apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        until(&mut rt, |s| s.data.tasks.len() == 1);
        click(&mut rt, "place-project-kitchen");
        click(&mut rt, "task-tea");
        click(&mut rt, "move-task");
        click(&mut rt, "move-project-bedroom");
        if rt.find("confirm-move").is_some() {
            click(&mut rt, "confirm-move");
        }
        until(&mut rt, |s| !s.pending);
        assert_eq!(rt.state.visible().count(), 0);
        click(&mut rt, "place-project-bedroom");
        assert!(rt.find("task-tea").is_some());
    }
    assert_eq!(
        a.detail(Owner, "tea")
            .unwrap()
            .unwrap()
            .project_id
            .as_deref(),
        Some("kitchen")
    );
    drop(b);
    let mut b = Library::open_current(&path).unwrap();
    b.restart_replication().unwrap();
    assert_eq!(
        b.detail(Owner, "tea")
            .unwrap()
            .unwrap()
            .project_id
            .as_deref(),
        Some("bedroom")
    );
    for _ in 0..8 {
        let d = b.poll_replication().unwrap().unwrap();
        b.receive_replication(&d, a.replication_request("b", &d, 4).unwrap())
            .unwrap();
        if b.replication_state().unwrap().replica().cursor() == Some(1) {
            break;
        }
    }
    assert_eq!(b.replication_state().unwrap().replica().cursor(), Some(1));
    assert_eq!(
        a.detail(Owner, "tea").unwrap(),
        b.detail(Owner, "tea").unwrap()
    );
    drop(b);
    std::fs::remove_file(path).unwrap();
}

fn initialize_owner_copy(a: &mut Library, path: &std::path::Path) {
    let route = a.grant_owner_replica(Owner, "b").unwrap();
    let mut b = Library::open(path).unwrap();
    b.initialize_owner_replica(
        Owner,
        route,
        &[8; 32],
        gtd_core::replication::outbox::Policy {
            timeout_ms: 10,
            retry_ms: 1,
            max_delay_ms: 5,
            max_attempts: 3,
        },
    )
    .unwrap();
    let d = b.poll_replication().unwrap().unwrap();
    b.receive_replication(&d, a.replication_request("b", &d, 1).unwrap())
        .unwrap();
}

#[test]
fn owner_replica_creates_areas_and_standalone_notes_without_delivery() {
    let path = std::env::temp_dir().join(id());
    let mut a = Library::open(":memory:").unwrap();
    initialize_owner_copy(&mut a, &path);
    {
        let (home, _panel) = apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        until(&mut rt, |s| s.status.is_none());
        click(&mut rt, "new-area");
        enter(&mut rt, "Home");
        click(&mut rt, "save-place");
        until(&mut rt, |s| !s.pending);
        assert!(rt.state.org.focus.is_some());
        click(&mut rt, "area-selector");
        click(&mut rt, "everything");
        click(&mut rt, "notes");
        click(&mut rt, "new-note");
        enter(&mut rt, "Support email");
        click(&mut rt, "save-note");
        until(&mut rt, |s| !s.pending);
        assert_eq!(rt.state.journal.records.len(), 1);
    }
    assert!(a.areas(Owner).unwrap().is_empty());
    assert!(a.search_notes(Owner, "Support").unwrap().is_empty());
    let mut b = Library::open_current(&path).unwrap();
    b.restart_replication().unwrap();
    assert_eq!(b.areas(Owner).unwrap()[0].name, "Home");
    assert_eq!(b.search_notes(Owner, "Support").unwrap().len(), 1);
    for _ in 0..6 {
        let d = b.poll_replication().unwrap().unwrap();
        b.receive_replication(&d, a.replication_request("b", &d, 20).unwrap())
            .unwrap();
    }
    assert_eq!(a.areas(Owner).unwrap(), b.areas(Owner).unwrap());
    assert_eq!(a.search_notes(Owner, "Support").unwrap().len(), 1);
    drop(b);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn all_activity_includes_owner_completions_and_drops_even_with_unseen_notes() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    agent_update(&mut db, "Window", "New measurement");
    for (task, edit) in [
        ("Tiles", gtd_core::Edit::CompleteTask { result: None }),
        ("Tea", gtd_core::Edit::DropTask { revision: 1 }),
    ] {
        db.update(
            Owner,
            Update {
                operation_id: id(),
                task_id: task.into(),
                edit,
            },
            now_ms(),
        )
        .unwrap();
    }
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.unseen.len() == 1);
    click(&mut rt, "activity");
    click(&mut rt, "feed-all");
    search_ready(&mut rt);
    let hits = &rt.state.find.page.hits;
    assert_eq!(hits[0].event.as_ref().unwrap().action, "dropped the task");
    assert_eq!(hits[1].event.as_ref().unwrap().action, "completed the task");
    click(&mut rt, "hit-0");
    assert_eq!(rt.state.list, List::Dropped);
    assert_eq!(rt.state.selection.single().unwrap(), "Tea");
    assert_eq!(db.unseen(Owner).unwrap().len(), 1);
}

fn sort_by(rt: &mut Runtime<Home>, key: &str) {
    click(rt, "sort");
    rt.frame(0.25);
    click(rt, key);
    until(rt, |s| !s.pending);
    assert!(rt.state.controls.menu.is_none());
    rt.frame(0.25);
}

#[test]
fn drag_survives_unrelated_refresh_but_never_moves_a_replacement_row() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, _panel) = apps(path);
    let handle = home.handle();
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "place-project-Kitchen");
    rt.frame(0.3);
    let (x, y) = rt.find("task-Tiles").unwrap();
    let (_, bottom) = rt.find("task-Window").unwrap();
    rt.pointer_down(x, y);
    let halfway = (y + bottom) / 2.;
    for dy in [6., -1., 1., -2.] {
        rt.pointer_move(x, halfway + dy);
        rt.frame(0.016);
        assert!(rt.find("area-choices").is_none());
        assert!((rt.find("task-Window").unwrap().1 - y).abs() < 1.);
    }
    rt.pointer_move(x, bottom);
    rt.frame(0.016);
    assert!(rt.state.lift.is_some());
    agent_update(&mut db, "Tea", "Unrelated");
    reload(&handle, &db, Refresh::Background);
    until(&mut rt, |s| s.data.unseen.contains_key("Tea"));
    assert!(
        rt.state.lift.is_some(),
        "unrelated refresh cancelled the drag"
    );
    rt.pointer_up(x, bottom);
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(ordered_ids(&rt.state), ["Window", "Tiles"]);
    rt.frame(0.3);
    rt.pointer_down(x, y);
    rt.pointer_move(x, bottom);
    rt.frame(0.016);
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Window".into(),
            edit: gtd_core::Edit::CompleteTask { result: None },
        },
        now_ms(),
    )
    .unwrap();
    reload(&handle, &db, Refresh::Background);
    until(&mut rt, |s| s.data.tasks.len() == 2);
    assert!(rt.state.lift.is_none());
    rt.pointer_up(x, bottom);
    rt.frame(0.016);
    assert!(!rt.state.pending);
    assert_eq!(ordered_ids(&rt.state), ["Tiles"]);
}

#[test]
fn drag_project_keeps_the_insertion_point_in_a_sidebar_gap() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    for name in ["Garden", "Office"] {
        db.create_project(
            Owner,
            gtd_core::CreateProject {
                operation_id: id(),
                id: name.into(),
                name: name.into(),
                area_id: None,
            },
            5,
        )
        .unwrap();
    }
    let (home, _panel) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.org.projects.len() == 3);
    rt.frame(0.3);
    let (x, y) = rt.find("place-project-Garden").unwrap();
    let (_, kitchen) = rt.find("place-project-Kitchen").unwrap();
    let gap = rt.presented("place-project-Office").unwrap().0[1] - 1.;
    rt.pointer_down(x, y);
    rt.pointer_move(x, kitchen);
    rt.frame(0.016);
    assert!(rt.find("area-choices").is_none());
    assert!((rt.find("place-project-Garden").unwrap().1 - kitchen).abs() < 1.);
    rt.pointer_move(x, gap);
    rt.frame(0.016);
    assert!(matches!(
        rt.state.lift.as_ref().unwrap().target,
        Some(reorder::Zone::Projects)
    ));
    rt.pointer_up(x, gap);
    rt.frame(0.016);
    until(&mut rt, |s| !s.pending);
    assert_eq!(
        rt.state
            .org
            .projects
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["Kitchen", "Garden", "Office"]
    );
    let mut saved = db.projects(Owner).unwrap();
    db.ordering(Owner).unwrap().sort_projects(&mut saved);
    assert_eq!(saved[1].id, "Garden");
}

fn drag_order(rt: &mut Runtime<Home>, source: &str, target: &str) {
    rt.frame(0.25);
    let (x, y) = rt.find(source).unwrap();
    let (a, b) = rt.find(target).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(a, b);
    rt.frame(0.016);
    assert!(rt.state.lift.is_some(), "{source}");
    rt.pointer_up(a, b);
    rt.frame(0.016);
    until(rt, |s| !s.pending);
    assert_eq!(rt.state.status, None);
    rt.frame(0.25);
}

fn ordered_ids(s: &Home) -> Vec<String> {
    s.visible().map(|t| t.id.clone()).collect()
}

#[test]
fn sorting_adopts_updated_then_restores_custom_after_sync_and_restart() {
    use gtd_core::{SortMode, SortView};
    let path = std::env::temp_dir().join(id());
    let mut a = Library::open(":memory:").unwrap();
    for (i, key) in ["one", "two", "three", "four"].into_iter().enumerate() {
        a.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: key.into(),
                title: key.into(),
                next: true,
            },
            i as i64 + 1,
        )
        .unwrap();
    }
    a.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "two".into(),
            edit: gtd_core::Edit::RenameTask {
                expected: "two".into(),
                title: "Updated two".into(),
            },
        },
        10,
    )
    .unwrap();
    let route = a.grant_owner_replica(Owner, "b").unwrap();
    {
        let mut b = Library::open(&path).unwrap();
        b.initialize_owner_replica(
            Owner,
            route,
            &[8; 32],
            gtd_core::replication::outbox::Policy {
                timeout_ms: 10,
                retry_ms: 1,
                max_delay_ms: 5,
                max_attempts: 3,
            },
        )
        .unwrap();
        let d = b.poll_replication().unwrap().unwrap();
        b.receive_replication(&d, a.replication_request("b", &d, 15).unwrap())
            .unwrap();
    }
    {
        let (home, _panel) = apps(path.clone());
        let mut rt = home.headless_runtime(SIZE, Env::default());
        until(&mut rt, |s| s.data.tasks.len() == 4);
        assert_eq!(ordered_ids(&rt.state), ["four", "three", "two", "one"]);
        sort_by(&mut rt, "sort-updated");
        assert_eq!(ordered_ids(&rt.state), ["two", "four", "three", "one"]);
        drag_order(&mut rt, "task-one", "task-four");
        assert_eq!(ordered_ids(&rt.state), ["two", "one", "four", "three"]);
        assert_eq!(
            rt.state.data.ordering.mode(&SortView::All),
            SortMode::Custom
        );
        sort_by(&mut rt, "sort-created");
        assert_eq!(ordered_ids(&rt.state), ["four", "three", "two", "one"]);
        sort_by(&mut rt, "sort-updated");
        assert_eq!(ordered_ids(&rt.state), ["two", "four", "three", "one"]);
        sort_by(&mut rt, "sort-custom");
        click(&mut rt, "next");
        assert_eq!(ordered_ids(&rt.state), ["four", "three", "two", "one"]);
        drag_order(&mut rt, "task-four", "task-three");
        assert_eq!(ordered_ids(&rt.state), ["three", "four", "two", "one"]);
    }
    assert_eq!(a.rows(Owner, List::All).unwrap()[0].id, "four");
    let mut b = Library::open_current(&path).unwrap();
    b.restart_replication().unwrap();
    for _ in 0..8 {
        let d = b.poll_replication().unwrap().unwrap();
        b.receive_replication(&d, a.replication_request("b", &d, 20).unwrap())
            .unwrap();
    }
    assert_eq!(
        a.rows(Owner, List::All).unwrap(),
        b.rows(Owner, List::All).unwrap()
    );
    assert_eq!(a.rows(Owner, List::Next).unwrap()[0].id, "three");
    assert_eq!(
        a.ordering(Owner).unwrap().mode(&SortView::All),
        SortMode::Created
    );
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 4);
    assert_eq!(ordered_ids(&rt.state), ["two", "one", "four", "three"]);
    click(&mut rt, "next");
    assert_eq!(ordered_ids(&rt.state), ["three", "four", "two", "one"]);
    click(&mut rt, "more");
    for key in ["history", "dropped", "reminders"] {
        click(&mut rt, key);
        assert!(rt.find("sort").is_none(), "{key}");
    }
    drop((rt, b, _panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sorting_projects_groups_and_later_have_independent_orders() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.create_project(
        Owner,
        gtd_core::CreateProject {
            operation_id: id(),
            id: "Garden".into(),
            name: "Garden".into(),
            area_id: None,
        },
        7,
    )
    .unwrap();
    for name in ["Seed", "Plant", "Water"] {
        db.capture_in(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: name.into(),
                title: name.into(),
                next: false,
            },
            Location::Project("Garden".into()),
            8,
        )
        .unwrap();
        if name != "Water" {
            db.update(
                Owner,
                Update {
                    operation_id: id(),
                    task_id: name.into(),
                    edit: gtd_core::Edit::SetMaybeLater {
                        revision: 1,
                        later: true,
                    },
                },
                9,
            )
            .unwrap();
        }
    }
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.later_tasks.len() == 2);
    assert_eq!(ordered_ids(&rt.state), ["Water", "Tiles", "Window", "Tea"]);
    drag_order(&mut rt, "place-project-Garden", "place-project-Kitchen");
    assert_eq!(ordered_ids(&rt.state), ["Tiles", "Window", "Water", "Tea"]);
    click(&mut rt, "place-project-Kitchen");
    drag_order(&mut rt, "task-Window", "task-Tiles");
    assert_eq!(ordered_ids(&rt.state), ["Window", "Tiles"]);
    click(&mut rt, "all");
    sort_by(&mut rt, "sort-custom");
    assert_eq!(ordered_ids(&rt.state), ["Tiles", "Window", "Water", "Tea"]);
    click(&mut rt, "more");
    click(&mut rt, "later");
    drag_order(&mut rt, "task-Plant", "task-Seed");
    assert_eq!(ordered_ids(&rt.state), ["Seed", "Plant"]);
    click(&mut rt, "place-project-Garden");
    click(&mut rt, "later-group");
    assert_eq!(ordered_ids(&rt.state), ["Water", "Plant", "Seed"]);
    drag_order(&mut rt, "task-Plant", "task-Seed");
    assert_eq!(ordered_ids(&rt.state), ["Water", "Seed", "Plant"]);
    drop((rt, db, _panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn sorting_without_areas_preserves_filtered_slots_and_new_capture_priority() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    for name in ["A", "B", "C"] {
        db.create_project(
            Owner,
            gtd_core::CreateProject {
                operation_id: id(),
                id: name.into(),
                name: name.into(),
                area_id: None,
            },
            1,
        )
        .unwrap();
    }
    let capture = |db: &mut Library, name: &str, time: i64| {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: name.into(),
                title: name.into(),
                next: true,
            },
            time,
        )
        .unwrap();
    };
    capture(&mut db, "match-first", 1);
    capture(&mut db, "hidden", 2);
    capture(&mut db, "match-last", 3);
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    drag_order(&mut rt, "place-project-C", "place-project-A");
    drag_order(&mut rt, "place-project-A", "place-project-B");
    assert_eq!(
        rt.state
            .org
            .projects
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["C", "B", "A"]
    );
    click(&mut rt, "search");
    enter(&mut rt, "match");
    assert_eq!(ordered_ids(&rt.state), ["match-last", "match-first"]);
    drag_order(&mut rt, "task-match-first", "task-match-last");
    click(&mut rt, "clear-search");
    assert_eq!(
        ordered_ids(&rt.state),
        ["match-first", "hidden", "match-last"]
    );
    capture(&mut db, "new", 4);
    rt.state.worker.send(Request::Refresh).unwrap();
    until(&mut rt, |s| s.data.tasks.len() == 4);
    assert_eq!(
        ordered_ids(&rt.state),
        ["new", "match-first", "hidden", "match-last"]
    );
    click(&mut rt, "next");
    assert_eq!(
        ordered_ids(&rt.state),
        ["new", "match-last", "hidden", "match-first"]
    );
    drop((rt, db, _panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn non_adjacent_selection_drags_as_one_block_in_display_order() {
    use gtd_core::{SortMode, SortView};
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    for name in ["D", "C", "B", "A"] {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: name.into(),
                title: name.into(),
                next: true,
            },
            1,
        )
        .unwrap();
    }
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 4);
    assert_eq!(ordered_ids(&rt.state), ["A", "B", "C", "D"]);
    let (x, y) = rt.find("task-D").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 2., y + 2.);
    rt.pointer_up(x + 2., y + 2.);
    rt.frame(0.25);
    assert_eq!(rt.state.selection.single().unwrap(), "D");
    modified_click(&mut rt, "task-B", Mods::CMD);
    rt.frame(0.25);
    let (x, y) = rt.find("task-D").unwrap();
    let (a, b) = rt.find("task-A").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(a, b - 10.);
    rt.frame(0.016);
    assert!(rt.find("drop-line").is_some());
    rt.key(Key::Escape.into());
    rt.pointer_up(a, b - 10.);
    rt.frame(0.016);
    assert_eq!(rt.state.selection.ids.len(), 2);
    assert_eq!(
        rt.state.data.ordering.mode(&SortView::All),
        SortMode::Created
    );
    assert_eq!(ordered_ids(&rt.state), ["A", "B", "C", "D"]);
    drag_order(&mut rt, "task-D", "task-A");
    assert_eq!(ordered_ids(&rt.state), ["B", "D", "A", "C"]);
    assert_eq!(rt.state.selection.ids.len(), 2);
    assert_eq!(
        rt.state.data.ordering.mode(&SortView::All),
        SortMode::Custom
    );
    drag_order(&mut rt, "task-B", "task-C");
    assert_eq!(ordered_ids(&rt.state), ["A", "C", "B", "D"]);
    assert_eq!(db.rows(Owner, List::Next).unwrap()[0].id, "A");
    drop((rt, db, _panel));
    let (home, _panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 4);
    assert_eq!(ordered_ids(&rt.state), ["A", "C", "B", "D"]);
    drop((rt, _panel));
    std::fs::remove_file(path).unwrap();
}

fn sync_pass(a: &mut Library, b: &mut Library, now: i64) {
    use gtd_core::replication::{SyncProgress, SyncReport};
    let mut pass = b.replication_state().unwrap().start_pass();
    let progress = pass
        .run(b, 32, |d| a.replication_request("b", d, now))
        .unwrap();
    assert!(matches!(
        progress,
        SyncProgress::Complete(SyncReport {
            pending: 0,
            conflicts: 0,
            denied: 0,
            uncertain: 0,
            ..
        })
    ));
}

#[test]
fn device_settings_report_offline_edits_and_refresh_after_confirmation() {
    use gtd_core::replication::ReplicaStatus;
    let path = std::env::temp_dir().join(id());
    let mut a = project_stores(&path, true);
    let mut b = Library::open_current(&path).unwrap();
    assert_eq!(
        b.replica_status(gtd_core::Access::Agent),
        Err(Error::Denied)
    );
    assert_eq!(a.replica_status(Owner).unwrap(), None);
    b.write_task(
        Owner,
        None,
        TaskWrite::Capture {
            input: CaptureTask {
                operation_id: id(),
                task_id: id(),
                title: "Glass".into(),
                next: false,
            },
            location: Location::Project("kitchen".into()),
            reminder: None,
            assignment: None,
        },
        10,
    )
    .unwrap();
    let (_, _, settings) = fixture_apps(path.clone());
    let mut window = settings.headless_runtime(SETTINGS, Env::default());
    let pending = |s: &Preferences| match &s.replica_status {
        Ok(Some(ReplicaStatus::Ready(r))) => Some(r.pending),
        _ => None,
    };
    until(&mut window, |s| pending(s) == Some(1));
    window.frame(0.3);
    assert!(window.find("replica-status").is_some());
    until(&mut window, |s| !s.loading_clients);
    assert_eq!(
        window.find("refresh-replica").unwrap().0,
        window.find("agents-refresh").unwrap().0
    );
    assert!(a.rows(Owner, List::All).unwrap().is_empty());
    sync_pass(&mut a, &mut b, 11);
    click(&mut window, "refresh-replica");
    until(&mut window, |s| pending(s) == Some(0));
    assert_eq!(a.rows(Owner, List::All).unwrap().len(), 1);
    assert!(a.unseen(Owner).unwrap().is_empty());
    drop((window, b));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn inspector_keeps_the_project_when_editing_a_direct_area_and_locks_inheritance() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.create_project(
        Owner,
        gtd_core::CreateProject {
            operation_id: id(),
            id: "Loose".into(),
            name: "Loose".into(),
            area_id: None,
        },
        5,
    )
    .unwrap();
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.status.is_none());
    click(&mut rt, "task-Tea");
    click(&mut rt, "task-area");
    click(&mut rt, "move-area-Work");
    until(&mut rt, |s| !s.pending);
    click(&mut rt, "move-task");
    click(&mut rt, "move-project-Loose");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.detail().unwrap().area_id.as_deref(), Some("Work"));
    for (target, area) in [("move-unfiled", None), ("move-area-Work", Some("Work"))] {
        click(&mut rt, "task-area");
        click(&mut rt, target);
        until(&mut rt, |s| !s.pending);
        let task = db.detail(Owner, "Tea").unwrap().unwrap();
        assert_eq!(task.project_id.as_deref(), Some("Loose"));
        assert_eq!(task.area_id.as_deref(), area);
    }
    click(&mut rt, "move-task");
    click(&mut rt, "move-project-Kitchen");
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.detail().unwrap().area_id.as_deref(), Some("Home"));
    assert!(rt.find("task-area").is_none());
    assert!(rt.find("inherited-area").is_some());
    drop((rt, db, panel));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn remembered_name_completes_a_mention_and_opens_related_work() {
    let path = std::env::temp_dir().join(id());
    let mut db = Library::open(&path).unwrap();
    db.capture_assigned(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: id(),
            title: "Existing task".into(),
            next: false,
        },
        Location::Unfiled,
        None,
        Some("Codex".into()),
        now_ms(),
    )
    .unwrap();
    let (home, capture) = apps(path.clone());
    let mut list = home.headless_runtime(SIZE, Env::default());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    until(&mut list, |s| s.people.len() == 1);
    click(&mut list, "open");
    until(&mut panel, |s| s.people.len() == 1);
    panel.key(Key::Text("Ask @co".into()).into());
    panel.frame(0.1);
    click(&mut panel, "suggest-title-0");
    assert_eq!(panel.state.title.text, "Ask @codex ");
    click(&mut panel, "save");
    until(&mut panel, |s| !s.busy);
    until(&mut list, |s| s.data.tasks.len() == 2);
    let task = list
        .state
        .data
        .tasks
        .iter()
        .find(|t| t.title.trim() == "Ask @codex")
        .unwrap();
    let key = format!("task-{}", task.id);
    click(&mut list, &key);
    click(&mut list, "assign-task");
    click(&mut list, "rename-person-0");
    list.key(Key::Text("Reviewer".into()).into());
    list.frame(0.1);
    click(&mut list, "save-management");
    until(&mut list, |s| !s.pending);
    assert_eq!(list.state.people[0].name, "Reviewer");
    assert_eq!(list.state.people[0].handle, "codex");
    click(&mut list, "mentions-codex");
    until(&mut list, |s| s.find.page.hits.len() == 2);
    assert_eq!(list.state.find.input.text, "@codex");
    drop((list, panel, db));
    std::fs::remove_file(path).unwrap();
}

mod latency;
mod pairing;

#[test]
fn quick_entry_chooses_area_or_project_and_resets_after_save() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.create_project(
        Owner,
        gtd_core::CreateProject {
            operation_id: id(),
            id: "Loose".into(),
            name: "Loose".into(),
            area_id: None,
        },
        5,
    )
    .unwrap();
    let (home, capture) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    until(&mut rt, |s| s.org.projects.len() == 2);
    panel.state.quick_entry();
    panel.frame(0.);
    click(&mut panel, "quick-area");
    until(&mut panel, |s| !s.destination.loading);
    click(&mut panel, "quick-area-Work");
    assert_eq!(panel.state.destination.area_label(), "Work");
    save_capture(&mut panel, "Quote");
    panel.state.quick_entry();
    panel.frame(0.);
    assert_eq!(panel.state.destination.location(), Location::Unfiled);
    panel.key(Key::Text("Oven".into()).into());
    panel.frame(0.);
    click(&mut panel, "quick-project");
    until(&mut panel, |s| !s.destination.loading);
    click(&mut panel, "quick-project-Kitchen");
    assert_eq!(panel.state.destination.project_label(), "Kitchen");
    assert_eq!(panel.state.destination.area_label(), "Home");
    click(&mut panel, "save-next");
    until(&mut panel, |s| !s.busy);
    panel.state.quick_entry();
    panel.frame(0.);
    click(&mut panel, "quick-project");
    until(&mut panel, |s| !s.destination.loading);
    click(&mut panel, "quick-project-Loose");
    click(&mut panel, "quick-area");
    until(&mut panel, |s| !s.destination.loading);
    click(&mut panel, "quick-area-Work");
    save_capture(&mut panel, "Plan");
    drop((db, rt, panel));
    let db = Library::open(&path).unwrap();
    let task = &db.search_titles(Owner, "Plan").unwrap()[0];
    assert_eq!(task.project_id.as_deref(), Some("Loose"));
    assert_eq!(task.area_id.as_deref(), Some("Work"));
    let task = &db.search_titles(Owner, "Quote").unwrap()[0];
    assert_eq!(task.location(), Location::Area("Work".into()));
    let task = &db.search_titles(Owner, "Oven").unwrap()[0];
    assert!(task.next);
    assert_eq!(task.location(), Location::Project("Kitchen".into()));
    assert_eq!(task.area_id.as_deref(), Some("Home"));
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn quick_entry_shortcut_records_reloads_and_resets() {
    let path = std::env::temp_dir().join(id());
    let open = || {
        let (_, capture, settings) = fixture_apps(path.clone());
        let mut panel = capture.headless_runtime(PANEL, Env::default());
        let mut window = settings.headless_runtime(SETTINGS, Env::default());
        panel.frame(0.);
        window.frame(0.);
        window.state.hotkey = hotkey::Hotkey::load(
            path.with_added_extension("quick-entry"),
            Box::new(|key| {
                (key != "ctrl+alt+x".parse().unwrap())
                    .then(|| Box::new(|| {}) as Box<dyn FnOnce() + Send>)
            }),
        );
        (panel, window)
    };
    let (panel, mut window) = open();
    let initial = &window.state.hotkey;
    assert_eq!(initial.error, None);
    let default = initial.shortcut.clone();
    click(&mut window, "record-shortcut");
    let shortcut: rune::Shortcut = "ctrl+alt+k".parse().unwrap();
    let mods = shortcut.modifiers();
    window.physical_key_input(
        rune::PhysicalInput::Key {
            key: shortcut.physical_key(),
            mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        },
        KeyEvent {
            key: Key::Text("k".into()),
            mods,
        },
        Some('k'),
    );
    window.frame(0.);
    assert_eq!(window.state.hotkey.shortcut, shortcut);
    for key in ["k", "cmd+n", "ctrl+alt+x"] {
        window.state.hotkey.change(key.parse().unwrap());
        assert!(window.state.hotkey.error.is_some());
        assert_eq!(window.state.hotkey.shortcut, shortcut);
    }
    drop((panel, window));
    let (_panel, mut window) = open();
    assert_eq!(window.state.hotkey.shortcut, shortcut);
    click(&mut window, "reset-shortcut");
    assert_eq!(window.state.hotkey.shortcut, default);
    std::fs::remove_file(path.with_added_extension("quick-entry")).unwrap();
}

#[test]
fn interrupted_quick_entry_restores_fields_and_clears_after_save_or_cancel() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let open = || {
        let (home, capture) = apps(path.clone());
        let mut panel = capture.headless_runtime(EXPANDED_PANEL, Env::default());
        until(&mut panel, |s| s.today.is_some());
        panel.state.quick_entry();
        panel.frame(0.);
        (home, panel)
    };
    let drain = |panel: &mut Runtime<CapturePanel>| {
        panel.state.choose_destination(DestinationField::Area);
        until(panel, |s| !s.destination.loading);
    };
    let (home, mut panel) = open();
    panel.key(Key::Text("Order oven".into()).into());
    panel.frame(0.);
    click(&mut panel, "quick-project");
    until(&mut panel, |s| !s.destination.loading);
    click(&mut panel, "quick-project-Kitchen");
    click(&mut panel, "capture-assignment");
    panel.key(Key::Text("Sam".into()).into());
    panel.frame(0.);
    click(&mut panel, "reminder");
    click(&mut panel, "tomorrow");
    click(&mut panel, "timed");
    click(&mut panel, "reminder-time-minute");
    panel.key(Key::Up.into());
    panel.frame(0.);
    let time = panel.state.reminder.as_ref().unwrap().value().unwrap();
    drain(&mut panel);
    drop((home, panel));
    assert!(db.search_titles(Owner, "Order oven").unwrap().is_empty());

    let (home, mut panel) = open();
    assert_eq!(panel.state.title.text, "Order oven");
    assert_eq!(panel.state.assignee.text, "Sam");
    assert_eq!(panel.state.destination.project_label(), "Kitchen");
    assert_eq!(panel.state.destination.area_label(), "Home");
    assert_eq!(
        panel.state.reminder.as_ref().unwrap().value().unwrap(),
        time
    );
    click(&mut panel, "save-next");
    until(&mut panel, |s| !s.busy);
    drop((home, panel));
    let rows = db.search_titles(Owner, "Order oven").unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].next);
    assert_eq!(rows[0].project_id.as_deref(), Some("Kitchen"));
    assert_eq!(rows[0].assigned_to.as_deref(), Some("Sam"));
    assert_eq!(
        rows[0].reminder_ms,
        Some(db.local_reminder_ms(&time).unwrap())
    );
    assert!(db.recover_capture(Owner).unwrap().is_none());

    let (home, mut panel) = open();
    assert!(panel.state.title.text.is_empty());
    panel.key(Key::Text("Cancel this".into()).into());
    panel.frame(0.);
    panel.key(Key::Escape.into());
    panel.frame(0.);
    drain(&mut panel);
    drop((home, panel));
    assert!(db.recover_capture(Owner).unwrap().is_none());
    assert!(db.search_titles(Owner, "Cancel this").unwrap().is_empty());
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn recovered_context_survives_a_different_entry_point() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let mut draft = CaptureDraft::default();
    draft.edit(CaptureFields {
        title: "Install hood".into(),
        contextual: true,
        location: Location::Project("Kitchen".into()),
        next: true,
        ..Default::default()
    });
    draft.prepare(false, &[], id).unwrap();
    let task = draft.attempt().unwrap().task_id.clone();
    db.checkpoint_capture(Owner, Some(&draft)).unwrap();
    let (home, capture) = apps(path.clone());
    let mut panel = capture.headless_runtime(PANEL, Env::default());
    until(&mut panel, |s| s.today.is_some());
    panel.state.quick_entry();
    panel.frame(0.);
    assert!(panel.state.heading().contains("Home  /  Kitchen"));
    assert!(panel.state.defaults_to_next());
    click(&mut panel, "save");
    until(&mut panel, |s| !s.busy);
    let rows = db.search_titles(Owner, "Install hood").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, task);
    assert!(rows[0].next);
    assert_eq!(rows[0].project_id.as_deref(), Some("Kitchen"));
    drop((home, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn rendered_order_filters_and_actions_match_a_fresh_owner_snapshot() {
    use gtd_core::task_view::{Filter, TaskSnapshot};
    let path = std::env::temp_dir().join(id());
    let db = focus_fixture(&path);
    let (home, panel) = apps(path.clone());
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let snapshot = db
        .read_snapshot(|q| TaskSnapshot::read(q, Owner, rt.state.clock_ms))
        .unwrap();
    let mut view = snapshot.view(List::All);
    let positions: Vec<_> = view
        .visible()
        .map(|task| rt.find(&format!("task-{}", task.id)).unwrap().1)
        .collect();
    assert_eq!(positions.len(), 3);
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
    click(&mut rt, "area-selector");
    click(&mut rt, "place-Home");
    filter(&mut rt, "filter-Next-In Next");
    view.focus = Some("Home");
    view.filters = &[Filter::Next(true)];
    assert_eq!(view.count(List::All), 2);
    for task in &snapshot.data.tasks {
        assert_eq!(
            rt.find(&format!("task-{}", task.id)).is_some(),
            view.action_target(&task.id).is_some()
        );
    }
    task_menu(&mut rt, "task-Window");
    let task = view.action_target("Window").unwrap();
    assert_eq!(
        rt.find("rename-task").is_some(),
        view.projection(task).offers.rename.is_some()
    );
    assert!(rt.find("drop-task").is_some());
    assert!(rt.find("restore-task").is_none());
    click(&mut rt, "dismiss-task-action");
    click(&mut rt, "area-selector");
    click(&mut rt, "everything");
    open_more_list(&mut rt, "history");
    task_menu(&mut rt, "task-Brief");
    let history = snapshot.view(List::History);
    let done = history.action_target("Brief").unwrap();
    assert_eq!(
        rt.find("rename-task").is_some(),
        history.projection(done).offers.rename.is_some()
    );
    assert!(rt.find("drop-task").is_none());
    assert!(rt.find("delete-task").is_some());
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn task_feedback_explains_controls_and_undo_restores_next_and_reminder() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let at_ms = now_ms() + DAY_MS;
    let original = db.detail(Owner, "Window").unwrap().unwrap();
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Window".into(),
            edit: gtd_core::Edit::SetReminder {
                expected_version: original.reminder_version,
                at_ms: Some(at_ms),
            },
        },
        now_ms(),
    )
    .unwrap();
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    let help = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .help
            .unwrap()
    };
    assert!(help("next").contains("reminders"));
    assert!(help("next-Window").contains("Remove"));
    for action in ["maybe-later", "drop-task"] {
        task_menu(&mut rt, "task-Window");
        click(&mut rt, action);
        until(&mut rt, |s| !s.pending);
        rt.frame(0.3);
        assert!(rt.find("undo-task").is_some());
        assert!(rt.find("task-Window").is_none());
        if action == "maybe-later" {
            selection_key(&mut rt, Key::Command('z'), Mods::CMD);
        } else {
            click(&mut rt, "undo-task");
        }
        until(&mut rt, |s| !s.pending);
        let task = db.detail(Owner, "Window").unwrap().unwrap();
        assert!(task.next && !task.maybe_later && task.dropped.is_none());
        assert_eq!(task.reminder_ms, Some(at_ms));
        assert!(rt.state.available_undo().is_none());
    }
}

#[test]
fn task_feedback_moves_keyboard_focus_and_rejects_obsolete_undo() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    click(&mut rt, "next");
    selection_key(&mut rt, Key::Down, Mods::NONE);
    let first = rt.state.selection.single().unwrap().clone();
    let second = rt.state.visible().nth(1).unwrap().id.clone();
    selection_key(&mut rt, Key::Up, Mods::CMD);
    until(&mut rt, |s| !s.pending);
    assert_eq!(rt.state.selection.single(), Some(&second));
    assert!(rt.state.available_undo().is_some());
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: first.clone(),
            edit: gtd_core::Edit::SetNext(true),
        },
        now_ms(),
    )
    .unwrap();
    selection_key(&mut rt, Key::Command('r'), Mods::CMD);
    until(&mut rt, |s| s.task_by_id(&first).unwrap().next);
    assert!(rt.state.available_undo().is_none());
}

#[test]
fn offline_undo_restores_shelved_reminders_and_dropped_tasks_after_sync() {
    let path = std::env::temp_dir().join(id());
    let mut authority = Library::open(":memory:").unwrap();
    focus::seed(&mut authority);
    authority
        .update(
            Owner,
            Update {
                operation_id: id(),
                task_id: "Window".into(),
                edit: gtd_core::Edit::SetReminderDay {
                    expected_version: 0,
                    day: "2035-06-12".into(),
                },
            },
            now_ms(),
        )
        .unwrap();
    initialize_owner_copy(&mut authority, &path);
    let mut replica = Library::open_current(&path).unwrap();
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    for action in ["maybe-later", "drop-task"] {
        task_menu(&mut rt, "task-Window");
        click(&mut rt, action);
        until(&mut rt, |s| !s.pending);
        assert!(!replica.detail(Owner, "Window").unwrap().unwrap().next);
        assert!(authority.detail(Owner, "Window").unwrap().unwrap().next);
        rt.frame(0.3);
        click(&mut rt, "undo-task");
        until(&mut rt, |s| !s.pending);
        sync_pass(&mut authority, &mut replica, now_ms());
        for db in [&replica, &authority] {
            let task = db.detail(Owner, "Window").unwrap().unwrap();
            assert_eq!(task.reminder_day.as_deref(), Some("2035-06-12"));
            assert!(task.next && !task.maybe_later && task.dropped.is_none());
        }
    }
}

#[test]
fn undo_bulk_drop_preserves_each_next_choice() {
    let path = std::env::temp_dir().join(id());
    let mut db = focus_fixture(&path);
    db.update(
        Owner,
        Update {
            operation_id: id(),
            task_id: "Window".into(),
            edit: gtd_core::Edit::SetNext(false),
        },
        now_ms(),
    )
    .unwrap();
    let (home, _) = apps(path);
    let mut rt = home.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 3);
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    click(&mut rt, "panel-bulk-drop");
    until(&mut rt, |s| !s.pending);
    assert_eq!(db.rows(Owner, List::Dropped).unwrap().len(), 3);
    rt.frame(0.3);
    click(&mut rt, "undo-task");
    until(&mut rt, |s| !s.pending);
    assert!(db.rows(Owner, List::Dropped).unwrap().is_empty());
    assert_eq!(db.rows(Owner, List::Next).unwrap().len(), 2);
    assert!(!db.detail(Owner, "Window").unwrap().unwrap().next);
}
