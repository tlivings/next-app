use super::*;
use gtd_core::replication::{Conflict, Key as EditKey, Resolution};
use gtd_sync::{Device, checked, worker};
use std::{
    net::{SocketAddr, TcpListener},
    path::Path,
    thread,
};

use std::sync::mpsc::{SyncSender, TrySendError};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Connection {
    Connecting,
    Connected,
    Offline,
    Stopped,
}

impl Connection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting…",
            Self::Connected => "Connected",
            Self::Offline => "Offline · retrying",
            Self::Stopped => "Sync stopped",
        }
    }
}

pub use gtd_core::replication::SyncHealth as Badge;

#[derive(Clone, PartialEq, Debug)]
pub struct Health {
    pub main: String,
    pub address: SocketAddr,
    pub connection: Connection,
    pub badge: Badge,
    pub last: Option<String>,
}

struct Monitor {
    health: Health,
    file: std::path::PathBuf,
    minute: Option<i64>,
}

impl Monitor {
    fn load(device: &Device, remote: &gtd_sync::Remote, db: &Library) -> Self {
        let key: String = remote.public.iter().map(|b| format!("{b:02x}")).collect();
        let file = device.dir.join(format!("last-sync-{key}"));
        let minute = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| s.parse().ok());
        let main = std::fs::read_to_string(device.dir.join(format!("name-{key}")))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| remote.address.ip().to_string());
        Self {
            file,
            minute,
            health: Health {
                main,
                address: remote.address,
                connection: Connection::Connecting,
                badge: Badge::NotSynced,
                last: minute.and_then(|ms| db.local_minute(ms).ok()),
            },
        }
    }

    fn completed_pass(&mut self, db: &Library, now: i64) {
        const MINUTE: i64 = 60_000;
        let minute = now - now % MINUTE;
        if self.minute == Some(minute) {
            return;
        }
        self.minute = Some(minute);
        self.health.last = db.local_minute(minute).ok();
        let tmp = self.file.with_extension("tmp");
        if let Err(e) =
            std::fs::write(&tmp, minute.to_string()).and_then(|_| std::fs::rename(tmp, &self.file))
        {
            eprintln!("Could not save last sync time: {e}");
        }
    }

    fn publish(
        &mut self,
        connection: Connection,
        badge: Badge,
        home: &AppHandle<Home>,
        settings: &AppHandle<Preferences>,
    ) {
        self.health.connection = connection;
        self.health.badge = badge;
        let health = self.health.clone();
        home.update(move |s, _| {
            if let Some(request) = s.sync_changed(health) {
                let _ = s.worker.send(request);
            }
        });
        let health = self.health.clone();
        settings.update(move |s, _| {
            s.sync.health = Some(health);
            if s.scope == preferences::Scope::Sync || connection == Connection::Stopped {
                s.refresh_replica();
            }
        });
    }
}

#[derive(Default)]
pub struct Session {
    pub pairing: Option<PairedLibrary>,
    pub health: Option<Health>,
    pub started: Option<i64>,
}

pub struct PairedLibrary {
    pub installation_id: String,
    pub authority_id: String,
    pub requests: SyncSender<SyncNow>,
}

#[derive(Debug, PartialEq)]
pub struct SyncNow;

impl Home {
    fn sync_changed(&mut self, health: Health) -> Option<Request> {
        if health.connection == Connection::Stopped {
            self.connection.pairing = None;
        }
        let refresh = health.connection == Connection::Connected;
        self.connection.started = None;
        self.connection.health = Some(health);
        refresh.then_some(Request::SyncRefresh)
    }

    pub fn replica(&self) -> Option<&PairedLibrary> {
        self.connection
            .pairing
            .as_ref()
            .filter(|route| route.installation_id != route.authority_id)
    }

    pub fn sync_now(&mut self) {
        let Some(replica) = self.replica() else {
            return;
        };
        if let Err(TrySendError::Disconnected(_)) = replica.requests.try_send(SyncNow) {
            self.connection.pairing = None;
            self.connection.started = None;
            if let Some(h) = &mut self.connection.health {
                h.connection = Connection::Stopped;
                h.badge = Badge::Failed;
            }
            self.status = Some("Sync unavailable. Try again later.");
        }
    }
}

pub enum Action {
    Devices(gtd_sync::DeviceAction),
    AddDevice(String),
    Invite(String, String),
    Hosting(SocketAddr, bool),
    Approve(String, String),
    Revoke(String),
    Join(String),
    Finish,
    Select(bool),
    Resolve(EditKey, Resolution),
}

#[derive(Default)]
pub struct Details {
    pub whole: bool,
    pub joining_whole: bool,
    pub projects: Vec<(String, String)>,
    pub peers: Vec<(String, String)>,
    pub pending: Option<(String, String)>,
    pub invitation: Option<String>,
    pub listening: Option<SocketAddr>,
    pub paused: bool,
    pub joined: bool,
    pub selected: bool,
    pub waiting: Option<String>,
    pub conflicts: Vec<Conflict>,
}

pub struct Panel {
    pub devices: gtd_sync::Devices,
    pub info: Details,
    pub address: TextEdit,
    pub ticket: TextEdit,
    pub agent: TextEdit,
    pub merge: Option<(EditKey, String, TextEdit)>,
    pub message: String,
    pub health: Option<Health>,
    pub busy: bool,
    pub joining: bool,
    pub sharing: bool,
    pub confirm: Option<String>,
}

impl Panel {
    fn received_devices(&mut self, result: Result<gtd_sync::Devices, String>) {
        self.busy = false;
        self.confirm = None;
        match result {
            Ok(devices) => {
                self.devices = devices;
                self.message.clear();
            }
            Err(message) => self.message = message,
        }
    }

    fn completed(&mut self, ok: bool, message: String) {
        self.busy = false;
        self.message = message;
        if ok {
            self.ticket = TextEdit::new("");
            self.agent = TextEdit::new("");
            self.merge = None;
            self.confirm = None;
            self.joining = false;
        }
    }
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            devices: Default::default(),
            info: Details::default(),
            address: TextEdit::new(""),
            ticket: TextEdit::new(""),
            agent: TextEdit::new(""),
            merge: None,
            message: String::new(),
            health: None,
            busy: false,
            joining: false,
            sharing: false,
            confirm: None,
        }
    }
}

pub fn details(
    path: &Path,
    db: &impl gtd_core::Queries,
    installation: &gtd_core::replication::InstallationStatus,
) -> gtd_sync::Result<Details> {
    let mut info = Details::default();
    if let Some(status) = &installation.replica {
        if matches!(status,gtd_core::replication::ReplicaStatus::Ready(report) if report.conflicts>0)
        {
            info.conflicts = checked(db.replication_conflicts(Owner))?;
        }
        info.whole =
            installation.role.replica_scope() == Some(gtd_core::replication::ReplicaScope::Owner);
        info.selected = path.file_name().is_some_and(|n| n == "joined.db")
            && path.with_extension("selected").is_file();
        return Ok(info);
    }
    info.projects = checked(db.projects(Owner))?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    if !Device::directory(path).join("state").exists() {
        return Ok(info);
    }
    let state = Device::open(path.into())?.state()?;
    info.peers = state.peers();
    info.pending = state
        .pending_peer()
        .filter(|(_, p)| !p.is_empty())
        .map(|(k, p)| (k.into(), p.into()));
    info.invitation = state
        .invitation_json()
        .filter(|v| Device::invitation(v.as_bytes()).is_ok_and(|h| !h.project.is_empty()));
    info.listening = state.listen;
    info.paused = state.paused;
    let joined = gtd::joined_path(path);
    if Device::directory(&joined).join("state").is_file() {
        let device = Device::open(joined.clone())?;
        match device.join_state()? {
            gtd_sync::JoinState::Ready => {
                info.joined = true;
                info.selected = joined.with_extension("selected").is_file();
            }
            gtd_sync::JoinState::AwaitingApproval => {
                if let Some(remote) = device.state()?.remote {
                    info.joining_whole = remote.project.is_empty();
                    info.waiting = Some(device.public_key()?);
                }
            }
            gtd_sync::JoinState::Unavailable => {
                return Err(
                    "The paired library is unavailable. Your original library is still selected."
                        .into(),
                );
            }
            gtd_sync::JoinState::Unpaired => {}
        }
    }
    Ok(info)
}

struct Listener {
    address: SocketAddr,
    active: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.active
            .store(false, std::sync::atomic::Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

pub struct Service {
    shutdown: Option<(mpsc::Sender<rune::QuitCleanup>, SyncSender<SyncNow>)>,
    listener: Option<Listener>,
}

impl Service {
    pub fn finish(&mut self, cleanup: rune::QuitCleanup) {
        if let Some((shutdown, wake)) = self.shutdown.take() {
            let _ = shutdown.send(cleanup);
            let _ = wake.try_send(SyncNow);
        }
    }

    pub fn start(path: &Path, home: &AppHandle<Home>, settings: &AppHandle<Preferences>) -> Self {
        let mut service = Self {
            listener: None,
            shutdown: None,
        };
        if Device::directory(path).join("state").exists()
            && let Err(e) = service.resume(path, home, settings)
        {
            let message = format!("Sync could not start. {e}");
            settings.update(move |s, _| s.sync.message = message);
        }
        service
    }

    fn resume(
        &mut self,
        path: &Path,
        home: &AppHandle<Home>,
        settings: &AppHandle<Preferences>,
    ) -> gtd_sync::Result<()> {
        let device = Device::open(path.into())?;
        let state = device.state()?;
        if let Some(remote) = state.remote {
            let db = device.library()?;
            let mut monitor = Monitor::load(&device, &remote, &db);
            let route = checked(db.replication_route())?;
            if route.installation != device.public_key()? {
                return Err("Installation mismatch".into());
            }
            let (requests, wake) = mpsc::sync_channel(1);
            let (shutdown, final_pass) = mpsc::channel();
            self.shutdown = Some((shutdown, requests.clone()));
            let pairing = PairedLibrary {
                installation_id: route.installation.clone(),
                authority_id: route.authority.clone(),
                requests,
            };
            home.update(move |s, _| s.connection.pairing = Some(pairing));
            monitor.publish(Connection::Connecting, Badge::NotSynced, home, settings);
            let settings = settings.clone();
            let home = home.clone();
            thread::spawn(move || {
                let mut quitting = None;
                let result = worker::drive_observed(
                    &device,
                    true,
                    |event| match event {
                        worker::Event::Started => {
                            let started = now_ms();
                            home.update(move |s, _| s.connection.started = Some(started));
                        }
                        worker::Event::Completed(report) => {
                            monitor.completed_pass(&db, now_ms());
                            monitor.publish(
                                Connection::Connected,
                                Badge::after_pass(&report),
                                &home,
                                &settings,
                            );
                        }
                        worker::Event::Offline => {
                            monitor.publish(
                                Connection::Offline,
                                Badge::NotSynced,
                                &home,
                                &settings,
                            );
                        }
                    },
                    |delay| match wake.recv_timeout(delay) {
                        Ok(_) => {
                            quitting = final_pass.try_recv().ok();
                            if quitting.is_some() {
                                worker::Wake::Stop
                            } else {
                                worker::Wake::Now
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => worker::Wake::Timeout,
                        Err(mpsc::RecvTimeoutError::Disconnected) => worker::Wake::Stop,
                    },
                );
                if let Some(cleanup) = quitting {
                    if let Err(error) = worker::run(&device, false) {
                        eprintln!("Final sync incomplete: {error}");
                    } else {
                        monitor.completed_pass(&db, now_ms());
                    }
                    cleanup.finish();
                    return;
                }
                if let Err(error) = result {
                    let message = error.to_string();
                    monitor.publish(Connection::Stopped, Badge::Failed, &home, &settings);
                    settings.update(move |s, _| s.sync.message = message);
                }
            });
        } else if !state.paused
            && let Some(address) = state.listen
        {
            self.listen(&device, address)?;
        }
        Ok(())
    }

    fn listen(&mut self, device: &Device, address: SocketAddr) -> gtd_sync::Result<SocketAddr> {
        if let Some(listener) = &self.listener {
            let current = listener.address;
            if current == address {
                return Ok(address);
            }
            return Err(format!("Already listening on {current}. Use that address.").into());
        }
        if address.ip().is_unspecified() {
            return Err("Use a specific network address.".into());
        }
        let socket = TcpListener::bind(address)?;
        let address = socket.local_addr()?;
        let active = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let running = active.clone();
        let device = device.clone();
        let handle = thread::spawn(move || {
            if let Err(e) = worker::listen(device, socket, move || {
                running.load(std::sync::atomic::Ordering::Acquire)
            }) {
                eprintln!("Sync listener stopped: {e}");
            }
        });
        self.listener = Some(Listener {
            address,
            active,
            thread: Some(handle),
        });
        Ok(address)
    }

    pub fn poll(&mut self, path: &Path, settings: &AppHandle<Preferences>) {
        if self
            .listener
            .as_ref()
            .is_some_and(|l| l.thread.as_ref().is_some_and(|t| t.is_finished()))
        {
            self.listener = None;
        }
        if self.listener.is_none()
            && Device::directory(path).join("state").exists()
            && let Ok(device) = Device::open(path.into())
            && let Ok(state) = device.state()
            && !state.paused
            && let Some(addr) = state.listen
            && self.listen(&device, addr).is_ok()
        {
            settings.update(|s, _| s.sync.message = "Hosting resumed.".into());
        }
        settings.update(|s, _| {
            if s.scope == preferences::Scope::Sync
                && s.sync.devices.invitation.is_some()
                && !s.sync.busy
            {
                s.sync_action(Action::Devices(gtd_sync::DeviceAction::List));
            }
            if s.scope == preferences::Scope::Agents
                && !s.onboarding.busy()
                && s.onboarding.confirmation == preferences::Confirmation::Idle
                && s.onboarding
                    .directory
                    .as_ref()
                    .is_some_and(|d| d.pending.iter().any(|i| !i.claimed))
            {
                s.manage_agents(gtd_core::agents::Manage::List);
            }
        });
        if self.listener.is_some() {
            settings.update(|s, _| {
                if s.scope == preferences::Scope::Sync
                    && (s.sync.info.invitation.is_some() || s.sync.info.pending.is_some())
                {
                    s.refresh_replica();
                }
            });
        }
    }

    pub fn handle(&mut self, path: &Path, action: Action, settings: &AppHandle<Preferences>) {
        if matches!(action, Action::AddDevice(_) | Action::Devices(_)) {
            let result = self.device_request(path, action);
            let settings = settings.clone();
            thread::spawn(move || {
                let result = result.and_then(|(device, request)| {
                    device.devices(request).map_err(|e| e.to_string())
                });
                settings.update(move |s, _| {
                    s.sync.received_devices(result);
                    s.refresh_replica();
                });
            });
            return;
        }
        if matches!(action, Action::Join(_) | Action::Finish) {
            let path = path.to_owned();
            let settings = settings.clone();
            thread::spawn(move || complete(&settings, join(&path, action)));
            return;
        }
        complete(settings, self.apply(path, action));
    }

    fn device_request(
        &mut self,
        path: &Path,
        action: Action,
    ) -> Result<(Device, gtd_sync::DeviceAction), String> {
        let prepare = || -> gtd_sync::Result<_> {
            let device = Device::open(path.into())?;
            if let Action::Devices(request) = action {
                return Ok((device, request));
            }
            let Action::AddDevice(address) = action else {
                unreachable!()
            };
            let state = device.state()?;
            let address = if let Some(remote) = state.remote {
                remote.address
            } else {
                let bind = match state.listen {
                    Some(addr) => addr,
                    None if !address.trim().is_empty() => address.trim().parse()?,
                    None => local_address()?,
                };
                let addr = self.listen(&device, bind)?;
                device.set_listener(addr, false)?;
                addr
            };
            Ok((device, gtd_sync::DeviceAction::Invite(address)))
        };
        prepare().map_err(|e| e.to_string())
    }

    fn apply(&mut self, path: &Path, action: Action) -> gtd_sync::Result<&'static str> {
        match action {
            Action::Resolve(key, choice) => {
                checked(checked(Library::open_current(path))?.resolve_conflict(
                    Owner,
                    &key,
                    choice,
                    now_ms(),
                ))?;
                Ok("Conflict reviewed.")
            }
            Action::Select(joined) => {
                if joined {
                    select_joined(path)?;
                } else {
                    std::fs::remove_file(path.with_extension("selected"))?;
                    if let Some(parent) = path.parent() {
                        std::fs::File::open(parent)?.sync_all()?;
                    }
                }
                Ok("Quit and reopen Next to switch libraries.")
            }
            Action::Hosting(address, paused) => {
                let device = Device::open(path.into())?;
                if paused {
                    device.set_listener(address, true)?;
                    self.listener = None;
                    return Ok("Hosting paused. Open invitations cancelled.");
                }
                self.listen(&device, address)?;
                device.set_listener(address, false)?;
                Ok("Hosting resumed.")
            }
            Action::Invite(project, address) => {
                let device = Device::open(path.into())?;
                let address = self.listen(
                    &device,
                    if address.trim().is_empty() {
                        local_address()?
                    } else {
                        address
                            .trim()
                            .parse()
                            .map_err(|_| "Enter an IP address and port.")?
                    },
                )?;
                device.set_listener(address, false)?;
                device.invite(&project, address, false)?;
                Ok("Invitation ready for five minutes.")
            }
            Action::Approve(peer, agent) => {
                let handle = agent.trim();
                Device::open(path.into())?
                    .approve(&peer, (!handle.is_empty()).then_some(handle))?;
                Ok("Device approved.")
            }
            Action::Revoke(peer) => {
                Device::open(path.into())?.revoke(&peer)?;
                Ok("Access revoked. The replica will clear on reconnect.")
            }
            _ => unreachable!(),
        }
    }
}

pub(super) fn select_joined(path: &Path) -> gtd_sync::Result<()> {
    use std::fs::{File, rename};
    let joined = gtd::joined_path(path);
    let device = Device::open(joined.clone())?;
    let _guard = device.lock("settings")?;
    if device.join_state()? != gtd_sync::JoinState::Ready {
        return Err("Finish pairing before switching libraries.".into());
    }
    // Only the final marker changes startup selection. An interrupted write
    // leaves the original library active and the ready replica selectable.
    let pending = joined.with_extension("selecting");
    File::create(&pending)?.sync_all()?;
    rename(pending, joined.with_extension("selected"))?;
    File::open(Device::directory(path))?.sync_all()?;
    Ok(())
}

fn join(path: &Path, action: Action) -> gtd_sync::Result<&'static str> {
    Device::open(path.into())?;
    let device = Device::open(gtd::joined_path(path))?;
    if let Action::Join(data) = action {
        let host = Device::invitation(data.as_bytes())?;
        device.join(data.as_bytes(), &host.project)?;
        return Ok("Compare this key on the main device before approval.");
    }
    worker::run(&device, false)?;
    if let Some(remote) = device.state()?.remote {
        let db = device.library()?;
        Monitor::load(&device, &remote, &db).completed_pass(&db, now_ms());
    }
    select_joined(path)?;
    Ok("Ready. Quit and reopen Next to switch libraries.")
}

fn complete(settings: &AppHandle<Preferences>, result: gtd_sync::Result<&'static str>) {
    let ok = result.is_ok();
    let message = result.map(String::from).unwrap_or_else(|e| e.to_string());
    settings.update(move |s, _| {
        s.sync.completed(ok, message);
        s.refresh_replica();
    });
}

fn local_address() -> gtd_sync::Result<SocketAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0")?;
    socket.connect("192.0.2.1:9")?;
    let std::net::IpAddr::V4(ip) = socket.local_addr()?.ip() else {
        unreachable!()
    };
    let tailnet = ip.octets()[0] == 100 && (64..=127).contains(&ip.octets()[1]);
    if !ip.is_private() && !tailnet {
        return Err("Enter a private network address and port.".into());
    }
    Ok(SocketAddr::new(ip.into(), 0))
}
