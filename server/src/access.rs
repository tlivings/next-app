use gtd_core::{
    Access::Owner,
    agents::{Permission, Registry},
};
use std::{io::Write, path::Path};

pub fn register(
    registry: &Registry,
    project: &str,
    name: &str,
    file: &Path,
    write: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let permission = if write {
        Permission::Edit
    } else {
        Permission::Read
    };
    registry
        .enroll(Owner, project, name, permission, |key| {
            let mut output = options.open(file)?;
            output.write_all(key.as_bytes())?;
            output.sync_all()
        })
        .map_err(|e| format!("Cannot register agent: {e:?}"))?;
    eprintln!(
        "Registered {name} with {permission:?} access. Manage access in Settings → This device."
    );
    Ok(())
}
