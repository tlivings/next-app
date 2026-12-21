use super::*;

fn list_fixture(path: &std::path::Path, count: usize) -> Library {
    let mut db = Library::open(path).unwrap();
    for i in 0..count {
        db.capture(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: format!("Task-{i}"),
                title: format!("Task {i}"),
                next: i % 5 == 0,
            },
            DAY_MS + i as i64,
        )
        .unwrap();
    }
    db
}

#[test]
fn switching_lists_lands_shared_tasks_in_place_on_the_first_frame() {
    let path = std::env::temp_dir().join(id());
    let db = list_fixture(&path, 10);
    let (app, panel) = apps(path.clone());
    let mut rt = app.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.data.tasks.len() == 10);
    click(&mut rt, "all");
    rt.frame(1.);
    for key in ["next", "all"] {
        click(&mut rt, key);
        let first = rt.presented("task-Task-5").unwrap().0;
        rt.frame(1.);
        assert_eq!(first, rt.presented("task-Task-5").unwrap().0);
    }
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}

#[test]
#[ignore = "manual desktop latency measurement"]
fn list_latency() {
    for n in [50, 500] {
        let path = std::env::temp_dir().join(id());
        let db = list_fixture(&path, n);
        let start = Instant::now();
        for _ in 0..10 {
            gtd_core::task_view::TaskSnapshot::read(&db, Owner, now_ms()).unwrap();
        }
        eprintln!("{n} snapshot {:?}", start.elapsed() / 10);
        let (app, panel) = apps(path.clone());
        let mut rt = app.headless_runtime(SIZE, Env::default());
        until(&mut rt, |s| s.data.tasks.len() == n);
        click(&mut rt, "all");
        for key in ["next", "all"] {
            let mut samples = Vec::new();
            for _ in 0..15 {
                click(&mut rt, if key == "next" { "all" } else { "next" });
                rt.frame(1.);
                let start = Instant::now();
                click(&mut rt, key);
                samples.push(start.elapsed());
                rt.frame(1.);
            }
            samples.sort();
            eprintln!("{n} switch to {key} median {:?}", samples[7]);
        }
        click(&mut rt, &format!("task-Task-{}", n - 1));
        assert_eq!(rt.state.selection.focus, Some(format!("Task-{}", n - 1)));
        let mut times = Vec::new();
        for _ in 0..30 {
            let start = Instant::now();
            selection_key(&mut rt, Key::Down, Mods::NONE);
            times.push(start.elapsed());
        }
        times.sort();
        eprintln!("{n} Down key p50 {:?}, p95 {:?}", times[14], times[28]);
        assert_eq!(rt.state.detail().unwrap().id, format!("Task-{}", n - 31));
        drop((rt, panel, db));
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn switching_to_notes() {
    let path = std::env::temp_dir().join(id());
    let mut db = list_fixture(&path, 14);
    for i in 0..112 {
        db.append(
            Owner,
            gtd_core::AppendNote {
                operation_id: id(),
                note_id: format!("entry-{i}"),
                task_id: Some(format!("Task-{}", i / 8)),
                body: format!(
                    "Update {i}\n{}",
                    "Check the revised drawing and confirm the dimensions before ordering. "
                        .repeat(24)
                ),
                sources: vec![],
            },
            2 * DAY_MS + i,
        )
        .unwrap();
    }
    let (app, panel) = apps(path.clone());
    let mut rt = app.headless_runtime(SIZE, Env::default());
    until(&mut rt, |s| s.journal.records.len() == 112);
    click(&mut rt, "all");
    let start = Instant::now();
    click(&mut rt, "notes");
    eprintln!("All to 112 notes {:?}", start.elapsed());
    assert!(rt.find("card-entry-111").is_some());
    assert!(rt.presented("card-entry-0").is_none());
    click(&mut rt, "card-entry-111");
    rt.frame(0.4);
    assert!(rt.find("conversation").is_some());
    click(&mut rt, "note-entry-111");
    assert_eq!(rt.state.note_detail().unwrap().id, "entry-111");
    rt.update(|s, tx| s.open_note("entry-0", tx));
    rt.frame(0.3);
    assert_eq!(rt.state.note_detail().unwrap().id, "entry-0");
    assert!(rt.find("card-entry-0").is_some());
    selection_key(&mut rt, Key::Command('a'), Mods::CMD);
    assert_eq!(rt.state.selection.ids.len(), 112);
    drop((rt, panel, db));
    std::fs::remove_file(path).unwrap();
}
