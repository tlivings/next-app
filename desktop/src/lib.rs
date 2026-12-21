use std::path::PathBuf;

pub fn library_path() -> PathBuf {
    std::env::var_os("GTD_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap())
                .join("Library/Application Support/GTD/tasks.sqlite3")
        })
}

pub fn joined_path(base: &std::path::Path) -> PathBuf {
    gtd_sync::Device::directory(base).join("joined.db")
}

pub fn selected_path(base: PathBuf) -> PathBuf {
    let joined = joined_path(&base);
    if joined.is_file() && joined.with_extension("selected").is_file() {
        joined
    } else {
        base
    }
}
