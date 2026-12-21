use gtd_core::{
    AppendNote, CaptureTask, Error,
    replication::{sync::*, *},
};

fn route() -> Route {
    Route {
        library: "personal".into(),
        installation: "linux".into(),
        scope: "project".into(),
        generation: "g1".into(),
        authority: "mac".into(),
        epoch: 1,
    }
}

fn ready() -> Replica {
    let mut s = Replica::new(route());
    assert_eq!(s.requests(), [Read::Snapshot]);
    s.snapshot(&route(), 10, vec![]).unwrap();
    s
}

fn capture(id: &str) -> Intent {
    Intent {
        actor: "codex".into(),
        command: Command::CaptureV1(CaptureTask {
            operation_id: format!("capture-{id}"),
            task_id: id.into(),
            title: "Measure window".into(),
            next: true,
        }),
        after: None,
    }
}
fn note() -> Intent {
    Intent {
        actor: "second".into(),
        after: Some(capture("t").key()),
        command: Command::AppendV1(AppendNote {
            operation_id: "append".into(),
            note_id: "n".into(),
            task_id: Some("t".into()),
            body: "\n27 inches  ".into(),
            sources: vec![],
        }),
    }
}
fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        title: "Canonical title".into(),
        revision: 2,
        next: false,
        actor: "codex".into(),
        notes: vec![],
        completed: false,
        rank: 1,
        details: Default::default(),
        seen: 0,
        activity: 0,
    }
}
fn page() -> Page {
    Page {
        base: 10,
        next: 11,
        through: 12,
        groups: vec![Group {
            position: 11,
            origin: Some(capture("t").key()),
            fingerprint: Some(capture("t").fingerprint()),
            upserts: vec![task("t")],
            removed: vec![],
        }],
    }
}

#[test]
fn pending_capture_and_dependent_note_are_readable_after_restart() {
    let path = std::env::temp_dir().join(format!("gtd-sync-{}.sqlite", std::process::id()));
    let mut db = Checkpoint::open(&path, &ready()).unwrap();
    db.apply(|s| {
        s.stage(capture("t"))?;
        s.attempted(&route(), &capture("t").key())?;
        s.stage(note())
    })
    .unwrap();
    drop(db);
    let mut db = Checkpoint::open(&path, &ready()).unwrap();
    let s = db.state().unwrap();
    assert_eq!(
        s.requests(),
        [
            Read::Verify {
                key: capture("t").key(),
                fingerprint: capture("t").fingerprint()
            },
            Read::Changes {
                base: 10,
                through: None
            }
        ]
    );
    let view = s.visible();
    assert_eq!(view["t"].actor, "codex");
    assert_eq!(
        view["t"].notes,
        [Note {
            id: "n".into(),
            body: "27 inches".into(),
            sources: vec![],
            revision: 1,
            at_ms: 0,
            actor: "second".into()
        }]
    );
    let failed = db.apply(|s| {
        s.apply_page(&route(), page())?;
        Err::<(), _>(Error::Invalid)
    });
    assert_eq!(failed, Err(Error::Invalid));
    assert_eq!(db.state().unwrap().cursor(), Some(10));
    assert_eq!(db.state().unwrap().visible(), view);
    db.apply(|s| s.apply_page(&route(), page())).unwrap();
    drop(db);
    let mut wrong = route();
    wrong.scope = "unrelated".into();
    assert!(matches!(
        Checkpoint::open(&path, &Replica::new(wrong)),
        Err(Error::Stale)
    ));
    let state = Checkpoint::open(&path, &ready()).unwrap().state().unwrap();
    assert_eq!(state.cursor(), Some(11));
    assert_eq!(
        state.requests(),
        [Read::Changes {
            base: 11,
            through: Some(12)
        }]
    );
    assert_eq!(state.visible()["t"].notes.len(), 1);
    assert!(!state.visible()["t"].next);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn receipt_and_page_commute_and_late_results_cannot_undo_either() {
    for receipt_first in [true, false] {
        let mut s = ready();
        let key = capture("t").key();
        s.stage(capture("t")).unwrap();
        s.attempted(&route(), &key).unwrap();
        if receipt_first {
            s.receipt(&route(), &key, Decision::Accepted(11)).unwrap();
            assert_eq!(s.cursor(), Some(10));
            assert!(s.visible()["t"].next);
        }
        s.apply_page(&route(), page()).unwrap();
        s.receipt(&route(), &key, Decision::Accepted(11)).unwrap();
        assert_eq!(
            s.receipt(&route(), &key, Decision::Conflict),
            Err(Error::Stale)
        );
        assert_eq!(s.apply_page(&route(), page()), Err(Error::Stale));
        assert_eq!(s.visible()["t"], task("t"));
        assert_eq!(s.visible().len(), 1);
    }
}

#[test]
fn bad_page_never_partially_publishes_and_fixed_bound_survives_restart() {
    let mut s = ready();
    let mut bad = page();
    bad.groups.push(Group {
        position: 12,
        origin: None,
        fingerprint: None,
        upserts: vec![],
        removed: vec!["t".into()],
    });
    assert_eq!(s.apply_page(&route(), bad), Err(Error::Invalid));
    assert!(s.visible().is_empty());
    assert_eq!(s.cursor(), Some(10));
    let end = || Page {
        base: 11,
        next: 12,
        through: 12,
        groups: vec![Group {
            position: 12,
            origin: None,
            fingerprint: None,
            upserts: vec![task("new")],
            removed: vec!["t".into()],
        }],
    };
    assert_eq!(s.apply_page(&route(), end()), Err(Error::Stale));
    s.apply_page(&route(), page()).unwrap();
    s.restart();
    assert_eq!(
        s.apply_page(
            &route(),
            Page {
                through: 13,
                ..end()
            }
        ),
        Err(Error::Stale)
    );
    s.apply_page(&route(), end()).unwrap();
    assert_eq!(s.visible().keys().collect::<Vec<_>>(), ["new"]);
    assert_eq!(
        s.requests(),
        [Read::Changes {
            base: 12,
            through: None
        }]
    );
}

#[test]
fn refused_capture_preserves_dependent_draft_and_other_work() {
    let mut s = ready();
    let key = capture("t").key();
    s.stage(capture("t")).unwrap();
    assert_eq!(
        s.stage(Intent {
            after: None,
            ..note()
        }),
        Err(Error::BrokenReference)
    );
    s.stage(note()).unwrap();
    s.stage(capture("other")).unwrap();
    s.attempted(&route(), &key).unwrap();
    s.receipt(&route(), &key, Decision::Conflict).unwrap();
    let (tasks, held) = s.projection();
    assert_eq!(held, [note().key()]);
    assert_eq!(tasks.keys().collect::<Vec<_>>(), ["other"]);
    assert_eq!(s.draft(&note().key()), Some(&note()));
    assert_eq!(s.draft(&key), Some(&capture("t")));
    assert_eq!(
        s.receipt(&route(), &key, Decision::Retry),
        Err(Error::Stale)
    );
}

#[test]
fn replacement_snapshot_holds_attempted_work_until_evidence_arrives() {
    for (position, covered) in [(10, false), (11, true)] {
        let mut s = ready();
        let key = capture("t").key();
        s.stage(capture("t")).unwrap();
        s.stage(capture("unsent")).unwrap();
        s.attempted(&route(), &key).unwrap();
        s.expire(&route()).unwrap();
        assert_eq!(s.apply_page(&route(), page()), Err(Error::Stale));
        assert_eq!(s.snapshot(&route(), 9, vec![]), Err(Error::Stale));
        s.snapshot(
            &route(),
            position,
            if covered { vec![task("t")] } else { vec![] },
        )
        .unwrap();
        assert!(s.visible().contains_key("unsent"));
        assert_eq!(s.progress(&key), Some(&Progress::AwaitingEvidence));
        assert_eq!(s.visible().contains_key("t"), covered);
        s.receipt(&route(), &key, Decision::Accepted(11)).unwrap();
        assert_eq!(s.visible()["t"].next, !covered);
        assert_eq!(s.visible().len(), 2);
    }
}

#[test]
fn only_verified_successor_in_same_scope_can_resolve_stale_epoch() {
    let mut s = ready();
    let key = capture("t").key();
    s.stage(capture("t")).unwrap();
    s.attempted(&route(), &key).unwrap();
    s.stale_epoch(&route()).unwrap();
    assert_eq!(s.requests(), [Read::Successor]);
    let next = Route {
        authority: "linux".into(),
        epoch: 2,
        ..route()
    };
    for bad in [
        route(),
        Route {
            scope: "other".into(),
            ..next.clone()
        },
        Route {
            generation: "g2".into(),
            ..next.clone()
        },
        Route {
            library: "other".into(),
            ..next.clone()
        },
    ] {
        assert_eq!(s.verified_successor(bad), Err(Error::Denied));
    }
    s.verified_successor(next.clone()).unwrap();
    assert_eq!(
        s.receipt(&route(), &key, Decision::Accepted(11)),
        Err(Error::Stale)
    );
    assert_eq!(s.apply_page(&route(), page()), Err(Error::Stale));
    assert!(s.requests().contains(&Read::Verify {
        key: key.clone(),
        fingerprint: capture("t").fingerprint()
    }));
    s.receipt(&next, &key, Decision::Retry).unwrap();
    assert_eq!(s.draft(&key), Some(&capture("t")));
    s.attempted(&next, &key).unwrap();
    s.apply_page(&next, page()).unwrap();
    assert_eq!(
        s.progress(&key),
        Some(&Progress::Resolved(Decision::Accepted(11)))
    );
}

#[test]
fn missing_evidence_and_changed_history_never_authorize_replay() {
    let mut s = ready();
    let key = capture("t").key();
    s.stage(capture("t")).unwrap();
    s.attempted(&route(), &key).unwrap();
    s.unknown(&key).unwrap();
    s.receipt(&route(), &key, Decision::Uncertain).unwrap();
    assert!(s.visible().is_empty());
    assert_eq!(
        s.receipt(&route(), &key, Decision::Retry),
        Err(Error::Stale)
    );
    s.history_replaced(&route()).unwrap();
    s.restart();
    assert_eq!(s.mode(), &Mode::Restore);
    assert!(s.requests().is_empty());
    assert_eq!(s.draft(&key), Some(&capture("t")));
    assert_eq!(s.apply_page(&route(), page()), Err(Error::Stale));
}

#[test]
fn revocation_removes_scope_and_rejects_delayed_replies() {
    let mut s = ready();
    s.apply_page(&route(), page()).unwrap();
    let key = capture("other").key();
    s.stage(capture("other")).unwrap();
    s.attempted(&route(), &key).unwrap();
    s.receipt(&route(), &key, Decision::Denied).unwrap();
    assert!(s.draft(&key).is_none());
    s.expire(&route()).unwrap();
    s.revoke();
    s.restart();
    assert!(s.visible().is_empty());
    assert!(s.requests().is_empty());
    assert_eq!(
        s.snapshot(&route(), 13, vec![task("t")]),
        Err(Error::Denied)
    );
    assert_eq!(s.stage(capture("t")), Err(Error::Denied));
    assert_eq!(
        s.receipt(&route(), &key, Decision::Accepted(12)),
        Err(Error::Denied)
    );
}

#[test]
fn expired_cursor_still_requires_snapshot_after_authority_change() {
    let mut s = ready();
    s.expire(&route()).unwrap();
    s.stale_epoch(&route()).unwrap();
    s.restart();
    let next = Route {
        epoch: 3,
        authority: "other".into(),
        ..route()
    };
    s.verified_successor(next.clone()).unwrap();
    assert_eq!(s.requests(), [Read::Snapshot]);
    assert_eq!(s.apply_page(&next, page()), Err(Error::Stale));
    assert_eq!(s.snapshot(&route(), 14, vec![]), Err(Error::Stale));
    s.snapshot(&next, 14, vec![]).unwrap();
    assert_eq!(s.cursor(), Some(14));
}

#[test]
fn a_terminal_conflict_cannot_be_overwritten_by_an_inconsistent_page() {
    let mut s = ready();
    let key = capture("t").key();
    s.stage(capture("t")).unwrap();
    s.attempted(&route(), &key).unwrap();
    s.receipt(&route(), &key, Decision::Conflict).unwrap();
    assert_eq!(
        s.apply_page(&route(), page()),
        Err(Error::OperationConflict)
    );
    assert_eq!(s.cursor(), Some(10));
    assert!(s.visible().is_empty());
}

#[test]
fn pending_edits_are_quarantined_after_revocation() {
    let mut s = ready();
    s.stage(capture("t")).unwrap();
    s.revoke();
    s.restart();
    assert_eq!(s.draft(&capture("t").key()), None);
    assert!(s.visible().is_empty());
    assert!(s.requests().is_empty());
}

#[test]
fn all_six_event_schedules_preserve_one_capture() {
    let key = capture("t").key();
    for schedule in 0..4096 {
        let mut s = ready();
        s.stage(capture("t")).unwrap();
        s.attempted(&route(), &key).unwrap();
        for i in 0..6 {
            match (schedule >> (2 * i)) & 3 {
                0 => s.restart(),
                1 => s.unknown(&key).unwrap(),
                2 => s.receipt(&route(), &key, Decision::Accepted(11)).unwrap(),
                _ => {
                    let expected = if s.cursor() == Some(11) {
                        Err(Error::Stale)
                    } else {
                        Ok(())
                    };
                    assert_eq!(
                        s.apply_page(&route(), page()),
                        expected,
                        "schedule {schedule}, step {i}"
                    );
                }
            }
            let view = s.visible();
            assert_eq!(view.len(), 1, "schedule {schedule}, step {i}");
            assert_eq!(
                view["t"].next,
                s.cursor() == Some(10),
                "schedule {schedule}, step {i}"
            );
        }
        if s.cursor() == Some(10) {
            s.apply_page(&route(), page()).unwrap();
        }
        assert_eq!(s.visible()["t"], task("t"), "schedule {schedule}");
        assert_eq!(
            s.progress(&key),
            Some(&Progress::Resolved(Decision::Accepted(11)))
        );
    }
}

#[test]
fn dependent_note_saved_during_snapshot_recovery_waits_for_parent_evidence() {
    let mut s = ready();
    let key = capture("t").key();
    s.stage(capture("t")).unwrap();
    s.attempted(&route(), &key).unwrap();
    s.expire(&route()).unwrap();
    s.snapshot(&route(), 11, vec![]).unwrap();
    s.stage(note()).unwrap();
    assert_eq!(s.draft(&note().key()), Some(&note()));
    assert_eq!(s.projection().1, [note().key()]);
    assert!(s.visible().is_empty());
    s.receipt(&route(), &key, Decision::Retry).unwrap();
    assert_eq!(s.visible()["t"].notes.len(), 1);
}
