pub const LIBRARY_SCOPE: &str = "";

#[cfg(feature = "agent-host")]
mod host;
#[cfg(feature = "agent-host")]
pub use host::*;
