use super::{AppHandle, CapturePanel, PathBuf};
use rune::Shortcut;

const DEFAULT: &str = "ctrl+alt+cmd+n";
const UNAVAILABLE: &str = "Shortcut unavailable. Try another combination.";

type Release = Box<dyn FnOnce() + Send>;
type Register = Box<dyn Fn(Shortcut) -> Option<Release> + Send>;

pub struct Hotkey {
    register: Register,
    path: PathBuf,
    release: Option<Release>,
    pub shortcut: Shortcut,
    pub recording: bool,
    pub error: Option<&'static str>,
}

fn valid(shortcut: &Shortcut) -> bool {
    let mods = shortcut.modifiers();
    (mods.ctrl || mods.alt || mods.logo)
        && !["cmd+n", "cmd+comma", "cmd+q", "cmd+w", "cmd+enter"]
            .iter()
            .any(|key| key.parse::<Shortcut>().as_ref() == Ok(shortcut))
}

pub fn register(panel: &AppHandle<CapturePanel>, shortcut: Shortcut) -> Option<Release> {
    let id = panel
        .register_shortcut(shortcut, |s, _| s.quick_entry())
        .ok()?;
    let panel = panel.clone();
    Some(Box::new(move || {
        let _ = panel.unregister_shortcut(id);
    }))
}

impl Hotkey {
    pub fn load(path: PathBuf, register: Register) -> Self {
        let shortcut = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .filter(valid)
            .unwrap_or_else(|| DEFAULT.parse().unwrap());
        Self {
            register,
            path,
            release: None,
            shortcut,
            recording: false,
            error: None,
        }
    }

    pub fn started(&mut self, release: Option<Release>) {
        self.error = release.is_none().then_some(UNAVAILABLE);
        self.release = release;
    }

    pub fn reset(&mut self) {
        self.change(DEFAULT.parse().unwrap());
    }

    pub fn change(&mut self, shortcut: Shortcut) {
        self.recording = false;
        self.error = None;
        if !valid(&shortcut) {
            self.error = Some("Choose a free shortcut with Control, Option or Command.");
            return;
        }
        if self.shortcut == shortcut && self.release.is_some() {
            return;
        }
        let Some(new) = (self.register)(shortcut.clone()) else {
            self.error = Some(UNAVAILABLE);
            return;
        };
        let temp = self.path.with_extension(super::id());
        if std::fs::write(&temp, shortcut.to_string())
            .and_then(|_| std::fs::rename(&temp, &self.path))
            .is_err()
        {
            let _ = std::fs::remove_file(temp);
            new();
            self.error = Some("Couldn’t save the shortcut on this Mac.");
            return;
        }
        if let Some(old) = self.release.replace(new) {
            old();
        }
        self.shortcut = shortcut;
    }
}
