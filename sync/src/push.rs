use super::*;
use gtd_core::alerts::Preferences;

#[derive(Serialize, Deserialize)]
pub(super) struct Registration {
    token: String,
    topic: String,
    preferences: Preferences,
}

impl Device {
    pub fn register_push(&self, input: &[u8]) -> Result<()> {
        let state = self.state()?;
        let remote = state.remote.ok_or("No authority")?;
        if state.paused || !remote.project.is_empty() {
            return Err("Owner pairing required".into());
        }
        let registration = serde_json::from_slice(input)?;
        let route = checked(self.library()?.replication_route())?;
        let mut channel = Channel::connect(&state.identity, &remote)?;
        channel.send(&Request::Push {
            route,
            registration,
        })?;
        match channel.read()? {
            Reply::PushSaved => Ok(()),
            _ => Err("Registration refused".into()),
        }
    }
}

#[cfg(feature = "host")]
pub(super) use host::{register, start};

#[cfg(feature = "host")]
mod host {
    use super::*;
    use gtd_core::alerts::{Cursor, message};
    use gtd_core::replication::Route;
    use std::{
        collections::BTreeMap,
        fs::{self, File, OpenOptions},
        io::Write,
        os::unix::fs::{OpenOptionsExt, PermissionsExt},
        path::PathBuf,
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    #[derive(Deserialize)]
    struct Config {
        topic: String,
        team: String,
        key_id: String,
        key: PathBuf,
        runtime: PathBuf,
        sender: PathBuf,
    }

    #[derive(Serialize, Deserialize)]
    struct Destination {
        route: Route,
        token: String,
        cursor: Cursor,
        pending: u8,
    }
    type Entries = BTreeMap<String, Destination>;

    struct Registry {
        root: PathBuf,
        config: Config,
        entries: Entries,
        _lock: File,
    }
    impl Registry {
        fn open(root: PathBuf) -> Result<Self> {
            if root.metadata()?.permissions().mode() & 0o077 != 0 {
                return Err("Private directory required".into());
            }
            let config: Config = serde_json::from_slice(&fs::read(root.join("config.json"))?)?;
            if config.key.metadata()?.permissions().mode() & 0o077 != 0
                || !config.sender.is_file()
                || !config.runtime.is_file()
            {
                return Err("Invalid push configuration".into());
            }
            let lock = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(root.join("lock"))?;
            lock.lock()?;
            let path = root.join("devices.json");
            let entries = if path.try_exists()? {
                serde_json::from_slice(&fs::read(path)?)?
            } else {
                Entries::new()
            };
            Ok(Self {
                root,
                config,
                entries,
                _lock: lock,
            })
        }
        fn save(&self) -> Result<()> {
            let path = self.root.join("pending");
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&path)?;
            file.write_all(&serde_json::to_vec(&self.entries)?)?;
            file.sync_all()?;
            fs::rename(path, self.root.join("devices.json"))?;
            File::open(&self.root)?.sync_all()?;
            Ok(())
        }
        fn update(
            &mut self,
            db: &Library,
            peer: &str,
            route: Route,
            reg: Registration,
            at: i64,
        ) -> Result<()> {
            checked(db.check_authority())?;
            if route.installation != peer
                || checked(db.owner_route(peer))?.as_ref() != Some(&route)
                || reg.topic != self.config.topic
                || !reg.preferences.valid()
            {
                return Err("Invalid registration".into());
            }
            if reg.preferences.mask == 0 {
                self.entries.remove(peer);
            } else {
                if !(32..=512).contains(&reg.token.len())
                    || !reg.token.len().is_multiple_of(2)
                    || !reg.token.bytes().all(|c| c.is_ascii_hexdigit())
                {
                    return Err("Invalid device token".into());
                }
                let mut cursor = Cursor::default();
                let mut pending = 0;
                if let Some(prev) = self.entries.get(peer).filter(|p| p.route == route) {
                    if prev.token == reg.token && prev.cursor.preferences == reg.preferences {
                        return Ok(());
                    }
                    cursor = prev.cursor.clone();
                    pending = prev.pending & reg.preferences.mask;
                    if cursor.preferences.handle != reg.preferences.handle {
                        pending &= !gtd_core::alerts::MENTION;
                    }
                }
                let (next, bits) = checked(db.alert_batch(Owner, &cursor, reg.preferences, at))?;
                self.entries.insert(
                    peer.into(),
                    Destination {
                        route,
                        token: reg.token,
                        cursor: next,
                        pending: pending | bits,
                    },
                );
            }
            self.save()
        }

        fn reserve(&mut self, db: &Library, at: i64) -> Result<Option<(String, u8)>> {
            checked(db.check_authority())?;
            let mut changed = false;
            let mut post = None;
            let mut stale = vec![];
            for (peer, d) in &mut self.entries {
                if checked(db.owner_route(peer))?.as_ref() != Some(&d.route) {
                    stale.push(peer.clone());
                    continue;
                }
                let (next, bits) =
                    checked(db.alert_batch(Owner, &d.cursor, d.cursor.preferences.clone(), at))?;
                let bits = bits | std::mem::take(&mut d.pending);
                if d.cursor != next {
                    d.cursor = next;
                    changed = true;
                }
                if bits != 0 {
                    changed = true;
                    post = Some((d.token.clone(), bits));
                    break;
                }
            }
            for peer in stale {
                self.entries.remove(&peer);
                changed = true;
            }
            if changed {
                self.save()?;
            }
            Ok(post)
        }
    }
    #[test]
    fn only_current_owner_can_register_and_reserve_once() -> Result<()> {
        use gtd_core::{Access::Agent, CaptureTask, Edit, Location, Reminder, Update};
        let root = std::env::temp_dir().join(random_id()?);
        fs::create_dir(&root)?;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        let config = serde_json::json!({"topic":"example","team":"example","key_id":"test",
            "key":root.join("config.json"),"runtime":std::env::current_exe()?,"sender":std::env::current_exe()?});
        fs::write(root.join("config.json"), serde_json::to_vec(&config)?)?;
        fs::set_permissions(root.join("config.json"), fs::Permissions::from_mode(0o600))?;
        let mut db = checked(Library::open(":memory:"))?;
        let route = checked(db.grant_owner_replica(Owner, "phone"))?;
        let reg = |mask| Registration {
            token: "ab".repeat(32),
            topic: "example".into(),
            preferences: Preferences {
                mask,
                handle: "sam".into(),
            },
        };
        let mut registry = Registry::open(root.clone())?;
        assert!(
            registry
                .update(&db, "other", route.clone(), reg(7), 1)
                .is_err()
        );
        registry.update(&db, "phone", route.clone(), reg(7), 1)?;
        checked(db.capture_with_reminder(
            Owner,
            CaptureTask {
                task_id: "a".into(),
                operation_id: "capture".into(),
                title: "Test".into(),
                next: false,
            },
            Location::Unfiled,
            Some(Reminder::At(100)),
            2,
        ))?;
        assert!(registry.reserve(&db, 99)?.is_none());
        assert_eq!(registry.reserve(&db, 100)?.unwrap().1, 4);
        drop(registry);
        let mut registry = Registry::open(root.clone())?;
        assert!(registry.reserve(&db, 101)?.is_none());
        checked(db.append(
            Agent,
            gtd_core::AppendNote {
                task_id: Some("a".into()),
                note_id: "n".into(),
                operation_id: "note".into(),
                body: "Hi @sam".into(),
                sources: vec![],
            },
            102,
        ))?;
        assert_eq!(registry.reserve(&db, 102)?.unwrap().1, 2);
        checked(db.update(
            Agent,
            Update {
                task_id: "a".into(),
                operation_id: "done".into(),
                edit: Edit::CompleteTask { result: None },
            },
            103,
        ))?;
        assert_eq!(registry.reserve(&db, 103)?.unwrap().1, 1);
        registry.update(&db, "phone", route.clone(), reg(0), 104)?;
        assert!(registry.entries.is_empty());
        registry.update(&db, "phone", route.clone(), reg(7), 105)?;
        checked(db.revoke_replication(Owner, "phone"))?;
        assert!(registry.reserve(&db, 106)?.is_none());
        assert!(registry.entries.is_empty());
        assert!(registry.update(&db, "phone", route, reg(7), 107).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }
    fn root() -> Result<PathBuf> {
        Ok(std::env::var_os("NEXT_APNS_DIR")
            .ok_or("Push disabled")?
            .into())
    }
    pub(crate) fn register(
        device: &Device,
        peer: &str,
        route: Route,
        reg: Registration,
    ) -> Result<()> {
        Registry::open(root()?)?.update(&device.library()?, peer, route, reg, now())
    }
    fn poll(db: &Library, root: PathBuf) -> Result<()> {
        let mut registry = Registry::open(root)?;
        let Some((token, bits)) = registry.reserve(db, now())? else {
            return Ok(());
        };
        let c = &registry.config;
        checked(db.check_authority())?;
        let mut child = Command::new(&c.runtime)
            .arg(&c.sender)
            .args([&c.team, &c.key_id, &c.topic])
            .arg(&c.key)
            .arg(message(bits))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let written = child.stdin.take().unwrap().write_all(token.as_bytes());
        drop(registry);
        let status = child.wait()?;
        written?;
        if !status.success() {
            return Err("Push failed".into());
        }
        eprintln!("APNs accepted a notification");
        Ok(())
    }
    pub(crate) fn start(path: PathBuf) {
        let Ok(root) = root() else { return };
        thread::spawn(move || {
            let Ok(db) = Library::open_current(path) else {
                eprintln!("Push library unavailable");
                return;
            };
            loop {
                let delay = if poll(&db, root.clone()).is_err() {
                    eprintln!("Push check failed");
                    30
                } else {
                    3
                };
                thread::sleep(Duration::from_secs(delay));
            }
        });
    }
}
