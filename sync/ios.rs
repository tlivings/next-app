use gtd_core::{
    Access::Owner,
    replication::{ReplicaStatus, SyncHealth, sync::Mode},
};
use gtd_sync::{Device, JoinState, Result, worker};
use std::{
    ffi::{CStr, c_char},
    path::Path,
};

fn action(
    device: &Device,
    command: &str,
    ticket: &[u8],
    cancelled: extern "C" fn() -> bool,
    other: fn(&Device, &str, &[u8]) -> Result<()>,
) -> Result<i32> {
    match command {
        "claim" => {
            let host = Device::invitation(ticket)?;
            if device.join_state()? != JoinState::Unpaired {
                return Err("Finish the existing request first".into());
            }
            device.join(ticket, &host.project)?;
        }
        "pull" => {
            let report = match worker::sync_once(device, || cancelled()) {
                Ok(report) => report,
                Err(e) if e.is::<worker::ApprovalRequired>() => return Ok(3),
                Err(e) if e.is::<std::io::Error>() => return Ok(4),
                Err(e) => {
                    if device.db.try_exists()?
                        && matches!(
                            device.library()?.replica_status(Owner),
                            Ok(Some(ReplicaStatus::Unavailable(Mode::Revoked)))
                        )
                    {
                        return Ok(5);
                    }
                    return Err(e);
                }
            };
            return Ok(match SyncHealth::after_pass(&report) {
                SyncHealth::Synced => 0,
                SyncHealth::Failed => 1,
                _ => 2,
            });
        }
        "open" => {
            // Swift reopens the selection before starting the UI worker.
            // Validate the external identity before any migration. The normal
            // join check below still verifies the route, scope and readiness.
            if device.state()?.remote.is_none() {
                return Err("Missing replica pairing".into());
            }
            gtd_sync::checked(gtd_core::Library::open_replica(&device.db))?;
            if device.join_state()? != JoinState::Ready {
                return Err("Replica unavailable".into());
            }
        }
        "pending" => {
            if device.join_state()? != JoinState::AwaitingApproval {
                return Err("No pending claim".into());
            }
        }
        _ => other(device, command, ticket)?,
    }
    Ok(0)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn next_pairing_code(peer: *const c_char, code: *mut c_char) {
    let peer = unsafe { CStr::from_ptr(peer) };
    let value = gtd_sync::pairing_code(peer.to_str().unwrap_or_default());
    let output = unsafe { std::slice::from_raw_parts_mut(code.cast::<u8>(), 13) };
    if value.is_ascii() && value.len() == 12 {
        output[..12].copy_from_slice(value.as_bytes());
    }
    output[12] = 0;
}

pub unsafe fn perform(
    other: fn(&Device, &str, &[u8]) -> Result<()>,
    directory: *const c_char,
    public_key: *const [u8; 32],
    private_key: *const [u8; 32],
    command: *const c_char,
    ticket: *const c_char,
    cancelled: extern "C" fn() -> bool,
) -> i32 {
    let dir = unsafe { CStr::from_ptr(directory) };
    let command = unsafe { CStr::from_ptr(command) };
    let ticket = unsafe { CStr::from_ptr(ticket) };
    let (Ok(path), Ok(command)) = (dir.to_str(), command.to_str()) else {
        return -1;
    };
    let db = Path::new(path).join("replica.db");
    let result = Device::open_with_key(db, unsafe { *public_key }, unsafe { *private_key })
        .and_then(|device| action(&device, command, ticket.to_bytes(), cancelled, other));
    result.unwrap_or(-1)
}
