use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};

fn key(id: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[id; 32]).unwrap()
}
pub(super) fn public(id: u8) -> [u8; 32] {
    key(id).public_key().as_ref().try_into().unwrap()
}

#[test]
fn installation_status_rejects_incomplete_transfers_and_missing_checkpoints() {
    let f = Fixture::new();
    let db = f.authority();
    assert_eq!(
        db.installation_status(Access::Owner).unwrap().role,
        InstallationRole::Active
    );
    assert_eq!(db.installation_status(Access::Agent), Err(Error::Denied));
    db.0.execute("UPDATE host SET role='frozen',transfer='orphan'", [])
        .unwrap();
    assert_eq!(db.installation_status(Access::Owner), Err(Error::Invalid));
    let peer = Peer::new(&f, "b");
    peer.db.0.execute("DELETE FROM checkpoint", []).unwrap();
    assert_eq!(
        peer.db.installation_status(Access::Owner),
        Err(Error::Invalid)
    );
}

#[test]
fn transfer_interruption_cancellation_release_and_offline_successor() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut old_job = Library::open_current(f.path("a")).unwrap();
    let mut b = Peer::new(&f, "b");
    let mut c = Peer::new(&f, "c");
    let owner = Access::Owner;
    let source = key(1);
    let target = key(2);
    let rogue = key(3);
    b.step(&mut a);
    c.step(&mut a);
    c.save(capture("prior"));
    let lost = c.poll();
    answer(&mut a, &lost).unwrap();
    c.save(capture("offline"));
    c.restart();
    assert!(
        a.authorize_target(Access::Agent, &source, "b", public(2))
            .is_err()
    );
    a.authorize_target(owner, &source, "b", public(2)).unwrap();
    assert!(a.freeze(owner, &rogue, "b").is_err());
    let cancelled = a.freeze(owner, &source, "b").unwrap();
    reopen(&mut a);
    assert_eq!(a.frozen_transfer(owner, &source).unwrap(), cancelled);
    assert!(a.freeze(owner, &source, "b").is_err());
    assert!(a.cancel_transfer(owner, &rogue, &cancelled).is_err());
    a.export_frozen(owner, &cancelled, &f.path("early"))
        .unwrap();
    let mut early = Library::open_current(f.path("early")).unwrap();
    assert!(
        early
            .prepare_target(owner, &b.db, &cancelled, &target)
            .is_err()
    );
    a.cancel_transfer(owner, &source, &cancelled).unwrap();
    assert!(a.release(owner, &cancelled, &source).is_err());
    b.drain(&mut a);
    let offer = a.freeze(owner, &source, "b").unwrap();
    a.set_sort(owner, crate::SortView::All, crate::SortMode::Custom)
        .unwrap();
    b.db.set_sort(owner, crate::SortView::All, crate::SortMode::Updated)
        .unwrap();
    assert_ne!(cancelled, offer);
    reopen(&mut a);
    assert!(old_job.expire_dropped(owner, NOW, 10).is_err());
    assert!(
        old_job
            .create_project(
                owner,
                CreateProject {
                    operation_id: "late".into(),
                    id: "late".into(),
                    name: "late".into(),
                    area_id: None
                },
                NOW
            )
            .is_err()
    );
    assert!(a.cancel_transfer(owner, &source, &cancelled).is_err());
    a.export_frozen(owner, &offer, &f.path("prepared")).unwrap();
    let mut staged = Library::open_current(f.path("prepared")).unwrap();
    assert!(staged.prepare_target(owner, &b.db, &offer, &rogue).is_err());
    let ready = staged
        .prepare_target(owner, &b.db, &offer, &target)
        .unwrap();
    reopen(&mut staged);
    assert_eq!(
        staged.ordering(owner).unwrap().mode(&crate::SortView::All),
        crate::SortMode::Updated
    );
    assert_eq!(
        staged
            .prepare_target(owner, &b.db, &offer, &target)
            .unwrap(),
        ready
    );
    assert!(staged.cancel_transfer(owner, &source, &offer).is_err());
    assert!(staged.activate(owner, &offer, &target).is_err());
    assert!(a.release(owner, &offer, &source).is_err());
    assert!(a.release(owner, &ready, &rogue).is_err());
    let proof = a.release(owner, &ready, &source).unwrap();
    reopen(&mut a);
    assert_eq!(a.release_proof(2).unwrap().unwrap(), proof);
    assert!(a.cancel_transfer(owner, &source, &offer).is_err());
    assert!(a.check_authority().is_err());
    assert!(staged.check_authority().is_err());
    assert!(matches!(answer(&mut a, &lost), Ok(Response::StaleEpoch)));
    drop(a);
    drop(old_job);
    let mut altered = serde_json::to_value(&proof).unwrap();
    altered["transfer"]["target"] = "rogue".into();
    let forged = serde_json::from_value(altered).unwrap();
    assert!(staged.activate(owner, &forged, &target).is_err());
    assert!(staged.activate(owner, &proof, &rogue).is_err());
    let stale_job = Library::open_current(f.path("prepared")).unwrap();
    staged.activate(owner, &proof, &target).unwrap();
    assert!(stale_job.check_authority().is_err());
    reopen(&mut staged);
    staged.activate(owner, &proof, &target).unwrap();
    staged.check_authority().unwrap();
    c.step(&mut staged);
    c.restart();
    let query = c.poll();
    assert_eq!(query.request, Request::Pull(Read::Successor));
    c.timeout();
    c.restart();
    let query = c.poll();
    assert!(c.db.follow_release(&query, &forged).is_err());
    assert!(c.db.follow_release(&query, &offer).is_err());
    assert!(
        c.db.receive_replication(&query, Response::VerifiedSuccessor(query.route.clone()))
            .is_err()
    );
    c.db.follow_release(&query, &proof).unwrap();
    c.restart();
    c.drain(&mut staged);
    assert_eq!(head(&staged.0), 2);
    staged.activate(owner, &proof, &target).unwrap();
    assert_eq!(c.state().route().authority, "b");
    assert_eq!(
        c.state().status(&capture("prior").key()),
        Some(&Status::Settled(Decision::Accepted(1)))
    );
}

#[test]
fn checkpoint_tampering_and_pending_target_work_block_release() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    a.authorize_target(Access::Owner, &key(1), "b", public(2))
        .unwrap();
    let offer = a.freeze(Access::Owner, &key(1), "b").unwrap();
    let path = f.path("full");
    a.export_frozen(Access::Owner, &offer, &path).unwrap();
    let mut staged = Library::open_current(path).unwrap();
    assert!(
        staged
            .cancel_transfer(Access::Owner, &key(1), &offer)
            .is_err()
    );
    staged
        .0
        .execute("UPDATE projects SET name='Tampered' WHERE id='private'", [])
        .unwrap();
    assert!(
        staged
            .prepare_target(Access::Owner, &b.db, &offer, &key(2))
            .is_err()
    );
    b.save(capture("pending"));
    let clean = f.path("clean");
    a.export_frozen(Access::Owner, &offer, &clean).unwrap();
    let mut copy = Library::open_current(clean).unwrap();
    assert!(
        copy.prepare_target(Access::Owner, &b.db, &offer, &key(2))
            .is_err()
    );
    a.cancel_transfer(Access::Owner, &key(1), &offer).unwrap();
    b.drain(&mut a);
}

#[test]
fn staged_owner_pages_resume_only_while_frozen() {
    let f = Fixture::new();
    let mut a = Library::open(f.path("main")).unwrap();
    for i in 0..50 {
        a.create_project(
            Access::Owner,
            CreateProject {
                id: format!("p{i}"),
                operation_id: format!("p{i}"),
                name: format!("{i}{}", "x".repeat(350)),
                area_id: None,
            },
            NOW,
        )
        .unwrap();
    }
    let (route, offer) = a
        .begin_owner_transfer(Access::Owner, &key(1), "b", public(2))
        .unwrap();
    let mut b = Library::open(f.path("peer")).unwrap();
    b.initialize_owner_replica(
        Access::Owner,
        route,
        &public(1),
        Policy {
            timeout_ms: 10,
            retry_ms: 1,
            max_delay_ms: 5,
            max_attempts: 5,
        },
    )
    .unwrap();
    let mut read = a.frozen_reader(Access::Owner, &offer, "b").unwrap();
    let d = b.poll_replication().unwrap().unwrap();
    let response = read(&d).unwrap();
    assert!(matches!(&response,Response::OwnerPage(p) if !p.complete()));
    b.receive_replication(&d, response).unwrap();
    let next = b.poll_replication().unwrap().unwrap();
    let part = read(&next).unwrap();
    drop(read);
    let mut resumed = a.frozen_reader(Access::Owner, &offer, "b").unwrap();
    assert_eq!(
        serde_json::to_vec(&part).unwrap(),
        serde_json::to_vec(&resumed(&next).unwrap()).unwrap()
    );
    Library::open_current(f.path("main"))
        .unwrap()
        .cancel_owner_transfer(Access::Owner, &key(1), &offer)
        .unwrap();
    assert!(resumed(&next).is_err());
}

#[test]
fn frozen_authority_serves_catchup_and_cancellation_resumes_the_same_epoch() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    let mut c = Peer::new(&f, "c");
    b.step(&mut a);
    c.step(&mut a);
    a.submit(Access::Owner, PROJECT, capture("earlier"), NOW)
        .unwrap();
    a.authorize_target(Access::Owner, &key(1), "b", public(2))
        .unwrap();
    let offer = a.freeze(Access::Owner, &key(1), "b").unwrap();
    b.drain(&mut a);
    c.save(capture("later"));
    let d = c.poll();
    let reply = answer(&mut a, &d).unwrap();
    assert!(matches!(reply, Response::NotDelivered { .. }));
    c.receive(&d, reply);
    assert_eq!(head(&a.0), 1);
    a.cancel_transfer(Access::Owner, &key(1), &offer).unwrap();
    c.drain(&mut a);
    assert_eq!(head(&a.0), 2);
    assert_eq!(c.state().route().epoch, 1);
}

#[test]
fn reminder_dispatch_must_settle_before_release() {
    let f = Fixture::new();
    let mut a = f.authority();
    let owner = Access::Owner;
    let Command::CaptureV1(input) = capture("reminder").command else {
        unreachable!()
    };
    a.capture_with_reminder(
        owner,
        input,
        Location::Unfiled,
        Some(crate::Reminder::At(NOW)),
        NOW - 1,
    )
    .unwrap();
    a.authorize_target(owner, &key(1), "b", public(2)).unwrap();
    let due = a.due_reminders(owner, NOW).unwrap().pop().unwrap();
    let notification = a.deliver_reminder(owner, &due, NOW).unwrap().unwrap();
    assert!(matches!(a.freeze(owner, &key(1), "b"), Err(Error::Stale)));
    a.confirm_delivery(owner, &notification.id, NOW + 1)
        .unwrap();
    a.freeze(owner, &key(1), "b").unwrap();
    assert_eq!(
        a.confirm_delivery(owner, &notification.id, NOW + 2),
        Err(Error::Stale)
    );
    assert!(matches!(
        a.deliver_reminder(owner, &due, NOW + 2),
        Err(Error::Stale)
    ));
}

#[test]
fn interrupted_proof_commits_leave_both_sides_fenced_until_retry() {
    let f = Fixture::new();
    let mut a = f.authority();
    let mut b = Peer::new(&f, "b");
    b.step(&mut a);
    let owner = Access::Owner;
    a.authorize_target(owner, &key(1), "b", public(2)).unwrap();
    let offer = a.freeze(owner, &key(1), "b").unwrap();
    let path = f.path("staged");
    a.export_frozen(owner, &offer, &path).unwrap();
    let mut staged = Library::open_current(path).unwrap();
    let ready = staged
        .prepare_target(owner, &b.db, &offer, &key(2))
        .unwrap();
    let crash = "CREATE TEMP TRIGGER crash AFTER INSERT ON succession BEGIN SELECT raise(ABORT,'crash'); END";
    a.0.execute_batch(crash).unwrap();
    assert!(matches!(
        a.release(owner, &ready, &key(1)),
        Err(Error::Storage(_))
    ));
    reopen(&mut a);
    assert!(a.check_authority().is_err());
    assert_eq!(a.release_proof(2).unwrap(), None);
    let proof = a.release(owner, &ready, &key(1)).unwrap();
    staged.0.execute_batch(crash).unwrap();
    assert!(matches!(
        staged.activate(owner, &proof, &key(2)),
        Err(Error::Storage(_))
    ));
    reopen(&mut staged);
    assert!(staged.check_authority().is_err());
    assert!(a.check_authority().is_err());
    staged.activate(owner, &proof, &key(2)).unwrap();
    staged.check_authority().unwrap();
}
