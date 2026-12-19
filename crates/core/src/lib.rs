//! Shared types: IPC messages and framing. Key model, profiles and the `Provider` trait come in M1+.

pub mod ipc;

/// Every crate in the workspace shares one version, and daemon and GUI are one exe.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
