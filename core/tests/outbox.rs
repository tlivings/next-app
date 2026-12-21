use gtd_core::{
    CaptureTask, Error,
    replication::{outbox::*, *},
};

fn route() -> Route {
    Route {
        library: "personal".into(),
        installation: "linux".into(),
        scope: "kitchen".into(),
        authority: "mac".into(),
        generation: "original".into(),
        epoch: 1,
    }
}
fn machine() -> Outbox {
    Outbox::new(
        route(),
        Policy {
            timeout_ms: 100,
            retry_ms: 10,
            max_delay_ms: 25,
            max_attempts: 4,
        },
    )
}
fn capture(id: &str) -> Intent {
    Intent {
        actor: "codex".into(),
        command: Command::CaptureV1(CaptureTask {
            operation_id: id.into(),
            task_id: format!("task-{id}"),
            title: "Measure window".into(),
            next: true,
        }),
        after: None,
    }
}
fn send(q: &mut Outbox) -> Dispatch {
    let d = q.dispatch().unwrap();
    assert!(q.dispatch().is_none());
    d
}

#[test]
fn lost_reply_reopens_in_reconciliation_before_any_retry() {
    let path = std::env::temp_dir().join(format!("gtd-queue-{}.sqlite", std::process::id()));
    let c = capture("op");
    let key = c.key();
    let mut db = Checkpoint::open(&path, &machine()).unwrap();
    db.apply(|q| q.queue(c.clone())).unwrap();
    let d = db.apply(|q| Ok(send(q))).unwrap();
    assert_eq!(d.request, Request::Push(c.clone()));
    drop(db);
    let mut db = Checkpoint::open(&path, &machine()).unwrap();
    db.apply(|q| {
        q.restart();
        assert_eq!(q.recovery(), [Effect::Reconcile(key.clone())]);
        assert!(q.dispatch().is_none());
        q.read(Read::Receipt(key.clone()))?;
        let lookup = send(q);
        assert_eq!(lookup.request, Request::Pull(Read::Receipt(key.clone())));
        assert_eq!(q.reply(d.attempt, Reply::Denied), None);
        q.reply(lookup.attempt, Reply::ReadComplete);
        q.reconcile(&route(), &key, Decision::Accepted(42))
    })
    .unwrap();
    let mut q = db.state().unwrap();
    q.restart();
    q.queue(c).unwrap();
    assert_eq!(
        q.status(&key),
        Some(&Status::Settled(Decision::Accepted(42)))
    );
    assert!(q.dispatch().is_none());
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn admission_is_atomic_and_binds_intent_and_actor() {
    let mut db = Checkpoint::open(":memory:", &machine()).unwrap();
    let c = capture("1");
    let mut changed = c.clone();
    let Command::CaptureV1(t) = &mut changed.command else {
        panic!()
    };
    t.title.push('!');
    assert_eq!(
        db.apply(|q| {
            q.queue(c.clone())?;
            q.queue(changed)
        }),
        Err(Error::OperationConflict)
    );
    assert!(db.state().unwrap().dispatch().is_none());
    let mut other = c.clone();
    other.actor = "agent2".into();
    db.apply(|q| {
        q.queue(c.clone())?;
        q.queue(c.clone())?;
        q.queue(other.clone())
    })
    .unwrap();
    let mut q = db.state().unwrap();
    let d = send(&mut q);
    q.reply(d.attempt, Reply::Accepted(1));
    assert_eq!(send(&mut q).request, Request::Push(other));
}

#[test]
fn dependency_waits_for_confirmation_but_unrelated_work_and_reads_progress() {
    for reply in [Reply::Accepted(5), Reply::Conflict, Reply::Denied] {
        let mut q = machine();
        let a = capture("a");
        let mut child = capture("b");
        child.after = Some(a.key());
        assert_eq!(q.queue(child.clone()), Err(Error::BrokenReference));
        q.queue(a.clone()).unwrap();
        q.queue(child.clone()).unwrap();
        q.queue(capture("c")).unwrap();
        let d = send(&mut q);
        assert_eq!(q.advance(99), None);
        assert_eq!(q.advance(1), Some(Effect::Reconcile(a.key())));
        assert_eq!(q.reply(d.attempt, Reply::Accepted(5)), None);
        let other = send(&mut q);
        assert_eq!(other.request, Request::Push(capture("c")));
        q.reply(other.attempt, Reply::Accepted(4));
        q.reconcile(&route(), &a.key(), Decision::Retry).unwrap();
        q.advance(10);
        let again = send(&mut q);
        assert_eq!(again.request, d.request);
        let accepted = matches!(reply, Reply::Accepted(_));
        q.reply(again.attempt, reply);
        assert_eq!(
            q.dispatch().map(|d| d.request),
            accepted.then_some(Request::Push(child))
        );
    }
}

#[test]
fn bounded_backoff_uses_virtual_elapsed_time_and_preserves_work() {
    let mut q = machine();
    let c = capture("1");
    q.queue(c.clone()).unwrap();
    for delay in [12, 22, 25] {
        let d = send(&mut q);
        q.reply(d.attempt, Reply::NotDelivered { jitter_ms: 2 });
        q.advance(delay - 1);
        assert!(q.dispatch().is_none());
        q.advance(1);
    }
    let d = send(&mut q);
    q.reply(d.attempt, Reply::NotDelivered { jitter_ms: 0 });
    q.advance(u64::MAX);
    assert_eq!(q.status(&c.key()), Some(&Status::Stalled));
    q.resume_stalled();
    assert_eq!(send(&mut q).request, Request::Push(c));
}

#[test]
fn stale_epoch_stops_old_route_even_after_restart() {
    let mut q = machine();
    let c = capture("1");
    q.queue(c.clone()).unwrap();
    q.queue(capture("2")).unwrap();
    let d = send(&mut q);
    assert_eq!(
        q.reply(d.attempt, Reply::StaleEpoch),
        Some(Effect::ResolveAuthority)
    );
    q.restart();
    assert_eq!(q.recovery(), [Effect::ResolveAuthority]);
    assert!(q.dispatch().is_none());
    assert_eq!(q.read(Read::Snapshot), Err(Error::Stale));
    q.read(Read::Successor).unwrap();
    let proof = send(&mut q);
    q.reply(proof.attempt, Reply::ReadComplete);
    assert_eq!(q.verified_successor(route()), Err(Error::Denied));
    let next = Route {
        authority: "linux".into(),
        epoch: 2,
        ..route()
    };
    q.verified_successor(next.clone()).unwrap();
    assert_eq!(q.recovery(), [Effect::Reconcile(c.key())]);
    assert_eq!(
        q.reconcile(&route(), &c.key(), Decision::Retry),
        Err(Error::Stale)
    );
    q.reconcile(&next, &c.key(), Decision::Accepted(7)).unwrap();
    let sent = send(&mut q);
    assert_eq!(sent.route, next);
    assert_eq!(sent.request, Request::Push(capture("2")));
}

#[test]
fn replaceable_reads_coalesce_retry_and_expire_on_restart() {
    let mut q = machine();
    q.read(Read::Snapshot).unwrap();
    let d = send(&mut q);
    q.read(Read::Snapshot).unwrap();
    q.advance(100);
    assert!(q.dispatch().is_none());
    q.advance(10);
    let retry = send(&mut q);
    assert_ne!(retry.attempt, d.attempt);
    assert_eq!(
        q.reply(retry.attempt, Reply::ReadComplete),
        Some(Effect::ReadComplete(Read::Snapshot))
    );
    assert!(q.dispatch().is_none());
    q.read(Read::Snapshot).unwrap();
    q.restart();
    assert!(q.dispatch().is_none());
}

#[test]
fn revoked_queue_cannot_be_woken_by_late_results() {
    let mut q = machine();
    q.queue(capture("1")).unwrap();
    let d = send(&mut q);
    q.revoke();
    q.restart();
    assert_eq!(q.reply(d.attempt, Reply::Accepted(1)), None);
    assert_eq!(q.queue(capture("2")), Err(Error::Denied));
    assert_eq!(q.read(Read::Snapshot), Err(Error::Denied));
    assert!(q.dispatch().is_none());
}

#[test]
fn canonical_change_can_settle_an_inflight_push_before_its_reply() {
    let mut q = machine();
    let c = capture("t");
    q.queue(c.clone()).unwrap();
    let d = send(&mut q);
    q.reconcile(&route(), &c.key(), Decision::Accepted(8))
        .unwrap();
    assert_eq!(q.reply(d.attempt, Reply::StaleEpoch), None);
    assert_eq!(q.advance(200), None);
    assert_eq!(
        q.recovery(),
        [Effect::Settled(c.key(), Decision::Accepted(8))]
    );
    assert!(q.dispatch().is_none());
}

#[test]
fn expired_evidence_cannot_release_a_write_for_retry() {
    let mut q = machine();
    let key = capture("t").key();
    q.queue(capture("t")).unwrap();
    let d = send(&mut q);
    q.reply(d.attempt, Reply::Unknown);
    q.reconcile(&route(), &key, Decision::Uncertain).unwrap();
    q.restart();
    q.resume_stalled();
    assert_eq!(
        q.reconcile(&route(), &key, Decision::Retry),
        Err(Error::Stale)
    );
    assert!(q.dispatch().is_none());
    q.reconcile(&route(), &key, Decision::Accepted(4)).unwrap();
    assert_eq!(
        q.status(&key),
        Some(&Status::Settled(Decision::Accepted(4)))
    );
}

#[test]
fn aborting_sqlite_commit_never_releases_a_send_effect() {
    let path = std::env::temp_dir().join(format!("gtd-abort-{}.sqlite", std::process::id()));
    let mut db = Checkpoint::open(&path, &machine()).unwrap();
    db.apply(|q| q.queue(capture("t"))).unwrap();
    let probe = rusqlite::Connection::open(&path).unwrap();
    probe.execute_batch("CREATE TRIGGER abort_send BEFORE UPDATE ON checkpoint BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(matches!(
        db.apply(|q| Ok(q.dispatch())),
        Err(Error::Storage(_))
    ));
    assert_eq!(
        db.state().unwrap().status(&capture("t").key()),
        Some(&Status::Queued)
    );
    drop((db, probe));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_recovery_read_and_repeated_writes_cannot_starve_each_other() {
    let mut q = machine();
    let lookup = Read::Receipt(capture("initial").key());
    q.read(lookup.clone()).unwrap();
    let first = send(&mut q);
    q.reply(first.attempt, Reply::Unknown);
    for i in 0..8 {
        q.queue(capture(&i.to_string())).unwrap();
        q.advance(2);
        let d = send(&mut q);
        if i == 4 {
            assert_eq!(d.request, Request::Pull(lookup.clone()));
            assert_eq!(
                q.reply(d.attempt, Reply::Denied),
                Some(Effect::AccessDenied(lookup.clone()))
            );
        } else {
            assert!(matches!(d.request, Request::Push(_)));
            q.reply(d.attempt, Reply::Accepted(i + 1));
        }
    }
}

#[test]
fn interrupted_sends_never_repeat_without_proven_absence() {
    for schedule in 0..4096 {
        let c = capture("t");
        let key = c.key();
        let mut q = machine();
        q.queue(c).unwrap();
        let d = send(&mut q);
        for i in 0..6 {
            match (schedule >> (2 * i)) & 3 {
                0 => q.restart(),
                1 => {
                    q.advance(100);
                }
                2 => {
                    q.reply(d.attempt, Reply::Unknown);
                }
                _ => {
                    q.reply(d.attempt, Reply::Accepted(7));
                }
            }
            assert!(q.dispatch().is_none(), "schedule {schedule}, step {i}");
        }
        q.restart();
        q.reconcile(&route(), &key, Decision::Accepted(7)).unwrap();
        assert_eq!(
            q.status(&key),
            Some(&Status::Settled(Decision::Accepted(7))),
            "schedule {schedule}"
        );
        assert!(q.dispatch().is_none());
    }
}
