#![cfg(feature = "agent-host")]

use gtd_core::{
    Access::{Agent, Owner},
    Error,
    agents::{Change::*, Permission::*, Registry},
};

#[test]
fn device_permissions_are_project_bound_and_rechecked_for_existing_sessions() {
    let path = std::env::temp_dir().join(format!("agents-{}", std::process::id()));
    std::fs::File::create(&path).unwrap();
    let owner = Registry::open(&path).unwrap();
    let mut session = Registry::open(&path).unwrap();
    assert_eq!(
        owner.enroll(Agent, "p", "Codex", Edit, |_| panic!()),
        Err(Error::Denied)
    );
    assert_eq!(
        owner.enroll(Owner, "p", "Codex", Edit, |_| Err(
            std::io::ErrorKind::AlreadyExists.into()
        )),
        Err(Error::Denied)
    );
    assert!(owner.clients(Owner).unwrap().is_empty());
    let mut key = String::new();
    owner
        .enroll(Owner, "p", "Codex", Edit, |secret| {
            key.push_str(secret);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        owner.enroll(Owner, "p", "codex", Read, |_| panic!()),
        Err(Error::NameTaken)
    );
    let mut other = String::new();
    owner
        .enroll(Owner, "p", "Reader", Read, |secret| {
            other.push_str(secret);
            Ok(())
        })
        .unwrap();
    assert_eq!(session.permission("q", Some(&key)).unwrap(), Off);
    assert_eq!(session.permission("p", None).unwrap(), Off);
    assert_eq!(session.permission("p", Some("unknown")).unwrap(), Off);
    assert!(matches!(session.clients(Agent), Err(Error::Denied)));
    session
        .invoke("p", Some(&key), true, "append_note", 1000, || Ok(()))
        .unwrap();
    let first = owner.clients(Owner).unwrap().remove(0);
    assert!(first.last_use.unwrap().contains("append_note"));
    let change = |permission| SetPermission {
        id: first.id,
        revision: first.revision,
        permission,
    };
    assert_eq!(owner.apply(Agent, change(Edit)), Err(Error::Denied));
    owner.apply(Owner, change(Read)).unwrap();
    assert_eq!(owner.apply(Owner, change(Edit)), Err(Error::Stale));
    assert_eq!(
        session.invoke("p", Some(&key), true, "append_note", 2000, || panic!(
            "unauthorized write"
        )),
        Err::<(), _>(Error::Denied)
    );
    owner.apply(Owner, SetEnabled(false)).unwrap();
    assert_eq!(session.permission("p", Some(&other)).unwrap(), Off);
    assert_eq!(session.permission("q", None).unwrap(), Off);
    owner.apply(Owner, SetEnabled(true)).unwrap();
    assert_eq!(
        Registry::open(&path)
            .unwrap()
            .permission("p", Some(&key))
            .unwrap(),
        Read
    );
    drop((owner, session));
    std::fs::remove_file(path.with_extension("agents")).unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn invitations_require_owner_consent_within_the_original_window() {
    use gtd_core::{
        CreateProject, Library,
        agents::{LIFETIME_MS, Manage},
    };
    let dir = std::env::temp_dir().join(format!("onboarding-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("main.db");
    let mut db = Library::open(&path).unwrap();
    db.create_project(
        Owner,
        CreateProject {
            id: "p".into(),
            operation_id: "p".into(),
            name: "Project".into(),
            area_id: None,
        },
        0,
    )
    .unwrap();
    assert!(Registry::open_existing(&path).is_err());
    let mut registry = Registry::open(&path).unwrap();
    registry
        .publish_gateway(&db, "https://test.invalid/agents")
        .unwrap();
    let invite = || Manage::Invite {
        project: "p".into(),
        handle: "reader".into(),
        edit: false,
    };
    assert!(registry.manage_agents(&mut db, Agent, invite(), 0).is_err());
    let issue = |db: &mut Library, r: &mut Registry, now| {
        let mut directory = r.manage_agents(db, Owner, invite(), now).unwrap();
        let prompt = directory.invitation_prompt().unwrap();
        assert!(prompt.starts_with("Connect yourself"));
        assert!(prompt.contains("get_access"));
        assert!(prompt.ends_with(directory.ticket.as_deref().unwrap()));
        let check = directory.connection_check().unwrap();
        assert!(check.contains("https://test.invalid/agents/claim"));
        assert!(!check.contains("Tailscale"));
        let value: serde_json::Value =
            serde_json::from_str(directory.ticket.as_deref().unwrap()).unwrap();
        assert!(!check.contains(value["secret"].as_str().unwrap()));
        directory.endpoint = Some("https://device.example.ts.net:8789/agents".into());
        assert!(directory.connection_check().unwrap().contains("Tailscale"));
        directory.endpoint = Some("http://127.0.0.1:8787/agents".into());
        assert!(directory.connection_check().unwrap().contains("tunnel"));
        (
            directory.pending[0].id.clone(),
            value["secret"].as_str().unwrap().to_owned(),
        )
    };
    use gtd_core::agents::EnrollmentState;
    let (id, secret) = issue(&mut db, &mut registry, 0);
    assert_eq!(
        registry.enrollment_status(&db, Owner, &id, 0).unwrap(),
        Some(EnrollmentState::Issued)
    );
    let claim = registry
        .claim_invitation(&db, &secret, LIFETIME_MS - 1)
        .unwrap();
    assert_eq!(
        registry
            .enrollment_status(&db, Owner, &id, LIFETIME_MS - 1)
            .unwrap(),
        Some(EnrollmentState::Claimed)
    );
    assert_eq!(
        registry
            .enrollment_status(&db, Owner, &id, LIFETIME_MS)
            .unwrap(),
        Some(EnrollmentState::Expired)
    );
    assert!(
        registry
            .manage_agents(&mut db, Owner, Manage::List, LIFETIME_MS)
            .unwrap()
            .pending
            .is_empty()
    );
    // An earlier observation still sees the row until a write runs cleanup.
    assert_eq!(
        registry
            .directory(&db, Owner, LIFETIME_MS - 1)
            .unwrap()
            .pending
            .len(),
        1
    );
    assert!(registry.directory(&db, Agent, 0).is_err());
    assert!(
        registry
            .claim_invitation(&db, &secret, LIFETIME_MS - 1)
            .is_err()
    );
    assert!(registry.invited_agent(&db, &claim.token).is_err());
    assert!(
        registry
            .manage_agents(
                &mut db,
                Owner,
                Manage::Approve {
                    id,
                    code: claim.code
                },
                LIFETIME_MS
            )
            .is_err()
    );
    let (id, secret) = issue(&mut db, &mut registry, LIFETIME_MS);
    registry
        .manage_agents(&mut db, Owner, Manage::Cancel(id), LIFETIME_MS)
        .unwrap();
    assert!(
        registry
            .claim_invitation(&db, &secret, LIFETIME_MS)
            .is_err()
    );
    let (id, secret) = issue(&mut db, &mut registry, LIFETIME_MS);
    let claim = registry
        .claim_invitation(&db, &secret, LIFETIME_MS)
        .unwrap();
    let approve = |code: String| Manage::Approve {
        id: id.clone(),
        code,
    };
    assert!(
        registry
            .manage_agents(&mut db, Owner, approve("wrong".into()), LIFETIME_MS)
            .is_err()
    );
    assert!(registry.invited_agent(&db, &claim.token).is_err());
    assert!(
        registry
            .manage_agents(&mut db, Agent, approve(claim.code.clone()), LIFETIME_MS)
            .is_err()
    );
    registry.apply(Owner, SetEnabled(false)).unwrap();
    assert!(
        registry
            .manage_agents(&mut db, Owner, approve(claim.code.clone()), LIFETIME_MS)
            .is_err()
    );
    registry.apply(Owner, SetEnabled(true)).unwrap();
    let mut registry = Registry::open(&path).unwrap();
    let approved = registry
        .manage_agents(&mut db, Owner, approve(claim.code.clone()), LIFETIME_MS)
        .unwrap();
    let request = Registry::open_existing(&path).unwrap();
    assert_eq!(request.invited_agent(&db, &claim.token).unwrap().2, Read);
    assert!(
        registry
            .manage_agents(&mut db, Owner, approve(claim.code), LIFETIME_MS)
            .is_err()
    );
    let mut registry = Registry::open(&path).unwrap();
    assert_eq!(
        registry
            .enrollment_status(&db, Owner, &id, LIFETIME_MS)
            .unwrap(),
        Some(EnrollmentState::Consumed)
    );
    let c = &approved.clients[0];
    let (_, key, _) = request.invited_agent(&db, &claim.token).unwrap();
    assert!(!c.assignment_events);
    assert!(request.assignment_stream(&db, &key).unwrap().is_none());
    let enable = c.assignment_events_offer();
    assert!(
        registry
            .manage_agents(&mut db, Agent, enable.clone(), LIFETIME_MS)
            .is_err()
    );
    let active = registry
        .manage_agents(&mut db, Owner, enable.clone(), LIFETIME_MS)
        .unwrap();
    assert!(
        registry
            .manage_agents(&mut db, Owner, enable, LIFETIME_MS)
            .is_err()
    );
    let c = &active.clients[0];
    assert!(c.assignment_events);
    assert!(
        Registry::open_existing(&path)
            .unwrap()
            .assignment_stream(&db, &key)
            .unwrap()
            .is_some()
    );
    assert!(
        registry
            .manage_agents(&mut db, Agent, Manage::StopAssignmentEvents, LIFETIME_MS)
            .is_err()
    );
    let stopped = registry
        .manage_agents(&mut db, Owner, Manage::StopAssignmentEvents, LIFETIME_MS)
        .unwrap();
    assert!(request.assignment_stream(&db, &key).unwrap().is_none());
    assert!(request.invited_agent(&db, &claim.token).is_ok());
    let c = &stopped.clients[0];
    assert!(!c.assignment_events);
    registry
        .manage_agents(
            &mut db,
            Owner,
            Manage::Revoke {
                id: c.id,
                revision: c.revision,
            },
            LIFETIME_MS,
        )
        .unwrap();
    assert!(request.invited_agent(&db, &claim.token).is_err());
    assert!(request.assignment_stream(&db, &key).unwrap().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn entire_library_needs_explicit_approval_and_includes_unfiled_mentions() {
    use gtd_core::{
        Access::ProjectReader,
        CaptureTask, Library, Location, ProjectEventKind, TaskWrite,
        agents::{LIBRARY_SCOPE, Manage},
    };
    let dir = std::env::temp_dir().join(format!("whole-agent-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("main.db");
    let mut db = Library::open(&path).unwrap();
    let mut registry = Registry::open(&path).unwrap();
    registry
        .publish_gateway(&db, "https://test.invalid/agents")
        .unwrap();
    assert_eq!(registry.permission(LIBRARY_SCOPE, None).unwrap(), Off);
    let empty = Manage::Invite {
        project: String::new(),
        handle: "desk".into(),
        edit: true,
    };
    assert!(registry.manage_agents(&mut db, Owner, empty, 0).is_err());
    let issue = || Manage::InviteLibrary {
        handle: "desk".into(),
        edit: true,
    };
    assert!(registry.manage_agents(&mut db, Agent, issue(), 0).is_err());
    let directory = registry.manage_agents(&mut db, Owner, issue(), 0).unwrap();
    let id = directory.pending[0].id.clone();
    let ticket: serde_json::Value = serde_json::from_str(&directory.ticket.unwrap()).unwrap();
    let claim = registry
        .claim_invitation(&db, ticket["secret"].as_str().unwrap(), 1)
        .unwrap();
    let code = claim.code;
    let ordinary = Manage::Approve {
        id: id.clone(),
        code: code.clone(),
    };
    assert!(registry.manage_agents(&mut db, Owner, ordinary, 2).is_err());
    assert!(registry.invited_agent(&db, &claim.token).is_err());
    registry
        .manage_agents(&mut db, Owner, Manage::ApproveLibrary { id, code }, 3)
        .unwrap();
    let (scope, key, permission) = registry.invited_agent(&db, &claim.token).unwrap();
    assert_eq!(scope, LIBRARY_SCOPE);
    assert_eq!(permission, Edit);
    let capture = || TaskWrite::Capture {
        input: CaptureTask {
            operation_id: "one".into(),
            task_id: "task".into(),
            title: "Ask @desk".into(),
            next: false,
        },
        location: Location::Unfiled,
        reminder: None,
        assignment: None,
    };
    use gtd_core::agents::AgentAccess;
    assert_eq!(
        registry.access(&db, &scope, Some(&key)).unwrap(),
        AgentAccess::MissingIdentity
    );
    assert!(db.write_task(Agent, None, capture(), 4).is_err());
    let new_project = || {
        gtd_core::LibraryWrite::CreateProject(gtd_core::CreateProject {
            id: "board".into(),
            operation_id: "board-create".into(),
            name: "Board".into(),
            area_id: None,
        })
    };
    assert_eq!(
        db.agent_commands(None).manage_project(new_project(), 4),
        Err(Error::Denied)
    );
    assert_eq!(
        db.bind_agent(&registry, &scope, &key).unwrap().as_deref(),
        Some("desk")
    );
    assert_eq!(
        registry.access(&db, &scope, Some(&key)).unwrap(),
        AgentAccess::Edit
    );
    assert_eq!(
        registry.access(&db, "other", Some(&key)).unwrap(),
        AgentAccess::Revoked
    );
    assert_eq!(
        db.agent_commands(Some("board"))
            .manage_project(new_project(), 4),
        Err(Error::Denied)
    );
    db.agent_commands(None)
        .manage_project(new_project(), 4)
        .unwrap();
    let defaults = gtd_core::Management::SetDefaultAssignment {
        target: Location::Project("board".into()),
        expected: None,
        assignment: None,
    };
    assert_eq!(
        db.manage(Agent, "defaults", defaults, 4),
        Err(Error::Denied)
    );
    assert_eq!(db.projects(Owner).unwrap().len(), 1);
    let audit =
        rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let author: String = audit
        .query_row(
            "SELECT handle FROM authors JOIN changes USING(operation_id)
             WHERE operation_id='board-create' AND actor='local-agent'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(author, "desk");
    drop(audit);
    let head = db.project_event_head(ProjectReader(&scope)).unwrap();
    db.write_task(Agent, None, capture(), 5).unwrap();
    let events = db
        .project_events(ProjectReader(&scope), ProjectEventKind::Capture, head)
        .unwrap();
    assert_eq!(events[0].task_id, "task");
    let mentions = db.list_mentions(&scope, true, 0).unwrap();
    assert_eq!(mentions.len(), 1);
    db.acknowledge_mention(&scope, &mentions[0].mention_id)
        .unwrap();
    assert!(db.list_mentions(&scope, true, 0).unwrap().is_empty());
    assert!(db.unseen(Agent).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
