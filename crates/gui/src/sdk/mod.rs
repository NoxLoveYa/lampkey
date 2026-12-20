//! Vendor SDK install, update and removal, the GUI's half (architecture "Install flow"). The daemon code path never
//! builds the HTTP client: the download, its checks and the file changes happen here, and the daemon is only asked to load and
//! unload (`ReloadProvider`, `UnloadProvider`).
//!
//! - `machine`: the flow as a pure state machine; every input returns the actions to carry out.
//! - `job`: the blocking work (download, verify, install, commit, undo, uninstall) and its error words.
//! - `work`: starts jobs on worker threads and reports back; `backend`: catalog, transport and folders.
//! - `library`: the catalog and the installed versions; `throttle`: the once-a-day update check.
//! - `view`: the dialog and the list rows as plain data. `app/sdk.rs` copies them into Slint.

pub mod backend;
pub mod job;
pub mod library;
pub mod machine;
pub mod throttle;
pub mod view;
pub mod work;

#[cfg(test)]
mod tests;

pub use backend::Backend;
pub use work::{Env, Msg, Post};
