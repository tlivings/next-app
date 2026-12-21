use super::*;

#[test]
fn pass_limits_delivery_to_initial_edits_and_confirms_a_fixed_server_position() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    b.save(capture("early"));
    b.save(note("early"));
    let mut pass = b.state().start_pass();
    assert_eq!(
        pass.run(&mut b.db, 1, |d| {
            assert!(matches!(d.request, Request::Pull(Read::Changes { .. })));
            answer(&mut a, d)
        })
        .unwrap(),
        SyncProgress::More
    );
    b.save(capture("late"));
    let mut edits = 0;
    let result = pass
        .run(&mut b.db, BUDGET, |d| {
            let reply = answer(&mut a, d)?;
            if matches!(d.request, Request::Push(_)) {
                edits += 1;
            } else if head(&a.0) == 2 {
                owner(&mut a, "early", rename("Measure early", "changed"))?;
            }
            Ok(reply)
        })
        .unwrap();
    assert_eq!(edits, 2);
    assert_eq!(
        result,
        SyncProgress::Complete(SyncReport {
            through: 2,
            pending: 1,
            ..Default::default()
        })
    );
    assert!(a.detail(Access::Owner, "late").unwrap().is_none());
    assert!(b.db.detail(Access::Owner, "late").unwrap().is_some());
    let result = b
        .state()
        .start_pass()
        .run(&mut b.db, BUDGET, |d| answer(&mut a, d))
        .unwrap();
    assert_eq!(
        result,
        SyncProgress::Complete(SyncReport {
            through: 4,
            ..Default::default()
        })
    );
    assert_eq!(rows(&a.0).unwrap(), rows(&b.db.0).unwrap());
}

#[test]
fn pass_recovers_a_lost_conflict_and_keeps_unrelated_work_moving() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    b.save(capture("t"));
    b.drain(&mut a);
    let rename_intent = Intent {
        actor: "codex".into(),
        after: None,
        command: Command::RenameV1 {
            operation_id: "rename".into(),
            task_id: "t".into(),
            expected: "Measure t".into(),
            title: "my draft".into(),
        },
    };
    b.save(rename_intent.clone());
    owner(&mut a, "t", rename("Measure t", "server title")).unwrap();
    let mut pass = b.state().start_pass();
    let result = pass.run(&mut b.db, BUDGET, |d| {
        let response = answer(&mut a, d)?;
        if matches!(d.request, Request::Push(_)) {
            assert!(matches!(response, Response::Decision(Decision::Conflict)));
            return Err(Error::Storage("connection lost".into()));
        }
        Ok(response)
    });
    assert!(matches!(result, Err(Error::Storage(_))));
    b.restart();
    b.save(capture("independent"));
    let mut checked = false;
    let result = b
        .state()
        .start_pass()
        .run(&mut b.db, BUDGET, |d| {
            match &d.request {
                Request::Pull(Read::Verify { key: k, .. }) => {
                    assert_eq!(k, &rename_intent.key());
                    checked = true;
                }
                Request::Push(i) => {
                    assert!(checked);
                    assert_eq!(i.key(), capture("independent").key());
                }
                _ => {}
            }
            answer(&mut a, d)
        })
        .unwrap();
    assert_eq!(
        result,
        SyncProgress::Complete(SyncReport {
            through: 3,
            conflicts: 1,
            ..Default::default()
        })
    );
    assert_eq!(
        b.state().replica().draft(&rename_intent.key()),
        Some(&rename_intent)
    );
    assert_eq!(rows(&a.0).unwrap(), rows(&b.db.0).unwrap());
    a.revoke_replication(Access::Owner, "b").unwrap();
    let result = b
        .state()
        .start_pass()
        .run(&mut b.db, BUDGET, |d| answer(&mut a, d))
        .unwrap();
    assert_eq!(result, SyncProgress::Stopped(Mode::Revoked));
    assert_eq!(result.health(), crate::replication::SyncHealth::Failed);
    assert!(rows(&b.db.0).unwrap().is_empty());
}

#[test]
fn pass_never_confirms_another_replicas_intent_with_the_same_operation_id() {
    for interrupted in [false, true] {
        let f = Fixture::new();
        let mut a = f.authority();
        let mut b = Peer::new(&f, "b");
        let mut c = Peer::new(&f, "c");
        b.step(&mut a);
        c.step(&mut a);
        let mut draft = capture("local");
        let Command::CaptureV1(input) = &mut draft.command else {
            unreachable!()
        };
        input.operation_id = "save-remote".into();
        b.save(draft.clone());
        if interrupted {
            assert!(matches!(b.poll().request, Request::Push(_)));
            b.restart();
        }
        c.save(capture("remote"));
        c.drain(&mut a);
        let result = b
            .state()
            .start_pass()
            .run(&mut b.db, BUDGET, |d| answer(&mut a, d))
            .unwrap();
        assert_eq!(
            result,
            SyncProgress::Complete(SyncReport {
                through: 1,
                conflicts: 1,
                ..Default::default()
            })
        );
        b.restart();
        assert_eq!(b.state().replica().draft(&draft.key()), Some(&draft));
        assert_eq!(rows(&a.0).unwrap(), rows(&b.db.0).unwrap());
        assert_eq!(head(&a.0), 1);
    }
}

#[test]
fn legacy_receipt_read_and_unbound_change_cannot_retire_a_draft() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let draft = capture("original");
    b.save(draft.clone());
    let lost = b.poll();
    answer(&mut a, &lost).unwrap();
    b.restart();
    let key = draft.key();
    b.db.apply(|c| c.outbox.read(Read::Receipt(key.clone())))
        .unwrap();
    let read = b.poll();
    assert!(matches!(read.request, Request::Pull(Read::Verify { .. })));
    let mut legacy = read.clone();
    legacy.request = Request::Pull(Read::Receipt(key.clone()));
    assert!(matches!(answer(&mut a, &legacy), Err(Error::Invalid)));
    b.receive(&read, Response::Unknown);
    let pull = b.poll();
    let Response::Changes(mut page) = answer(&mut a, &pull).unwrap() else {
        panic!()
    };
    let mut old = serde_json::to_value(&page.groups[0]).unwrap();
    old.as_object_mut().unwrap().remove("fingerprint");
    page.groups[0] = serde_json::from_value(old).unwrap();
    b.receive(&pull, Response::Changes(page));
    assert_eq!(b.state().replica().draft(&key), Some(&draft));
    b.db.tick_replication(10).unwrap();
    let mut pass = b.state().start_pass();
    let progress = pass
        .run(&mut b.db, BUDGET, |d| {
            assert!(matches!(d.request, Request::Pull(_)));
            answer(&mut a, d)
        })
        .unwrap();
    assert_eq!(
        progress,
        SyncProgress::Complete(SyncReport {
            through: 1,
            ..Default::default()
        })
    );
    assert_eq!(b.state().replica().draft(&key), None);
}

#[test]
fn accepted_write_stays_pending_until_the_final_page_is_durable() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    b.save(capture("window"));
    let mut pushed = false;
    let mut pass = b.state().start_pass();
    let progress = pass
        .run(&mut b.db, BUDGET, |d| {
            let reply = answer(&mut a, d)?;
            if pushed {
                assert!(matches!(d.request, Request::Pull(Read::Changes { .. })));
                return Ok(Response::Unknown);
            }
            pushed = matches!(d.request, Request::Push(_));
            Ok(reply)
        })
        .unwrap();
    assert_eq!(progress, SyncProgress::Waiting);
    assert_eq!(head(&a.0), 1);
    assert_eq!(
        b.db.replica_status(Access::Owner).unwrap(),
        Some(ReplicaStatus::Ready(SyncReport {
            pending: 1,
            through: 0,
            ..Default::default()
        }))
    );
    assert_eq!(
        pass.run(&mut b.db, BUDGET, |_| panic!("retry delay was ignored"))
            .unwrap(),
        SyncProgress::Waiting
    );
    b.db.tick_replication(10).unwrap();
    let progress = pass
        .run(&mut b.db, BUDGET, |d| {
            assert!(matches!(d.request, Request::Pull(_)));
            answer(&mut a, d)
        })
        .unwrap();
    assert_eq!(
        progress,
        SyncProgress::Complete(SyncReport {
            through: 1,
            ..Default::default()
        })
    );
    b.restart();
    assert_eq!(rows(&a.0).unwrap(), rows(&b.db.0).unwrap());
    assert_eq!(head(&a.0), 1);
}

#[test]
fn a_second_sender_cannot_skip_a_pending_dispatch() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    b.save(capture("first"));
    let mut other = Library::open_current(&b.path).unwrap();
    let mut first = b.state().start_pass();
    let mut second = b.state().start_pass();
    let progress = first
        .run(&mut b.db, BUDGET, |d| {
            let competing = second.run(&mut other, BUDGET, |_| panic!("duplicate sender"))?;
            assert_eq!(competing, SyncProgress::Waiting);
            answer(&mut a, d)
        })
        .unwrap();
    assert_eq!(
        progress,
        SyncProgress::Complete(SyncReport {
            through: 1,
            ..Default::default()
        })
    );
    assert_eq!(head(&a.0), 1);
}
