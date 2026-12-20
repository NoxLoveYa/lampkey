//! Shared types: key model, layouts, frames, the `Provider` trait, device state, `devices.json`,
//! and the IPC messages with their framing. Profiles and effect types come in M2.

pub mod color;
pub mod device;
pub mod devices_file;
pub mod ipc;
pub mod key;
pub mod layout;
pub mod provider;

pub use color::{Frame, Rgb};
pub use key::KeyId;
pub use layout::{KeyDef, Layout, LayoutVariant};
pub use provider::{DeviceId, DeviceInfo, LayoutStatus, Provider, ProviderError};

/// Every crate in the workspace shares one version, and daemon and GUI are one exe.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
