//! OS services behind one API. Windows implementations today; other OSes return `Unsupported` until ported.

pub mod autostart;
pub mod carry_over;
pub mod dialog;
pub mod instance;
pub mod ipc;
pub mod key_locks;
pub mod key_merge;
pub mod paths;
pub mod physical_device;
pub mod raw_input;
pub mod single_instance;
pub mod system_events;
pub mod timer;
pub mod tray;
pub mod url;
pub mod vendor_ask;
pub mod vendor_keys;

pub use nuk_desktop::window;

#[cfg(windows)]
mod hid;
#[cfg(windows)]
mod user_sid;

#[cfg(not(windows))]
fn unsupported<T>() -> std::io::Result<T> {
    Err(std::io::ErrorKind::Unsupported.into())
}
