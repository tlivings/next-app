use rune::ColorScheme::{self, Dark, Light, System};
use std::path::PathBuf;

pub fn dark(mode: ColorScheme, system: bool) -> bool {
    match mode {
        System => system,
        Light => false,
        Dark => true,
    }
}

pub struct Appearance {
    pub mode: ColorScheme,
    pub failed: bool,
    path: PathBuf,
    apply: Box<dyn Fn(ColorScheme) + Send>,
}

impl Appearance {
    pub fn load(path: PathBuf, apply: impl Fn(ColorScheme) + Send + 'static) -> Self {
        let mode = match std::fs::read_to_string(&path).as_deref() {
            Ok("light") => Light,
            Ok("dark") => Dark,
            _ => System,
        };
        Self {
            mode,
            failed: false,
            path,
            apply: Box::new(apply),
        }
    }

    pub fn select(&mut self, mode: ColorScheme) {
        let value = match mode {
            System => "system",
            Light => "light",
            Dark => "dark",
        };
        let temp = self.path.with_added_extension(super::id());
        self.failed = std::fs::write(&temp, value)
            .and_then(|_| std::fs::rename(&temp, &self.path))
            .is_err();
        if self.failed {
            let _ = std::fs::remove_file(temp);
            return;
        }
        self.mode = mode;
        (self.apply)(mode);
    }
}
