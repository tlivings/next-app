use super::*;
use std::{fs, path::Path};

fn settings(app: App<Preferences>) -> Runtime<Preferences> {
    let mut rt = app.headless_runtime(SETTINGS, Env::default());
    until(&mut rt, |s| !s.loading_replica);
    click(&mut rt, "settings-sync");
    until(&mut rt, |s| !s.loading_replica);
    rt.frame(0.3);
    rt
}

fn press(rt: &mut Runtime<Preferences>, key: &str) {
    click(rt, key);
    until(rt, |s| !s.sync.busy && !s.loading_replica);
    rt.frame(0.3);
}

fn type_in(rt: &mut Runtime<Preferences>, key: &str, value: &str) {
    click(rt, key);
    rt.key(Key::Command('a').into());
    rt.key(Key::Text(value.into()).into());
    rt.frame(0.25);
}

#[test]
fn owner_rename_conflict_can_be_edited_in_settings() {
    let root = std::env::temp_dir().join(id());
    fs::create_dir(&root).unwrap();
    let path = root.join("owner.db");
    let mut a = Library::open(":memory:").unwrap();
    a.capture(
        Owner,
        CaptureTask {
            operation_id: id(),
            task_id: "t".into(),
            title: "Original".into(),
            next: false,
        },
        1,
    )
    .unwrap();
    initialize_owner_copy(&mut a, &path);
    let mut b = Library::open_current(&path).unwrap();
    for (db, title) in [(&mut a, "Remote"), (&mut b, "Draft")] {
        let update = Update {
            operation_id: id(),
            task_id: "t".into(),
            edit: gtd_core::Edit::RenameTask {
                expected: "Original".into(),
                title: title.into(),
            },
        };
        db.write_task(Owner, None, TaskWrite::Update(update), 2)
            .unwrap();
    }
    let mut pass = b.replication_state().unwrap().start_pass();
    pass.run(&mut b, 32, |d| a.replication_request("b", d, 3))
        .unwrap();
    let (_, _, app) = fixture_apps(path);
    let mut rt = settings(app);
    assert!(rt.find("keep-main").is_some());
    press(&mut rt, "edit-merge");
    let (_, expected, input) = rt.state.sync.merge.as_ref().unwrap();
    assert_eq!(expected, "Remote");
    assert_eq!(input.text, "Draft");
    type_in(&mut rt, "merge-title", "Merged");
    press(&mut rt, "apply-title");
    assert!(rt.state.sync.info.conflicts.is_empty());
    sync_pass(&mut a, &mut b, 4);
    assert_eq!(a.detail(Owner, "t").unwrap().unwrap().title, "Merged");
    assert_eq!(b.detail(Owner, "t").unwrap().unwrap().title, "Merged");
    drop(rt);
    drop(b);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn desktop_invites_approves_and_revokes_a_single_project() {
    let root = std::env::temp_dir().join(id());
    fs::create_dir(&root).unwrap();
    let path = root.join("main.db");
    let mut authority = project_stores(&path, false);
    let (_, _, app) = fixture_apps(path.clone());
    let mut rt = settings(app);
    press(&mut rt, "show-project");
    type_in(&mut rt, "sync-address", "127.0.0.1:0");
    press(&mut rt, "invite-kitchen");
    let ticket = rt
        .state
        .sync
        .info
        .invitation
        .clone()
        .expect(&rt.state.sync.message);
    assert!(rt.find("copy-invite").is_some());
    assert!(rt.find("invitation-qr").is_some());
    let replica = gtd_sync::Device::open(root.join("other.db")).unwrap();
    replica.join(ticket.as_bytes(), "kitchen").unwrap();
    press(&mut rt, "refresh-sync");
    let peer = replica.public_key().unwrap();
    assert_eq!(rt.state.sync.info.pending.as_ref().unwrap().0, peer);
    assert!(gtd_sync::worker::run(&replica, false).is_err());
    type_in(&mut rt, "sync-agent", "boxbot");
    press(&mut rt, "approve-peer");
    gtd_sync::worker::run(&replica, false).unwrap();
    assert!(
        replica
            .library()
            .unwrap()
            .participants(Owner)
            .unwrap()
            .iter()
            .any(|p| p.agent && p.handle == "boxbot")
    );
    assert!(
        replica
            .manage_agents(gtd_core::agents::Manage::List)
            .is_err()
    );
    assert!(replica.devices(gtd_sync::DeviceAction::List).is_err());
    let mut stopped = false;
    gtd_sync::worker::drive_observed(
        &replica,
        true,
        |event| assert!(matches!(event, gtd_sync::worker::Event::Started)),
        |delay| {
            assert!(delay.is_zero());
            stopped = true;
            gtd_sync::worker::Wake::Stop
        },
    )
    .unwrap();
    assert!(stopped);
    // Stay quiet through a keepalive, then wake in each direction without a manual pass.
    use gtd_sync::worker::{Event, Wake};
    let mut local = replica.library().unwrap();
    let passes = std::cell::Cell::new(0);
    let start = Instant::now();
    let mut stage = 0;
    gtd_sync::worker::drive_observed(
        &replica,
        true,
        |event| match event {
            Event::Completed(_) => passes.set(passes.get() + 1),
            Event::Offline => panic!("unexpected disconnect"),
            Event::Started => {}
        },
        |delay| {
            assert!(start.elapsed() < Duration::from_secs(12));
            if delay.is_zero() {
                return Wake::Timeout;
            }
            match stage {
                0 if start.elapsed() > Duration::from_millis(2500) => {
                    assert_eq!(passes.get(), 1);
                    authority
                        .capture_in(
                            Owner,
                            CaptureTask {
                                operation_id: id(),
                                task_id: "remote".into(),
                                title: "Remote".into(),
                                next: false,
                            },
                            Location::Project("kitchen".into()),
                            5,
                        )
                        .unwrap();
                    stage = 1;
                }
                1 if local.detail(Owner, "remote").unwrap().is_some() => {
                    local
                        .execute(
                            Owner,
                            TaskWrite::Update(Update {
                                operation_id: id(),
                                task_id: "remote".into(),
                                edit: gtd_core::Edit::SetNext(true),
                            })
                            .into(),
                            6,
                        )
                        .unwrap();
                    stage = 2;
                }
                2 if authority.detail(Owner, "remote").unwrap().unwrap().next => {
                    stage = 3;
                    return Wake::Stop;
                }
                _ => {}
            }
            std::thread::sleep(delay);
            Wake::Timeout
        },
    )
    .unwrap();
    assert_eq!(stage, 3);
    press(&mut rt, "toggle-host");
    assert!(rt.state.sync.info.paused);
    assert!(gtd_sync::worker::run(&replica, false).is_err());
    press(&mut rt, "toggle-host");
    gtd_sync::worker::run(&replica, false).unwrap();
    let revoke = format!("revoke-{peer}");
    press(&mut rt, &revoke);
    assert_eq!(rt.state.sync.info.peers.len(), 1);
    press(&mut rt, &revoke);
    assert!(rt.state.sync.info.peers.is_empty());
    assert!(gtd_sync::worker::run(&replica, false).is_err());
    assert!(
        replica
            .library()
            .unwrap()
            .projects(Owner)
            .unwrap()
            .is_empty()
    );
}

fn signal(root: &Path, name: &str) {
    fs::write(root.join(name), []).unwrap();
}

#[test]
#[ignore = "Run with python3 ios/replication.py"]
fn iphone_seed() {
    use gtd_core::{Interactive, LibraryWrite};
    let root = PathBuf::from(std::env::var_os("GTD_TRIAL_DIR").unwrap());
    let mut db = gtd_sync::Device::open(root.join("main.db"))
        .unwrap()
        .create()
        .unwrap();
    for project in ["kitchen", "other"] {
        db.execute(
            Owner,
            LibraryWrite::CreateProject(gtd_core::CreateProject {
                operation_id: id(),
                id: project.into(),
                name: project.into(),
                area_id: None,
            }),
            now_ms(),
        )
        .unwrap();
    }
    db.execute(
        Owner,
        gtd_core::TaskWrite::Append(gtd_core::AppendNote {
            operation_id: id(),
            note_id: "private".into(),
            task_id: None,
            body: "Personal".into(),
            sources: vec![],
        })
        .into(),
        now_ms(),
    )
    .unwrap();
}

#[test]
#[ignore = "Run with python3 ios/replication.py"]
fn iphone_invitation() {
    let root = PathBuf::from(std::env::var_os("GTD_TRIAL_DIR").unwrap());
    let render = |pixels: rune::Pixels| {
        let (width, height) = pixels.size();
        assert_eq!(width, height);
        assert!(width > 100);
        fs::write(root.join("qr.rgba"), pixels.rgba()).unwrap();
        signal(&root, "rendered");
    };
    if let Ok(ticket) = fs::read_to_string(root.join("project-ticket")) {
        render(crate::views::invitation_pixels(&ticket).unwrap());
        return;
    }
    let path = root.join("mac.db");
    let mac = gtd_sync::Device::open(path.clone()).unwrap();
    let remote = mac.state().unwrap().remote.unwrap();
    let (_, _, app) = fixture_apps(path);
    let mut rt = app.headless_runtime(SETTINGS, Env::new(true, 2.0));
    until(&mut rt, |s| !s.loading_replica);
    press(&mut rt, "settings-sync");
    press(&mut rt, "add-owner");
    let ticket = rt
        .state
        .sync
        .devices
        .invitation
        .as_deref()
        .expect(&rt.state.sync.message);
    let host = gtd_sync::Device::invitation(ticket.as_bytes()).unwrap();
    assert_eq!(host.address, remote.address);
    assert_eq!(host.public, remote.public);
    assert_eq!(host.library, remote.library);
    assert!(host.project.is_empty());
    assert!(rt.find("invitation-qr").is_some());
    render(rt.capture_subtree_pixels("invitation-qr").unwrap());
    wait(&root, "phone-code");
    press(&mut rt, "refresh-devices");
    let peer = rt.state.sync.devices.pending.clone().unwrap();
    assert_eq!(
        gtd_sync::pairing_code(&peer),
        fs::read_to_string(root.join("phone-code")).unwrap()
    );
    press(&mut rt, "approve-owner");
    assert!(rt.state.sync.devices.peers.contains(&peer));
    assert!(rt.find("invitation-qr").is_none());
}

fn wait(root: &Path, name: &str) {
    let start = Instant::now();
    while !root.join(name).exists() {
        assert!(
            start.elapsed() < Duration::from_secs(40),
            "waiting for {name}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[ignore = "Run with python3 desktop/sync_trial.py"]
fn desktop_live_replica() {
    let root = PathBuf::from(std::env::var_os("GTD_TRIAL_DIR").unwrap());
    let base = root.join("original.db");
    let (_, _, app) = desktop_apps(base.clone());
    let mut rt = settings(app);
    press(&mut rt, "join-toggle");
    type_in(
        &mut rt,
        "sync-ticket",
        &fs::read_to_string(root.join("invite")).unwrap(),
    );
    press(&mut rt, "claim-invite");
    let peer = rt
        .state
        .sync
        .info
        .waiting
        .as_ref()
        .expect(&rt.state.sync.message);
    fs::write(root.join("key"), peer).unwrap();
    wait(&root, "approved");
    press(&mut rt, "finish-pair");
    let path = gtd::selected_path(base.clone());
    assert_ne!(path, base, "{}", rt.state.sync.message);
    assert!(
        Library::open_current(&base)
            .unwrap()
            .rows(Owner, List::All)
            .unwrap()
            .is_empty()
    );
    drop(rt);
    signal(&root, "ready");
    wait(&root, "offline");
    let (home, _panel, app) = desktop_apps(path);
    let mut list = home.headless_runtime(SIZE, Env::default());
    let mut rt = settings(app);
    until(&mut list, |s| {
        s.replica().is_some() && !s.data.tasks.is_empty()
    });
    use sync::Connection;
    until(&mut list, |s| {
        s.connection
            .health
            .as_ref()
            .is_some_and(|h| h.connection == Connection::Offline)
    });
    until(&mut rt, |s| {
        s.sync
            .health
            .as_ref()
            .is_some_and(|h| h.connection == Connection::Offline)
    });
    assert!(list.find("sync-indicator").is_some());
    assert!(rt.find("main-device").is_some());
    assert!(rt.find("last-sync").is_some());
    let last = rt.state.sync.health.as_ref().unwrap().last.clone();
    assert!(last.is_some());
    assert_eq!(list.state.connection.health.as_ref().unwrap().last, last);
    assert!(list.find("sync-now").is_some());
    for (round, local) in ["Local draft", "Discard"].iter().enumerate() {
        if round == 1 {
            wait(&root, "offline2");
            let last = list.state.connection.health.as_ref().unwrap().last.clone();
            until(&mut list, |s| {
                s.connection.health.as_ref().unwrap().connection == Connection::Offline
            });
            assert_eq!(list.state.connection.health.as_ref().unwrap().last, last);
        }
        list.frame(0.3);
        click(&mut list, "task-door");
        click(&mut list, "rename");
        list.key(Key::Text((*local).into()).into());
        list.frame(0.1);
        click(&mut list, "confirm");
        until(&mut list, |s| {
            !s.pending && s.data.tasks.iter().any(|t| t.title == *local)
        });
        signal(&root, &format!("edited{round}"));
        wait(&root, &format!("online{round}"));
        if round == 1 {
            click(&mut list, "sync-now");
        }
        let start = Instant::now();
        while rt.state.sync.info.conflicts.is_empty() {
            assert!(
                start.elapsed() < Duration::from_secs(35),
                "{} {}",
                rt.state.sync.health.as_ref().unwrap().connection.label(),
                rt.state.sync.message
            );
            std::thread::sleep(Duration::from_millis(100));
            rt.frame(0.1);
        }
        rt.frame(0.3);
        assert_eq!(
            rt.state.sync.health.as_ref().unwrap().connection,
            Connection::Connected
        );
        until(&mut list, |s| {
            s.connection.health.as_ref().unwrap().connection == Connection::Connected
        });
        let conflict = &rt.state.sync.info.conflicts[0];
        assert_eq!(conflict.proposed_title(), Some(*local));
        assert_eq!(conflict.current_title.as_deref(), Some("Remote"));
        if round == 0 {
            press(&mut rt, "edit-merge");
            type_in(&mut rt, "merge-title", "Merged");
            press(&mut rt, "apply-title");
        } else {
            press(&mut rt, "keep-main");
        }
        assert!(
            rt.state.sync.info.conflicts.is_empty(),
            "{}",
            rt.state.sync.message
        );
        let title = if round == 0 { "Merged" } else { "Remote" };
        until(&mut list, |s| s.data.tasks.iter().any(|t| t.title == title));
        signal(&root, &format!("resolved{round}"));
    }
    wait(&root, "revoked");
    until(&mut list, |s| {
        s.replica().is_none() && s.data.tasks.is_empty()
    });
    assert_eq!(
        list.state.connection.health.as_ref().unwrap().connection,
        Connection::Stopped
    );
    press(&mut rt, "original-library");
    assert_eq!(gtd::selected_path(base.clone()), base);
}

#[test]
fn saved_listener_reopens_only_while_hosting_is_enabled() {
    let path = std::env::temp_dir().join(id());
    let _db = project_stores(&path, false);
    let device = gtd_sync::Device::open(path.clone()).unwrap();
    let address = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    device.set_listener(address, false).unwrap();
    let (_, _, app) = desktop_apps(path);
    let mut rt = settings(app);
    assert!(std::net::TcpStream::connect(address).is_ok());
    press(&mut rt, "toggle-host");
    assert!(device.state().unwrap().paused);
    assert!(std::net::TcpStream::connect(address).is_err());
}

fn onboarding_fixture(path: &Path) {
    assert!(!path.exists());
    let mut db = Library::open(path).unwrap();
    let now = now_ms();
    db.append(
        Owner,
        gtd_core::AppendNote {
            operation_id: id(),
            note_id: "personal".into(),
            body: "Confidential standalone note".into(),
            task_id: None,
            sources: vec![],
        },
        now,
    )
    .unwrap();
    for (project, title, task, body) in [
        (
            "kitchen",
            "Kitchen remodel",
            "quote",
            "I promised Sam I would email the revised window measurements by Friday.",
        ),
        (
            "other",
            "Private",
            "hidden",
            "I promised not to share the confidential estimate.",
        ),
    ] {
        db.create_project(
            Owner,
            gtd_core::CreateProject {
                operation_id: id(),
                id: project.into(),
                name: title.into(),
                area_id: None,
            },
            now,
        )
        .unwrap();
        db.capture_with_reminder(
            Owner,
            CaptureTask {
                operation_id: id(),
                task_id: task.into(),
                title: "Follow up".into(),
                next: false,
            },
            Location::Project(project.into()),
            Some(gtd_core::Reminder::At(now + 86_400_000)),
            now,
        )
        .unwrap();
        db.append_in_project(
            gtd_core::Access::Agent,
            project,
            gtd_core::AppendNote {
                operation_id: id(),
                note_id: format!("{task}-promise"),
                task_id: Some(task.into()),
                body: body.into(),
                sources: vec![],
            },
            now,
        )
        .unwrap();
    }
}

fn agent_press(rt: &mut Runtime<Preferences>, key: &str) {
    click(rt, key);
    until(rt, |s| !s.onboarding.busy());
    rt.frame(0.3);
    assert!(
        rt.state.onboarding.directory.is_some(),
        "{key} failed: {}",
        rt.state.onboarding.message
    );
}

fn invite_agent(rt: &mut Runtime<Preferences>, name: &str, edit: bool) -> String {
    type_in(rt, "agent-handle", name);
    agent_press(
        rt,
        if name.starts_with("whole") {
            "agent-library"
        } else {
            "agent-project-kitchen"
        },
    );
    if edit {
        agent_press(rt, "agent-edit");
    }
    agent_press(rt, "invite-agent");
    agent_press(rt, "copy-agent");
    rt.state
        .onboarding
        .directory
        .as_ref()
        .unwrap()
        .ticket
        .clone()
        .unwrap()
}

#[test]
fn invite_requires_claim_and_matching_code() {
    use gtd_core::agents::Registry;
    let root = std::env::temp_dir().join(id());
    fs::create_dir(&root).unwrap();
    let path = root.join("test.db");
    onboarding_fixture(&path);
    let db = Library::open_current(&path).unwrap();
    let registry = Registry::open(&path).unwrap();
    registry
        .publish_gateway(&db, "https://example.test/agents")
        .unwrap();
    let (_, _, app) = fixture_apps(path);
    let mut rt = app.headless_runtime(SETTINGS, Env::default());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.frame(0.);
    agent_press(&mut rt, "settings-agents");
    agent_press(&mut rt, "agent-check");
    assert!(
        clipboard
            .text()
            .unwrap()
            .contains("https://example.test/agents/claim")
    );
    assert!(
        rt.state
            .onboarding
            .directory
            .as_ref()
            .unwrap()
            .pending
            .is_empty()
    );
    type_in(&mut rt, "agent-handle", "reader");
    agent_press(&mut rt, "agent-project-kitchen");
    agent_press(&mut rt, "invite-agent");
    let directory = rt.state.onboarding.directory.as_ref().unwrap();
    let ticket = directory.ticket.clone().unwrap();
    let prompt = clipboard.text().unwrap();
    assert!(prompt.starts_with("Connect yourself"));
    assert!(prompt.ends_with(&ticket));
    agent_press(&mut rt, "copy-agent");
    assert!(clipboard.text().unwrap().as_str() == prompt.as_str());
    agent_press(&mut rt, "copy-agent-data");
    assert!(clipboard.text().unwrap().as_str() == ticket);
    assert!(rt.find("approve-agent").is_none());
    agent_press(&mut rt, "cancel-reader");
    assert!(
        rt.state
            .onboarding
            .directory
            .as_ref()
            .unwrap()
            .pending
            .is_empty()
    );
    let ticket = invite_agent(&mut rt, "codex", false);
    let secret = ticket
        .split_once("\"secret\"")
        .unwrap()
        .1
        .split('"')
        .nth(1)
        .unwrap();
    let claim = registry.claim_invitation(&db, secret, now_ms()).unwrap();
    agent_press(&mut rt, "agents-reload");
    type_in(&mut rt, "agent-code", &claim.code);
    agent_press(&mut rt, "approve-agent");
    let client = &rt.state.onboarding.directory.as_ref().unwrap().clients[0];
    let events = format!("assignment-events-{}", client.id);
    let wake = format!("codex-notifications-{}", client.id);
    assert!(rt.find(&wake).is_none());
    agent_press(&mut rt, &events);
    let opted_in = |rt: &Runtime<Preferences>| {
        rt.state.onboarding.directory.as_ref().unwrap().clients[0].codex_notifications
    };
    assert!(!opted_in(&rt));
    agent_press(&mut rt, &wake);
    assert!(opted_in(&rt));
    agent_press(&mut rt, &wake);
    assert!(!opted_in(&rt));
    agent_press(&mut rt, &wake);
    agent_press(&mut rt, "stop-all-assignment-events");
    assert!(!opted_in(&rt));
    agent_press(&mut rt, &events);
    assert!(!opted_in(&rt));
    agent_press(&mut rt, &events);
    assert!(rt.find("stop-all-assignment-events").is_none());
    assert!(!rt.state.onboarding.directory.as_ref().unwrap().clients[0].assignment_events);
    assert!(registry.invited_agent(&db, &claim.token).is_ok());
}

#[test]
#[ignore = "Run with python3 desktop/agent_trial.py"]
fn desktop_live_onboarding() {
    let root = PathBuf::from(std::env::var_os("GTD_TRIAL_DIR").unwrap());
    let path = root.join("mac.db");
    onboarding_fixture(&path);
    signal(&root, "seeded");
    wait(&root, "ready");
    let (_, _, app) = fixture_apps(path.clone());
    let mut rt = app.headless_runtime(SETTINGS, Env::default());
    rt.frame(0.);
    agent_press(&mut rt, "settings-agents");
    for (name, edit) in [
        ("reader", false),
        ("writer", true),
        ("whole-reader", false),
        ("whole-writer", true),
    ] {
        let ticket = invite_agent(&mut rt, name, edit);
        fs::write(root.join(format!("{name}.json")), ticket).unwrap();
        signal(&root, &format!("{name}-invited"));
        wait(&root, &format!("{name}-claimed"));
        agent_press(&mut rt, "agents-reload");
        assert!(rt.find("agent-code").is_some());
        type_in(
            &mut rt,
            "agent-code",
            &fs::read_to_string(root.join("code")).unwrap(),
        );
        agent_press(&mut rt, "approve-agent");
        let client = &rt.state.onboarding.directory.as_ref().unwrap().clients[0];
        assert_eq!(client.name, name);
        assert_eq!(client.project.is_empty(), name.starts_with("whole"));
        let revoke = format!("revoke-agent-{}", client.id);
        signal(&root, &format!("{name}-approved"));
        wait(&root, &format!("{name}-tested"));
        if edit {
            until(&mut rt, |_| {
                Library::open_current(&path)
                    .unwrap()
                    .task_notes(
                        Owner,
                        if name == "whole-writer" {
                            "hidden"
                        } else {
                            "quote"
                        },
                    )
                    .unwrap()
                    .iter()
                    .any(|n| n.author_handle.as_deref() == Some(name))
            });
        }
        agent_press(&mut rt, &revoke);
        agent_press(&mut rt, &revoke);
        assert!(
            rt.state
                .onboarding
                .directory
                .as_ref()
                .unwrap()
                .clients
                .is_empty()
        );
        signal(&root, &format!("{name}-revoked"));
    }
    let remote = fs::metadata(root.join("remote")).is_ok();
    if remote {
        click(&mut rt, "settings-sync");
        until(&mut rt, |s| !s.loading_replica);
        rt.frame(0.3);
        add_second_device(&root, &mut rt);
    }
}

fn add_second_device(root: &Path, rt: &mut Runtime<Preferences>) {
    press(rt, "add-owner");
    let ticket = rt
        .state
        .sync
        .devices
        .invitation
        .clone()
        .expect(&rt.state.sync.message);
    press(rt, "copy-owner");
    let base = root.join("second.db");
    let _original = Library::open(&base).unwrap();
    let (_, _, app) = fixture_apps(base.clone());
    let mut second = settings(app);
    press(&mut second, "join-toggle");
    type_in(&mut second, "sync-ticket", &ticket);
    press(&mut second, "claim-invite");
    let peer = second
        .state
        .sync
        .info
        .waiting
        .clone()
        .expect(&second.state.sync.message);
    press(rt, "refresh-devices");
    assert_eq!(rt.state.sync.devices.pending.as_ref(), Some(&peer));
    let replay = gtd_sync::Device::open(root.join("replay.db")).unwrap();
    assert!(replay.join(ticket.as_bytes(), "").is_err());
    let device = gtd_sync::Device::open(gtd::joined_path(&base)).unwrap();
    assert!(
        device
            .manage_agents(gtd_core::agents::Manage::List)
            .is_err()
    );
    assert!(gtd_sync::worker::run(&device, false).is_err());
    assert_eq!(
        device.join_state().unwrap(),
        gtd_sync::JoinState::AwaitingApproval
    );
    assert!(crate::sync::select_joined(&base).is_err());
    assert_eq!(gtd::selected_path(base.clone()), base);
    press(rt, "approve-owner");
    // Stop after the initial snapshot, before selecting the new library.
    gtd_sync::worker::run(&device, false).unwrap();
    let device = gtd_sync::Device::open(gtd::joined_path(&base)).unwrap();
    assert_eq!(device.join_state().unwrap(), gtd_sync::JoinState::Ready);
    assert_eq!(gtd::selected_path(base.clone()), base);
    press(&mut second, "refresh-sync");
    press(&mut second, "select-joined");
    assert_eq!(
        gtd::selected_path(base.clone()),
        device.db,
        "{}",
        second.state.sync.message
    );
    assert!(second.find("restart-joined").is_some());
    let mut db = device.library().unwrap();
    assert_eq!(db.projects(Owner).unwrap().len(), 2);
    db.write_task(
        Owner,
        None,
        TaskWrite::Append(gtd_core::AppendNote {
            operation_id: id(),
            note_id: "from-second".into(),
            body: "Second device".into(),
            task_id: Some("quote".into()),
            sources: vec![],
        }),
        now_ms(),
    )
    .unwrap();
    gtd_sync::worker::run(&device, false).unwrap();
    until(rt, |_| {
        Library::open_current(root.join("mac.db"))
            .unwrap()
            .task_notes(Owner, "quote")
            .unwrap()
            .iter()
            .any(|n| n.id == "from-second")
    });
    let (home, _capture, _preferences) = fixture_apps(device.db.clone());
    let mut sidebar = home.headless_runtime(SIZE, Env::default());
    until(&mut sidebar, |s| {
        s.connection
            .health
            .as_ref()
            .is_some_and(|h| h.badge == sync::Badge::Synced)
    });
    assert!(sidebar.find("synced").is_some());
    let key = format!("remove-owner-{peer}");
    press(rt, &key);
    press(rt, &key);
    assert!(
        device
            .manage_agents(gtd_core::agents::Manage::List)
            .is_err()
    );
    until(&mut sidebar, |s| {
        s.connection
            .health
            .as_ref()
            .is_some_and(|h| h.connection == sync::Connection::Stopped)
    });
    assert!(sidebar.find("sync-failed").is_some());
    assert!(sidebar.find("sync-now").is_none());
    assert!(gtd_sync::worker::run(&device, false).is_err());
    assert!(db.projects(Owner).unwrap().is_empty());
}

#[test]
fn second_owner_device_can_join_sync_and_be_removed() {
    let root = std::env::temp_dir().join(id());
    fs::create_dir(&root).unwrap();
    let path = root.join("mac.db");
    onboarding_fixture(&path);
    let (_, _, app) = fixture_apps(path);
    let mut rt = settings(app);
    rt.state.sync.address = rune::TextEdit::new("127.0.0.1:0");
    add_second_device(&root, &mut rt);
}
