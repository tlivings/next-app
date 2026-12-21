use super::*;
use gtd_core::edit_draft::{NoteDraft, ReminderDraft, TitleDraft};

fn seeded() -> Installation {
    let host = Installation::new();
    let mut client = host.launch();
    client.begin("Window", None);
    client.save("sample").unwrap();
    host
}

fn task(host: &Installation) -> Task {
    host.read().detail(Owner, "sample").unwrap().unwrap()
}

fn submit(host: &Installation, write: TaskWrite) -> Result<Admission, Error> {
    host.read().execute(Owner, write.into(), NOW + 1)
}

#[test]
fn interrupted_edit_restores_the_same_attempt_and_skips_committed_work() {
    use gtd_core::edit_draft::EditorDraft;
    let host = seeded();
    let mut draft = TitleDraft::new(&task(&host));
    let update = draft.prepare("Mine", || "once".into()).unwrap();
    let saved = EditorDraft::Title(draft, "Mine".into());
    assert_eq!(
        host.read()
            .checkpoint_editors(Agent, std::slice::from_ref(&saved)),
        Err(Error::Denied)
    );
    host.read().checkpoint_editors(Owner, &[saved]).unwrap();
    let EditorDraft::Title(mut restored, text) =
        host.read().recover_editors(Owner).unwrap().pop().unwrap()
    else {
        panic!()
    };
    assert_eq!(restored.prepare(&text, || panic!()).unwrap(), update);
    submit(&host, TaskWrite::Update(update)).unwrap();
    assert!(host.read().recover_editors(Owner).unwrap().is_empty());
    assert_eq!(task(&host).title, "Mine");
}

#[test]
fn task_03_review_each_new_title() {
    let host = seeded();
    let mut draft = TitleDraft::new(&task(&host));
    assert_eq!(draft.prepare(" ", || panic!()), Err(Error::Invalid));
    for (other, op, attempt) in [("First", "a", "try-a"), ("Second", "b", "try-b")] {
        host.launch().rename("sample", op, other);
        let update = draft.prepare("Mine", || attempt.into()).unwrap();
        assert_eq!(update.operation_id, attempt);
        let Err(Error::TitleConflict(saved)) = submit(&host, TaskWrite::Update(update)) else {
            panic!("expected a stale title")
        };
        draft.changed_elsewhere(saved);
        assert_eq!(draft.conflict.as_deref(), Some(other));
        assert_eq!(task(&host).title, other);
    }
    let update = draft.prepare("Mine", || "replace".into()).unwrap();
    let receipt = submit(&host, TaskWrite::Update(update)).unwrap();
    let retry = draft.prepare("Mine", || panic!()).unwrap();
    assert_eq!(submit(&host, TaskWrite::Update(retry)), Ok(receipt));
    assert_eq!(task(&host).title, "Mine");
}

#[test]
fn note_02_review_and_retry_correction() {
    let host = seeded();
    let mut append = NoteDraft::new(Some("sample".into()));
    let mut ids = ["note", "append"].into_iter();
    let (key, write) = append
        .prepare("Original", || ids.next().unwrap().into())
        .unwrap();
    let first = submit(&host, write).unwrap();
    let (same, retry) = append.prepare("Original", || panic!()).unwrap();
    assert_eq!(key, same);
    assert_eq!(submit(&host, retry), Ok(first));
    let note = host.read().note(Owner, &key).unwrap().unwrap();
    let mut draft = NoteDraft::edit(&note);
    let (_, other) = NoteDraft::edit(&note)
        .prepare("Other", || "other".into())
        .unwrap();
    submit(&host, other).unwrap();
    let (_, mine) = draft.prepare("Mine", || "mine".into()).unwrap();
    let Err(Error::NoteConflict { current, revision }) = submit(&host, mine) else {
        panic!("expected a stale correction")
    };
    draft.changed_elsewhere(current, revision);
    assert_eq!(draft.conflict.as_deref(), Some("Other"));
    let saved = host.read().task_notes(Owner, "sample").unwrap();
    assert_eq!(saved[0].body, "Other");
    assert!(!draft.unchanged("Mine", &saved));
    let (_, replace) = draft.prepare("Mine", || "replace".into()).unwrap();
    assert_eq!(replace.operation_id(), "replace");
    let receipt = submit(&host, replace).unwrap();
    let (_, retry) = draft.prepare("Mine", || panic!()).unwrap();
    assert_eq!(submit(&host, retry), Ok(receipt));
    let notes = host.read().task_notes(Owner, "sample").unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].revision, 3);
    assert_eq!(notes[0].body, "Mine");
}

#[test]
fn time_03_review_reschedule_and_clear() {
    let host = seeded();
    let mut draft = ReminderDraft::new(&task(&host));
    let local = Some("2030-06-01 09:00".to_string());
    let save = draft.prepare(local.clone(), || "mine".into());
    host.launch()
        .edit(
            "sample",
            "other",
            Edit::SetReminderDay {
                expected_version: 0,
                day: "2030-06-02".into(),
            },
        )
        .unwrap();
    let apply = |save: gtd_core::edit_draft::ReminderSave| {
        submit(&host, TaskWrite::Update(save.resolve(&host.read())?))
    };
    assert_eq!(apply(save), Err(Error::Stale));
    let saved = task(&host);
    assert!(draft.changed_elsewhere(&saved));
    assert_eq!(draft.conflict.as_ref(), Some(&saved.reminder_local));
    assert_eq!(saved.reminder_local.as_deref(), Some("2030-06-02"));
    let replace = draft.prepare(local.clone(), || "replace".into());
    let receipt = apply(replace).unwrap();
    assert_eq!(
        apply(draft.prepare(local.clone(), || panic!())),
        Ok(receipt)
    );
    assert_eq!(task(&host).reminder_local, local);
    let mut stale = ReminderDraft::new(&saved);
    assert_eq!(
        apply(stale.prepare(None, || "clear-old-day".into())),
        Err(Error::Stale)
    );
    assert_eq!(task(&host).reminder_local, local);
    let mut clear = ReminderDraft::new(&task(&host));
    apply(clear.prepare(None, || "clear".into())).unwrap();
    assert!(task(&host).reminder_local.is_none());
    assert_eq!(
        apply(draft.prepare(None, || "stale-clear".into())),
        Err(Error::Stale)
    );
    assert!(draft.changed_elsewhere(&task(&host)));
    assert_eq!(draft.conflict, Some(None));
}

#[test]
fn edit_01_rollback_and_replay() {
    let host = seeded();
    let original = task(&host);
    let rename = TitleDraft::new(&original)
        .prepare("Door", || "rename".into())
        .unwrap();
    let schedule = ReminderDraft::new(&original)
        .prepare(Some("2030-06-02".into()), || "schedule".into())
        .resolve(&host.read())
        .unwrap();
    let mut ids = ["note", "append"].into_iter();
    let (_, append) = NoteDraft::new(Some("sample".into()))
        .prepare("Before", || ids.next().unwrap().into())
        .unwrap();
    let correction = TaskWrite::Correct(CorrectNote {
        operation_id: "correct".into(),
        note_id: "note".into(),
        body: "After".into(),
        revision: 1,
    });
    let writes = vec![
        TaskWrite::Update(rename),
        TaskWrite::Update(schedule),
        append,
        correction,
    ];
    let connection = rusqlite::Connection::open(host.path()).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER block_correction BEFORE UPDATE OF body ON notes
        BEGIN SELECT RAISE(ABORT, 'injected correction failure'); END;",
        )
        .unwrap();
    let run = |now| host.read().execute_tasks(Owner, writes.clone(), now);
    assert!(
        matches!(run(NOW+1), Err(Error::Storage(message)) if message.contains("injected correction failure"))
    );
    assert_eq!(task(&host), original);
    assert!(host.read().note(Owner, "note").unwrap().is_none());
    for write in &writes {
        assert_eq!(
            host.read().command_status(Owner, write.operation_id()),
            Ok(None)
        );
    }
    connection
        .execute_batch("DROP TRIGGER block_correction")
        .unwrap();
    let receipts = run(NOW + 2).unwrap();
    assert_eq!(receipts.len(), writes.len());
    let saved = task(&host);
    assert_eq!(saved.title, "Door");
    assert_eq!(saved.reminder_local.as_deref(), Some("2030-06-02"));
    assert_eq!(saved.last_activity_ms, NOW + 2);
    assert_eq!(saved.note_count, 1);
    let note = host.read().note(Owner, "note").unwrap().unwrap();
    assert_eq!((note.body.as_str(), note.revision), ("After", 2));
    let later = TitleDraft::new(&saved)
        .prepare("Gate", || "later".into())
        .unwrap();
    host.read()
        .execute(Owner, TaskWrite::Update(later).into(), NOW + 3)
        .unwrap();
    let current = task(&host);
    assert_eq!(current.title, "Gate");
    let current_note = host.read().note(Owner, "note").unwrap().unwrap();
    assert_eq!(current_note.task_title.as_deref(), Some("Gate"));
    assert_eq!(run(NOW + 4), Ok(receipts));
    assert_eq!(task(&host), current);
    assert_eq!(
        host.read().note(Owner, "note").unwrap().unwrap(),
        current_note
    );
    let different = TitleDraft::new(&current)
        .prepare("Fence", || "rename".into())
        .unwrap();
    assert_eq!(
        submit(&host, TaskWrite::Update(different)),
        Err(Error::OperationConflict)
    );
    assert_eq!(task(&host), current);
}
