#[path = "../../core/examples/ios_engine.rs"]
mod engine;

#[path = "../ios.rs"]
mod bridge;
#[path = "ios_client/trial.rs"]
mod trial;
use std::ffi::c_char;
fn other(device: &gtd_sync::Device, command: &str, ticket: &[u8]) -> gtd_sync::Result<()> {
    if command == "reject-invalid" {
        trial::reject_invalid(device, ticket)
    } else {
        trial::exercise(device, command)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn next_replica(
    directory: *const c_char,
    public_key: *const [u8; 32],
    private_key: *const [u8; 32],
    command: *const c_char,
    ticket: *const c_char,
    cancelled: extern "C" fn() -> bool,
) -> i32 {
    unsafe {
        bridge::perform(
            other,
            directory,
            public_key,
            private_key,
            command,
            ticket,
            cancelled,
        )
    }
}
