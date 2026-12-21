use super::*;

fn large(id: &str) -> TaskWrite {
    TaskWrite::Append(AppendNote {
        operation_id: format!("append-{id}"),
        note_id: id.into(),
        task_id: None,
        body: format!("{id} {}", "🚲墨\n\\\"".repeat(4000)),
        sources: vec![],
    })
}

fn put(db: &mut Library, id: &str) {
    db.write_task(Owner, None, large(id), NOW).unwrap();
}

fn page(a: &mut Library, d: &Dispatch) -> OwnerPage {
    let Response::OwnerPage(page) = answer(a, d).unwrap() else {
        panic!("expected owner page")
    };
    assert!(page.encoded_len() <= OWNER_PAGE_BYTES);
    OwnerPage::decode(&serde_json::to_vec(&page).unwrap()).unwrap()
}

fn finish(a: &mut Library, b: &mut Peer, expected: u64) {
    for _ in 0..BUDGET {
        if b.state().sync.stage.is_none() {
            assert_eq!(b.state().sync.cursor(), Some(expected));
            return;
        }
        let before = b.state().sync.cursor();
        let d = b.poll();
        let p = page(a, &d);
        assert_eq!(p.through(), expected);
        let end = p.complete();
        assert!(b.receive(&d, Response::OwnerPage(p.clone())));
        assert!(!b.receive(&d, Response::OwnerPage(p)));
        if !end {
            assert_eq!(b.state().sync.cursor(), before);
        }
    }
    panic!("incomplete staged transfer")
}

#[test]
fn incremental_edit_does_not_send_or_reinstall_unrelated_rows() {
    let f = Fixture::new();
    let mut a = f.authority();
    put(&mut a, "unrelated");
    let mut b = peer(&f, &mut a, "owner");
    assert_eq!(b.state().sync.cursor(), None);
    assert!(b.db.note(Owner, "unrelated").unwrap().is_none());
    let start = head(&a.0);
    b.restart();
    finish(&mut a, &mut b, start);
    b.db.0.execute_batch("CREATE TEMP TRIGGER untouched BEFORE DELETE ON notes BEGIN SELECT RAISE(ABORT,'reinstall'); END;").unwrap();
    a.create_area(Owner, area(), NOW).unwrap();
    let d = b.poll();
    let p = page(&mut a, &d);
    assert!(!p.is_snapshot() && p.complete());
    assert!(!p.data.contains("unrelated"));
    assert!(p.encoded_len() < 2048);
    b.receive(&d, Response::OwnerPage(p));
    assert_eq!(b.db.areas(Owner).unwrap()[0].name, "Home");
    assert_eq!(
        b.db.note(Owner, "unrelated").unwrap(),
        a.note(Owner, "unrelated").unwrap()
    );
    let read = b.poll();
    assert!(matches!(answer(&mut a, &read), Ok(Response::Current(_))));
    assert_eq!(
        a.0.query_row("SELECT count(*) FROM owner_exports", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn negotiated_named_rows_and_legacy_replies_share_a_cursor() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    a.create_area(Owner, area(), NOW).unwrap();
    let d = b.poll();
    assert_eq!(d.owner_format, Some(2));
    let named = page(&mut a, &d);
    let data: serde_json::Value = serde_json::from_str(&named.data).unwrap();
    assert_eq!(data[0]["t"][0], "areas");
    assert_eq!(data[1]["r"][2][1], "Home");
    assert_eq!(data[0]["t"][1], 1);
    // A previous authority deserializes only the original dispatch fields.
    let mut old = d.clone();
    old.owner_format = None;
    let legacy = page(&mut a, &old);
    let rows: Vec<changes::Record> = serde_json::from_str(&legacy.data).unwrap();
    assert_eq!(rows[0].0, 0);
    assert!(rows[0].2.as_ref().unwrap().starts_with('['));
    assert!(b.receive(&d, Response::OwnerPage(legacy)));
    assert_eq!(b.db.areas(Owner).unwrap()[0].name, "Home");
    a.write_task(Owner, None, task("after", Location::Unfiled), NOW)
        .unwrap();
    b.step(&mut a);
    assert!(b.db.detail(Owner, "after").unwrap().is_some());
}

#[test]
fn legacy_multipart_transfer_survives_restart_then_switches_to_named_rows() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let prior = b.state().sync.cursor();
    put(&mut a, "large");
    let sent = b.poll();
    let mut old = sent.clone();
    old.owner_format = None;
    let first = page(&mut a, &old);
    assert!(!first.complete());
    assert!(b.receive(&sent, Response::OwnerPage(first)));
    b.restart();
    assert_eq!(b.state().sync.cursor(), prior);
    let through = head(&a.0);
    finish(&mut a, &mut b, through);
    assert_eq!(
        b.db.note(Owner, "large").unwrap(),
        a.note(Owner, "large").unwrap()
    );
    a.create_area(Owner, area(), NOW).unwrap();
    let sent = b.poll();
    let page = page(&mut a, &sent);
    assert!(page.data.contains("\"areas\""));
    assert!(b.receive(&sent, Response::OwnerPage(page)));
}

#[test]
fn compare_owner_snapshot_sizes_with_one_hundred_tasks() {
    let f = Fixture::new();
    let mut a = f.authority();
    for i in 0..100 {
        a.write_task(
            Owner,
            None,
            task(&format!("task-{i}"), Location::Unfiled),
            NOW,
        )
        .unwrap();
    }
    let mut b = peer(&f, &mut a, "owner");
    let mut sent = b.poll();
    sent.request = Request::Pull(Read::Snapshot);
    sent.owner_format = None;
    let old = page(&mut a, &sent);
    sent.owner_format = Some(2);
    let named = page(&mut a, &sent);
    let bytes = |p: &OwnerPage| {
        serde_json::to_value(p).unwrap()["cursor"]["total"]
            .as_u64()
            .unwrap()
    };
    eprintln!(
        "100 tasks: v1={} bytes v2={} bytes",
        bytes(&old),
        bytes(&named)
    );
    assert!(bytes(&named) < bytes(&old) * 12 / 10);
}

#[test]
fn journal_upgrade_is_atomic_and_preserves_positions_and_tombstones() {
    let f = Fixture::new();
    let mut a = f.authority();
    a.grant_owner_replica(Owner, "owner").unwrap();
    a.0.execute_batch(
        r#"
        INSERT INTO owner_changes VALUES(0,'["first"]',8,'["first","Home","op",null]');
        INSERT INTO owner_changes VALUES(0,'["gone"]',9,NULL);
        INSERT INTO owner_changes VALUES(15,'[3]',10,'[3,"op"]');
        PRAGMA user_version=36;"#,
    )
    .unwrap();
    drop(a);
    let path = f.path("a");
    assert!(matches!(
        Library::open_current(&path),
        Err(Error::OlderSchema)
    ));
    assert!(matches!(Library::open(&path), Err(Error::Invalid)));
    let sql = Connection::open(&path).unwrap();
    assert_eq!(
        sql.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        36
    );
    assert!(
        sql.prepare("SELECT 1 FROM owner_changes WHERE position=8 AND json_type(body)='array'")
            .unwrap()
            .exists([])
            .unwrap()
    );
    sql.execute_batch(
        r#"UPDATE owner_changes SET body='[3,"op","intent",null,"keep",123,0]' WHERE position=10"#,
    )
    .unwrap();
    let mut db = Library::open(&path).unwrap();
    for predicate in [
        "position=8 AND json_extract(body,'$.name')='Home'",
        "position=9 AND body IS NULL",
        "position=10 AND json_type(body,'$.prior_later')='null'",
    ] {
        assert!(
            sql.prepare(&format!("SELECT 1 FROM owner_changes WHERE {predicate}"))
                .unwrap()
                .exists([])
                .unwrap()
        );
    }
    db.create_area(Owner, area(), NOW).unwrap();
    assert!(
        sql.prepare("SELECT 1 FROM owner_changes WHERE position<8 AND json_extract(body,'$._v')=1")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn replica_upgrade_retains_queued_intent_and_installs_by_name() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    write(&mut b.db, task("pending", Location::Unfiled));
    let cursor = b.state().sync.cursor();
    let saved = OwnerSnapshot::load(&b.db.0).unwrap();
    for (i, rows) in saved.rows.iter().enumerate() {
        for (key, body) in rows {
            let old = changes::Record(i, key.clone(), Some(body.clone()))
                .into_v1()
                .unwrap();
            b.db.0
                .execute(
                    "UPDATE sync_base SET body=cast(? AS BLOB) WHERE id=?",
                    params![old.2, format!("{i}:{key}")],
                )
                .unwrap();
        }
    }
    b.db.0.execute_batch("PRAGMA user_version=36").unwrap();
    drop(b.db);
    b.db = Library::open_replica(&b.path).unwrap();
    assert_eq!(b.state().sync.cursor(), cursor);
    assert_eq!(OwnerSnapshot::load(&b.db.0).unwrap(), saved);
    assert!(b.db.detail(Owner, "pending").unwrap().is_some());
    b.db.0
        .execute_batch("ALTER TABLE areas ADD COLUMN local_only TEXT DEFAULT 'private'")
        .unwrap();
    a.create_area(Owner, area(), NOW).unwrap();
    converge(&mut a, &mut b, 0);
    assert!(a.detail(Owner, "pending").unwrap().is_some());
    assert!(
        b.db.0
            .prepare("SELECT 1 FROM areas WHERE name='Home' AND local_only='private'")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn named_rows_require_version_and_identity_but_ignore_additive_fields() {
    let record = |body: &str| changes::Record(0, r#"["id"]"#.into(), Some(body.into()));
    let mut row = serde_json::json!({"_v":1,"future":"extra","assignment":null,"operation_id":"op","name":"Home","id":"id"});
    let legacy = record(&row.to_string()).into_v1().unwrap();
    assert_eq!(legacy.2.unwrap(), r#"["id","Home","op",null]"#);
    row["_v"] = 2.into();
    assert!(record(&row.to_string()).into_v1().is_err());
    row["_v"] = 1.into();
    row.as_object_mut().unwrap().remove("assignment");
    assert!(record(&row.to_string()).into_v1().is_err());
    assert!(record(r#"["other","Home","op",null]"#).from_v1().is_err());
}

#[test]
fn multipart_deltas_pin_a_watermark_and_survive_loss_reordering_restart_and_local_work() {
    for seed in 0..8 {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = peer(&f, &mut a, "owner");
        let prior = b.state().sync.cursor();
        put(&mut a, "first");
        let fixed = head(&a.0);
        let first = b.poll();
        let initial = page(&mut a, &first);
        assert!(!initial.is_snapshot() && !initial.complete());
        assert!(b.receive(&first, Response::OwnerPage(initial.clone())));
        let delayed = b.poll();
        let delayed_page = page(&mut a, &delayed);
        if seed & 1 != 0 {
            b.restart();
        } else {
            b.timeout();
            b.db.tick_replication(10).unwrap();
        }
        if seed & 2 != 0 {
            reopen(&mut a);
        }
        assert!(!b.receive(&delayed, Response::OwnerPage(delayed_page)));
        a.create_area(Owner, area(), NOW).unwrap();
        if seed & 4 != 0 {
            write(&mut b.db, task("local", Location::Unfiled));
        }
        let next = b.poll();
        assert!(
            b.db.receive_replication(&next, Response::OwnerPage(initial))
                .is_err()
        );
        assert_eq!(b.state().sync.cursor(), prior);
        assert!(b.db.note(Owner, "first").unwrap().is_none());
        let valid = page(&mut a, &next);
        assert!(b.receive(&next, Response::OwnerPage(valid)));
        finish(&mut a, &mut b, fixed);
        assert!(b.db.areas(Owner).unwrap().is_empty());
        assert_eq!(
            b.db.note(Owner, "first").unwrap(),
            a.note(Owner, "first").unwrap()
        );
        assert_eq!(
            b.db.detail(Owner, "local").unwrap().is_some(),
            seed & 4 != 0
        );
        converge(&mut a, &mut b, seed);
        assert_eq!(b.db.areas(Owner).unwrap().len(), 1);
    }
}

#[test]
fn malformed_oversize_and_cross_device_pages_never_publish() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let mut c = peer(&f, &mut a, "another");
    put(&mut a, "protected");
    let prior = b.state().sync.cursor();
    let d = b.poll();
    let good = page(&mut a, &d);
    let mut frame = serde_json::to_vec(&good).unwrap();
    assert!(matches!(
        OwnerPage::decode(&frame[..frame.len() - 1]),
        Err(Error::Invalid)
    ));
    frame.resize(OWNER_PAGE_BYTES, b' ');
    OwnerPage::decode(&frame).unwrap();
    frame.push(b' ');
    assert!(matches!(
        OwnerPage::decode(&frame),
        Err(Error::PayloadTooLarge)
    ));
    for (field, value, error) in [
        ("version", 3, Error::NewerSchema),
        ("total", OWNER_TRANSFER_BYTES + 1, Error::PayloadTooLarge),
    ] {
        let mut json = serde_json::to_value(&good).unwrap();
        json["cursor"][field] = value.into();
        let bad = serde_json::from_value(json).unwrap();
        assert_eq!(
            b.db.receive_replication(&d, Response::OwnerPage(bad))
                .unwrap_err(),
            error
        );
        assert!(b.state().sync.stage.is_none());
    }
    let mut corrupt = good.clone();
    corrupt.data.replace_range(..1, "!");
    let mut oversize = good.clone();
    oversize.data = "x".repeat(OWNER_PAGE_BYTES);
    let foreign = page(&mut a, &c.poll());
    for bad in [corrupt, oversize, foreign] {
        assert!(
            b.db.receive_replication(&d, Response::OwnerPage(bad))
                .is_err()
        );
        assert_eq!(b.state().sync.cursor(), prior);
        assert!(b.state().sync.stage.is_none());
    }
    b.receive(&d, Response::OwnerPage(good));
    let next = b.poll();
    a.revoke_replication(Owner, "owner").unwrap();
    assert!(matches!(answer(&mut a, &next), Ok(Response::Revoked)));
    b.receive(&next, Response::Revoked);
    b.restart();
    assert!(b.state().sync.stage.is_none());
    assert!(b.db.search_notes(Owner, "protected").unwrap().is_empty());
}

#[test]
fn missing_transfer_and_compacted_history_fall_back_without_losing_drafts() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    put(&mut a, "initial");
    b.step(&mut a);
    write(&mut b.db, task("local", Location::Unfiled));
    a.0.execute("DELETE FROM owner_exports", []).unwrap();
    b.step(&mut a);
    assert_eq!(b.state().sync.mode(), &Mode::Snapshot);
    assert!(b.db.detail(Owner, "local").unwrap().is_some());
    b.step(&mut a);
    b.restart();
    let fixed = head(&a.0);
    finish(&mut a, &mut b, fixed);
    converge(&mut a, &mut b, 0);
    assert!(a.detail(Owner, "local").unwrap().is_some());
    a.create_area(Owner, area(), NOW).unwrap();
    let through = head(&a.0);
    assert_eq!(a.compact_owner_changes(Agent, through), Err(Error::Denied));
    assert_eq!(b.db.compact_owner_changes(Owner, 0), Err(Error::Stale));
    assert_eq!(
        a.compact_owner_changes(Owner, through + 1),
        Err(Error::Stale)
    );
    a.compact_owner_changes(Owner, through).unwrap();
    a.compact_owner_changes(Owner, 0).unwrap();
    b.step(&mut a);
    assert_eq!(b.state().sync.mode(), &Mode::Snapshot);
    converge(&mut a, &mut b, 1);
}

#[test]
fn destructive_change_invalidates_export_and_applies_key_only_tombstone() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let mut c = peer(&f, &mut a, "another");
    put(&mut a, "erase");
    b.step(&mut a);
    converge(&mut a, &mut c, 0);
    a.write_task(
        Owner,
        None,
        TaskWrite::Delete(Deletion::Note {
            operation_id: "delete".into(),
            note_id: "erase".into(),
            revision: 1,
        }),
        NOW,
    )
    .unwrap();
    b.step(&mut a);
    assert_eq!(b.state().sync.mode(), &Mode::Snapshot);
    let d = c.poll();
    let p = page(&mut a, &d);
    assert!(!p.is_snapshot() && p.complete());
    assert!(!p.data.contains("🚲"));
    c.receive(&d, Response::OwnerPage(p));
    assert!(c.db.note(Owner, "erase").unwrap().is_none());
    converge(&mut a, &mut b, 2);
    converge(&mut a, &mut c, 3);
}

#[test]
fn oversized_command_rolls_back_the_whole_batch_before_admission() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let mut write = large("oversized");
    if let TaskWrite::Append(n) = &mut write {
        n.body = "墨".repeat(OWNER_PAGE_BYTES / 2);
    }
    assert_eq!(
        b.db.write_tasks(
            Owner,
            None,
            vec![task("test", Location::Unfiled), write],
            NOW
        ),
        Err(Error::PayloadTooLarge)
    );
    b.restart();
    assert!(b.state().sync.edits.is_empty());
    assert!(b.db.note(Owner, "oversized").unwrap().is_none());
    assert!(b.db.detail(Owner, "test").unwrap().is_none());
}

#[test]
fn staging_and_final_commit_crashes_keep_cursor_and_search_atomic() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let before = b.state().sync.cursor();
    put(&mut a, "atomic");
    let d = b.poll();
    b.db.0.execute_batch("CREATE TEMP TRIGGER fail BEFORE INSERT ON owner_parts BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
    assert!(
        b.db.receive_replication(&d, answer(&mut a, &d).unwrap())
            .is_err()
    );
    b.restart();
    assert!(b.state().sync.stage.is_none());
    let mut failed = false;
    for _ in 0..BUDGET {
        let d = b.poll();
        let p = page(&mut a, &d);
        assert_eq!(b.state().sync.cursor(), before);
        assert!(b.db.search_notes(Owner, "atomic").unwrap().is_empty());
        if p.complete() {
            b.db.0.execute_batch("CREATE TEMP TRIGGER fail BEFORE UPDATE ON checkpoint BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
            assert!(
                b.db.receive_replication(&d, Response::OwnerPage(p))
                    .is_err()
            );
            b.restart();
            failed = true;
            break;
        }
        b.receive(&d, Response::OwnerPage(p));
    }
    assert!(failed);
    assert_eq!(b.state().sync.cursor(), before);
    assert!(b.db.search_notes(Owner, "atomic").unwrap().is_empty());
    let fixed = head(&a.0);
    finish(&mut a, &mut b, fixed);
    assert_eq!(b.db.search_notes(Owner, "atomic").unwrap().len(), 1);
    assert_eq!(
        b.db.0
            .query_row("SELECT count(*) FROM owner_parts", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn history_and_epoch_changes_discard_incomplete_data_and_late_replies() {
    for epoch in [false, true] {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = peer(&f, &mut a, "owner");
        put(&mut a, "partial");
        b.step(&mut a);
        let d = b.poll();
        let delayed = answer(&mut a, &d).unwrap();
        if epoch {
            a.0.execute("UPDATE host SET epoch=epoch+1", []).unwrap();
        } else {
            a.0.execute("UPDATE host SET generation='next'", [])
                .unwrap();
        }
        b.receive(&d, answer(&mut a, &d).unwrap());
        assert!(!b.receive(&d, delayed));
        b.restart();
        assert!(b.state().sync.stage.is_none());
        assert!(b.db.note(Owner, "partial").unwrap().is_none());
        if epoch {
            assert!(matches!(b.poll().request, Request::Pull(Read::Successor)))
        } else {
            assert_eq!(b.state().sync.mode(), &Mode::Restore);
        }
    }
}

#[test]
fn reopening_owner_stores_keeps_offline_queue_and_history() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    write(&mut b.db, task("pending", Location::Unfiled));
    a.create_area(Owner, area(), NOW).unwrap();
    drop(a);
    drop(b.db);
    let mut a = Library::open(f.path("a")).unwrap();
    b.db = Library::open(&b.path).unwrap();
    b.restart();
    assert!(b.db.detail(Owner, "pending").unwrap().is_some());
    converge(&mut a, &mut b, 0);
    assert!(a.detail(Owner, "pending").unwrap().is_some());
    assert_eq!(b.db.areas(Owner).unwrap().len(), 1);
    a.write_task(Owner, None, task("later", Location::Unfiled), NOW)
        .unwrap();
    converge(&mut a, &mut b, 1);
    assert!(b.db.detail(Owner, "later").unwrap().is_some());
}

#[test]
fn oversized_transfer_is_explicit_and_recoverable_after_source_cleanup() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    let before = b.state().sync.cursor();
    let TaskWrite::Append(mut note) = large("big") else {
        unreachable!()
    };
    note.body = "\\".repeat(OWNER_TRANSFER_BYTES / 4);
    a.write_task(Owner, None, TaskWrite::Append(note), NOW)
        .unwrap();
    let d = b.poll();
    assert!(matches!(answer(&mut a, &d), Err(Error::PayloadTooLarge)));
    b.restart();
    assert_eq!(b.state().sync.cursor(), before);
    assert!(b.state().sync.stage.is_none());
    a.write_task(
        Owner,
        None,
        TaskWrite::Delete(Deletion::Note {
            operation_id: "cleanup".into(),
            note_id: "big".into(),
            revision: 1,
        }),
        NOW,
    )
    .unwrap();
    converge(&mut a, &mut b, 0);
}

#[test]
fn shared_deletion_expires_project_history_but_keeps_owner_delta() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    a.write_task(
        Owner,
        None,
        task("door", Location::Project(PROJECT.into())),
        NOW,
    )
    .unwrap();
    converge(&mut a, &mut b, 0);
    let detail = b.db.detail(Owner, "door").unwrap().unwrap();
    let delete = DeleteTask::preview("remove".into(), &detail, &[]);
    a.write_task(Owner, None, TaskWrite::Delete(Deletion::Task(delete)), NOW)
        .unwrap();
    let d = b.poll();
    let p = page(&mut a, &d);
    assert!(!p.is_snapshot() && p.complete());
    b.receive(&d, Response::OwnerPage(p));
    assert!(b.db.detail(Owner, "door").unwrap().is_none());
    converge(&mut a, &mut b, 1);
}

#[test]
fn large_reorder_is_published_once_after_the_last_page() {
    use crate::{ReorderView, SortMode, SortView};
    let f = Fixture::new();
    let mut a = f.authority();
    let id = |n| format!("task-{n:04}-{}", "x".repeat(80));
    let writes = (0..256).map(|n| task(&id(n), Location::Unfiled)).collect();
    a.write_tasks(Owner, None, writes, NOW).unwrap();
    let mut b = peer(&f, &mut a, "sort-pages");
    let initial = head(&a.0);
    finish(&mut a, &mut b, initial);
    let base = b.state().sync.cursor();
    let before = b.db.rows(Owner, List::All).unwrap();
    assert_eq!(before[0].id, id(255));
    a.write_library(
        Owner,
        LibraryWrite::ReorderView(ReorderView {
            operation_id: "move-last-to-first".into(),
            view: SortView::All,
            mode: SortMode::Created,
            source: crate::MoveSource::One(id(0)),
            anchor: id(255),
            side: Placement::Before,
            visible: vec![],
            grouped: false,
        }),
        NOW + 10,
    )
    .unwrap();
    let d = b.poll();
    let first = page(&mut a, &d);
    assert!(!first.complete());
    assert!(b.receive(&d, Response::OwnerPage(first)));
    b.restart();
    assert_eq!(b.state().sync.cursor(), base);
    assert_eq!(b.db.rows(Owner, List::All).unwrap(), before);
    let through = head(&a.0);
    finish(&mut a, &mut b, through);
    b.restart();
    let mut expected = before;
    expected.rotate_right(1);
    assert_eq!(b.db.rows(Owner, List::All).unwrap(), expected);
    assert_eq!(a.rows(Owner, List::All).unwrap(), expected);
    assert_eq!(
        b.db.ordering(Owner).unwrap().mode(&SortView::All),
        SortMode::Created
    );
}

#[test]
fn pass_resumes_owner_pages_and_recovers_an_interrupted_write() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = peer(&f, &mut a, "owner");
    put(&mut a, "remote");
    write(&mut b.db, task("offline", Location::Unfiled));
    let mut pass = b.state().start_pass();
    assert_eq!(
        pass.run(&mut b.db, 1, |d| answer(&mut a, d)).unwrap(),
        SyncProgress::More
    );
    assert!(b.state().sync.stage.is_some());
    b.restart();
    let mut pass = b.state().start_pass();
    let progress = pass
        .run(&mut b.db, BUDGET, |d| {
            let reply = answer(&mut a, d)?;
            Ok(if matches!(d.request, Request::Push(_)) {
                Response::Unknown
            } else {
                reply
            })
        })
        .unwrap();
    assert_eq!(progress, SyncProgress::Waiting);
    assert_eq!(progress.health(), crate::replication::SyncHealth::NotSynced);
    b.restart();
    let mut checked = false;
    let progress = b
        .state()
        .start_pass()
        .run(&mut b.db, BUDGET, |d| {
            assert!(matches!(d.request, Request::Pull(_)));
            checked |= matches!(d.request, Request::Pull(Read::Verify { .. }));
            answer(&mut a, d)
        })
        .unwrap();
    assert!(checked);
    assert_eq!(
        progress,
        SyncProgress::Complete(SyncReport {
            through: 2,
            ..Default::default()
        })
    );
    assert_eq!(
        OwnerSnapshot::read(&a.0).unwrap(),
        OwnerSnapshot::read(&b.db.0).unwrap()
    );
}
