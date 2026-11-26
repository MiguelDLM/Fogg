//! Talking to the watch over Bluetooth LE, like the phone app does.
#[cfg(target_os = "linux")]
mod l2cap;
pub mod link;
pub mod ops;
pub mod rcsp;
pub mod sma;
pub mod ufw;
