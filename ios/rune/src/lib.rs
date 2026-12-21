#[cfg(all(feature = "simulator-tests", not(target_env = "sim")))]
compile_error!("The simulator fixtures may only be built for the iOS simulator");

mod phone;

#[cfg(feature = "rune-lab")]
mod lab;
#[cfg(feature = "rune-lab")]
pub use lab::app;
