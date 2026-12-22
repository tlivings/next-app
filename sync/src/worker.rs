use super::*;
use gtd_core::replication::{SyncProgress, outbox::Policy};
#[cfg(feature = "host")]
use std::{net::TcpListener, thread};
use std::time::{Duration, Instant};

#[cfg(feature = "host")]
const MAX_CONNECTIONS: usize = 16;
const CHECK: Duration = Duration::from_millis(250);
const POLL: Duration = Duration::from_secs(2);
const MAX_RETRY: Duration = Duration::from_secs(60);
const BUDGET: usize = 64;
pub(crate) const POLICY: Policy = Policy {
    timeout_ms: 10000,
    retry_ms: 500,
    max_delay_ms: 30000,
    max_attempts: 8,
};

#[cfg(feature = "host")]
#[derive(Default)]
struct Session {
    library: Option<Library>,
    version: Option<i64>,
}

#[cfg(feature = "host")]
impl Session {
    fn answer(&mut self, device: &Device, channel: &Channel, request: Request) -> Result<Reply> {
        let peer = channel.peer.as_str();
        match request {
            Request::Push { route, registration } => {
                push::register(device, peer, route, registration)?;
                Ok(Reply::PushSaved)
            }
            Request::Devices { library, action } => {
                let db = device.library()?;
                if !matches!(checked(db.owner_route(peer))?,Some(route) if route.library==library) {
                    return Ok(Reply::Denied);
                }
                Ok(Reply::Devices(device.owner_devices(action, peer)?))
            }
            Request::CodexPoll {
                library,
                epoch,
                after,
            } => {
                let db = device.library()?;
                if !matches!(checked(db.owner_route(peer))?,Some(route) if route.library==library)
                    || checked(db.pairing_library(Owner))? != library
                {
                    return Ok(Reply::Denied);
                }
                Ok(Reply::CodexPoll(device.local_codex(&epoch, after)?))
            }
            Request::Agents { library, action } => {
                let db = device.library()?;
                let Some(route) = checked(db.owner_route(peer))? else {
                    return Ok(Reply::Denied);
                };
                if route.library != library || checked(db.pairing_library(Owner))? != library {
                    return Ok(Reply::Denied);
                }
                Ok(Reply::Agents(device.agent_action(action)))
            }
            Request::Claim { secret, project } => {
                device.claim(peer.into(), secret, project)?;
                Ok(Reply::Pending)
            }
            Request::Grant => {
                if let Some(grant) = device.grant(peer)? {
                    return Ok(Reply::Approved(grant));
                }
                let db = device.library()?;
                if let Some(route) = checked(db.owner_route(peer))? {
                    return Ok(Reply::OwnerGrant(
                        route,
                        checked(db.owner_signing_key(peer))?,
                    ));
                }
                Ok(Reply::Denied)
            }
            Request::Wait | Request::WaitForChange => {
                let (Some(db), Some(version)) = (&self.library, self.version.take()) else {
                    return Ok(Reply::Denied);
                };
                if device.grant(peer)?.is_none() && checked(db.owner_route(peer))?.is_none() {
                    return Ok(Reply::Awake);
                }
                let deadline = Instant::now() + POLL;
                while checked(db.data_version())? == version {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        if matches!(request, Request::WaitForChange) {
                            self.version = Some(version);
                            return Ok(Reply::Quiet);
                        }
                        break;
                    }
                    if channel.readable(CHECK.min(left))? {
                        break;
                    }
                }
                Ok(Reply::Awake)
            }
            Request::Interrupt => Ok(Reply::Interrupted),
            Request::Exchange(d) => {
                if self.library.is_none() {
                    self.library = Some(device.library()?);
                }
                let db = self.library.as_mut().unwrap();
                let route = match device.grant(peer)? {
                    Some(grant) => grant.route,
                    None => match checked(db.owner_route(peer))? {
                        Some(route) => route,
                        None => return Ok(Reply::Answer(Box::new(Response::Revoked))),
                    },
                };
                if route != d.route || d.route.installation != peer {
                    return Ok(Reply::Denied);
                }
                let version = checked(db.data_version())?;
                let response = checked(db.replication_request(peer, &d, now()))?;
                self.version = Some(version);
                Ok(Reply::Answer(Box::new(response)))
            }
        }
    }
}

#[cfg(feature = "host")]
pub fn probe(device: &Device, address: SocketAddr) -> Result<()> {
    let remote = Remote {
        address,
        public: device.state()?.identity.public,
        project: String::new(),
        library: String::new(),
    };
    let mut channel = Channel::connect(&Identity::new()?, &remote)?;
    channel.send(&Request::Grant)?;
    if !matches!(channel.read()?, Reply::Denied) {
        return Err("Unregistered peer received access".into());
    }
    Ok(())
}

#[cfg(feature = "host")]
pub fn serve(device: Device, address: SocketAddr) -> Result<()> {
    listen(device, TcpListener::bind(address)?, || true)
}

#[cfg(feature = "host")]
pub fn listen(
    device: Device,
    listener: TcpListener,
    active: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<()> {
    let identity = device.state()?.identity;
    let active = std::sync::Arc::new(active);
    listener.set_nonblocking(true)?;
    let device = std::sync::Arc::new(device);
    let identity = std::sync::Arc::new(identity);
    println!("Listening on {}", listener.local_addr()?);
    while active() {
        if !wire::readable(&listener, CHECK)? || !active() {
            continue;
        }
        let socket = match listener.accept() {
            Ok((socket, _)) => socket,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        socket.set_nonblocking(false)?;
        if std::sync::Arc::strong_count(&device) > MAX_CONNECTIONS {
            continue;
        }
        let device = device.clone();
        let identity = identity.clone();
        let active = active.clone();
        thread::spawn(move || {
            let Ok(mut channel) = Channel::handshake(socket, &identity, None) else {
                return;
            };
            let mut session = Session::default();
            while let Ok(request) = channel.read() {
                if !active() {
                    break;
                }
                let reply = session
                    .answer(&device, &channel, request)
                    .unwrap_or(Reply::Denied);
                if channel.send(&reply).is_err() {
                    break;
                }
            }
        });
    }
    Ok(())
}

#[derive(Debug)]
pub struct ApprovalRequired;

impl std::fmt::Display for ApprovalRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Approval required")
    }
}

impl std::error::Error for ApprovalRequired {}

fn bootstrap(
    device: &Device,
    channel: &mut Channel,
    host: &Remote,
    mut cancelled: impl FnMut() -> bool,
) -> Result<Library> {
    channel.send(&Request::Grant)?;
    let reply = channel.read()?;
    let route = match &reply {
        Reply::Approved(grant) if !host.project.is_empty() => &grant.route,
        Reply::OwnerGrant(route, _) if host.project.is_empty() => route,
        Reply::Denied => return Err(ApprovalRequired.into()),
        _ => return Err("Unexpected grant".into()),
    };
    if route.installation != device.public_key()? || route.library != host.library {
        return Err("Wrong installation".into());
    }
    if cancelled() {
        return Err("Bootstrap cancelled".into());
    }
    let stage = device.dir.join("bootstrap.db");
    // The worker lock excludes another publisher. A killed bootstrap has no live handles.
    for name in [
        "bootstrap.db-journal",
        "bootstrap.db-wal",
        "bootstrap.db-shm",
        "bootstrap.db",
    ] {
        let path = device.dir.join(name);
        if path.try_exists()? {
            std::fs::remove_file(path)?;
        }
    }
    let result = (|| {
        let mut db = Device::create_at(&stage)?;
        match reply {
            Reply::OwnerGrant(route, key) => {
                checked(db.initialize_owner_replica(Owner, route, &key, POLICY))?;
                let mut pass = checked(db.start_replication_pass())?;
                loop {
                    match checked(pass.run(&mut db, BUDGET, |d| {
                        if cancelled() {
                            return Err(gtd_core::Error::Storage("Bootstrap cancelled".into()));
                        }
                        exchange(channel, d).map_err(|_| gtd_core::Error::Denied)
                    }))? {
                        SyncProgress::More => continue,
                        SyncProgress::Complete(_) => break,
                        _ => return Err("Initial library sync interrupted".into()),
                    }
                }
            }
            Reply::Approved(grant) => {
                checked(db.initialize_paired_project(Owner, grant, &host.project, POLICY))?;
                let snapshot = checked(db.poll_replication())?.ok_or("No snapshot request")?;
                let reply = exchange(channel, &snapshot)?;
                if !matches!(reply, Response::Projects { .. })
                    || !checked(db.receive_replication(&snapshot, reply))?
                {
                    return Err("Initial snapshot was not approved".into());
                }
            }
            _ => return Err("Approval required".into()),
        }
        drop(db);
        if cancelled() {
            return Err("Bootstrap cancelled".into());
        }
        std::fs::hard_link(&stage, &device.db)?;
        device.library()
    })();
    let _ = std::fs::remove_file(stage);
    result
}

fn exchange(channel: &mut Channel, d: &Dispatch) -> Result<Response> {
    channel.send(&Request::Exchange(Box::new(d.clone())))?;
    match channel.read()? {
        Reply::Answer(response) => Ok(*response),
        _ => Err("Access denied or exchange failed".into()),
    }
}

pub enum Wake {
    Timeout,
    Now,
    Stop,
}

fn idle(
    channel: &mut Channel,
    db: &Library,
    version: i64,
    wait: &mut impl FnMut(Duration) -> Wake,
) -> Result<Wake> {
    channel.send(&Request::WaitForChange)?;
    let start = Instant::now();
    let mut interrupt = false;
    while !channel.readable(Duration::ZERO)? && start.elapsed() < POLL + CHECK {
        let delay = if checked(db.data_version())? == version {
            CHECK
        } else {
            Duration::ZERO
        };
        match wait(delay) {
            Wake::Stop => return Ok(Wake::Stop),
            Wake::Timeout if !delay.is_zero() => continue,
            _ => {
                channel.send(&Request::Interrupt)?;
                interrupt = true;
                break;
            }
        }
    }
    let quiet = match channel.read()? {
        Reply::Quiet => true,
        Reply::Awake => false,
        _ => return Err("Unexpected wake response".into()),
    };
    if interrupt && !matches!(channel.read()?, Reply::Interrupted) {
        return Err("Unexpected interrupt response".into());
    }
    if quiet && !interrupt && checked(db.data_version())? == version {
        Ok(Wake::Timeout)
    } else {
        Ok(Wake::Now)
    }
}

#[cfg(feature = "host")]
pub fn run(device: &Device, watch: bool) -> Result<()> {
    drive(
        device,
        watch,
        |online| {
            if !online {
                eprintln!("Sync interrupted. Retrying.");
            }
        },
        |delay| {
            thread::sleep(delay);
            Wake::Timeout
        },
    )
}

pub fn sync_once(
    device: &Device,
    cancelled: impl Fn() -> bool,
) -> Result<gtd_core::replication::SyncReport> {
    let mut completed = None;
    drive_observed(
        device,
        false,
        |event| {
            if let Event::Completed(report) = event {
                completed = Some(report);
            }
        },
        |_| if cancelled() { Wake::Stop } else { Wake::Now },
    )?;
    completed.ok_or_else(|| "Sync pass did not complete".into())
}

#[cfg(feature = "host")]
pub fn drive(
    device: &Device,
    watch: bool,
    mut status: impl FnMut(bool),
    wait: impl FnMut(Duration) -> Wake,
) -> Result<()> {
    drive_observed(
        device,
        watch,
        |event| match event {
            Event::Started => {}
            Event::Completed(_) => status(true),
            Event::Offline => status(false),
        },
        wait,
    )
}

pub enum Event {
    Started,
    Completed(gtd_core::replication::SyncReport),
    Offline,
}

struct Watch {
    retry: Duration,
    hints_after: Instant,
    supported: bool,
}

enum Observation {
    Offline,
    Complete,
    Hint,
    HintFailed,
}

impl Watch {
    fn new(now: Instant) -> Self {
        Self {
            retry: POLL,
            hints_after: now,
            supported: false,
        }
    }

    // A previously working hint channel gets one immediate reconnect.
    fn update(&mut self, observation: Observation, now: Instant) -> Duration {
        match observation {
            Observation::Offline => {
                let delay = self.retry;
                self.retry = (delay * 2).min(MAX_RETRY);
                return delay;
            }
            Observation::Complete => self.retry = POLL,
            Observation::Hint => self.supported = true,
            Observation::HintFailed => {
                if !self.supported {
                    self.hints_after = now + MAX_RETRY;
                }
                self.supported = false;
            }
        }
        if now < self.hints_after {
            POLL
        } else {
            Duration::ZERO
        }
    }
}

#[test]
fn watch_recovers_without_spinning_on_unsupported_hints() {
    let now = Instant::now();
    let mut watch = Watch::new(now);
    assert_eq!(watch.update(Observation::Offline, now), POLL);
    assert_eq!(watch.update(Observation::Offline, now), POLL * 2);
    assert_eq!(watch.update(Observation::Complete, now), Duration::ZERO);
    assert_eq!(watch.update(Observation::Offline, now), POLL);
    watch.update(Observation::Hint, now);
    assert_eq!(watch.update(Observation::HintFailed, now), Duration::ZERO);
    assert_eq!(watch.update(Observation::HintFailed, now), POLL);
    assert_eq!(
        watch.update(Observation::Complete, now + MAX_RETRY),
        Duration::ZERO
    );
}

pub fn drive_observed(
    device: &Device,
    watch: bool,
    mut status: impl FnMut(Event),
    mut wait: impl FnMut(Duration) -> Wake,
) -> Result<()> {
    let _guard = device.lock("worker")?;
    let state = device.state()?;
    let remote = state.remote.ok_or("Join a project first")?;
    let mut db = if device.db.exists() {
        device.library()?
    } else {
        let mut channel = Channel::connect(&state.identity, &remote)?;
        bootstrap(device, &mut channel, &remote, || {
            !watch && matches!(wait(Duration::ZERO), Wake::Stop)
        })?
    };
    let route = checked(db.replication_route())?;
    if route.installation != hex(&state.identity.public)
        || route.library != remote.library
        || (!remote.project.is_empty() && route.scope != remote.project)
        || (remote.project.is_empty() && checked(db.is_paired_project())?)
    {
        return Err("Installation changed".into());
    }
    checked(db.restart_replication())?;
    if !watch {
        checked(db.resume_replication())?;
    }
    let mut version = checked(db.data_version())?;
    let mut pass = checked(db.start_replication_pass())?;
    let mut session = None;
    let mut schedule = Watch::new(Instant::now());
    let mut last = Instant::now();

    status(Event::Started);
    loop {
        checked(db.tick_replication(last.elapsed().as_millis() as u64))?;
        last = Instant::now();
        let connection = match session.take() {
            Some(channel) => Ok(channel),
            None => Channel::connect(&state.identity, &remote),
        };
        let result = connection.and_then(|mut channel| {
            let mut progress = SyncProgress::More;
            for _ in 0..BUDGET {
                progress = checked(pass.step(&mut db, |d| {
                    exchange(&mut channel, d)
                        .map_err(|_| gtd_core::Error::Storage("Connection interrupted".into()))
                }))?;
                if progress != SyncProgress::More {
                    break;
                }
                if matches!(wait(Duration::ZERO), Wake::Stop) {
                    return Ok(None);
                }
            }
            session = Some(channel);
            Ok(Some(progress))
        });
        match result {
            Ok(None) => return Ok(()),
            Ok(Some(SyncProgress::More)) => continue,
            Ok(Some(SyncProgress::Complete(report))) => {
                println!("{report:?}");
                let pending = report.pending > 0;
                status(Event::Completed(report));
                if !watch {
                    return Ok(());
                }
                let mut delay = schedule.update(Observation::Complete, Instant::now());
                while delay.is_zero() {
                    match idle(session.as_mut().unwrap(), &db, version, &mut wait) {
                        Ok(Wake::Stop) => return Ok(()),
                        Ok(wake) => {
                            schedule.update(Observation::Hint, Instant::now());
                            if matches!(wake, Wake::Timeout) && !pending {
                                continue;
                            }
                        }
                        Err(_) => {
                            session = None;
                            delay = schedule.update(Observation::HintFailed, Instant::now());
                        }
                    }
                    break;
                }
                if !delay.is_zero() && matches!(wait(delay), Wake::Stop) {
                    return Ok(());
                }
                version = checked(db.data_version())?;
                pass = checked(db.start_replication_pass())?;
            }
            Ok(Some(SyncProgress::Stopped(reason))) => {
                return Err(format!("Sync stopped: {reason:?}").into());
            }
            other => {
                if !watch {
                    if let Err(error) = other {
                        return Err(error);
                    }
                    return Err(format!("Sync incomplete: {other:?}").into());
                }
                session = None;
                status(Event::Offline);
                let retry = schedule.update(Observation::Offline, Instant::now());
                if matches!(wait(retry), Wake::Stop) {
                    return Ok(());
                }
            }
        }
        status(Event::Started);
    }
}

#[cfg(feature = "host")]
pub fn serve_main(device: Device, address: SocketAddr) -> Result<()> {
    const BATCH: usize = 64;
    const INTERVAL: Duration = Duration::from_secs(15 * 60);
    const RETRY: Duration = Duration::from_secs(15);

    let socket = TcpListener::bind(address)?;
    let mut library = device.library()?;
    checked(library.check_authority())?;
    push::start(device.db.clone());
    thread::spawn(move || {
        loop {
            let delay = match library.run_maintenance(Owner, now(), BATCH) {
                Ok(count) if count < BATCH => INTERVAL,
                Ok(_) => RETRY,
                Err(error) => {
                    eprintln!("Maintenance interrupted: {error:?}");
                    RETRY
                }
            };
            thread::sleep(delay);
        }
    });
    listen(device, socket, || true)
}
