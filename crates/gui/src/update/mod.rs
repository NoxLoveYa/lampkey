//! The app updates itself from the releases on GitHub, and goes back to the version before (docs/ARCHITECTURE.md,
//! "Self-update"). Only the window does this: the daemon makes no network connections.
//!
//! - `release`: what a release says it has, checked against the signature of the owner.
//! - `store`: the folder with the installers and what is remembered from one version to the next.
//! - `job`: the blocking work (look, download, install); `work` starts it on worker threads.
//! - `report`: the bug report, as a GitHub issue that the user posts.
//!
//! `app/update.rs` shows it.

pub mod job;
pub mod release;
pub mod report;
pub mod store;
pub mod work;

#[cfg(test)]
mod tests;

pub use work::{Env, Msg, Post, SendReport};

/// The oldest version that people may go back to. Raise it to the version you are about to release when going back past
/// that release would do harm, such as after a change of the files on disk. The button "Go back" is then "Report a bug".
/// It needs no reset: the version after can go back to this one again.
pub const OLDEST_WAY_BACK: &str = "0.0.0";

/// Whether `a` is a newer version than `b`.
pub fn is_newer(a: &str, b: &str) -> bool {
    catalog::version_key(a) > catalog::version_key(b)
}

/// The version `to` may be gone back to, with `oldest` as the limit.
pub fn may_go_back(to: &str, oldest: &str) -> bool {
    !is_newer(oldest, to)
}

/// The installer that updated the app asks the new daemon for the window it closed. Call it once the daemon is the only
/// one. True at most once for an update.
pub fn window_asked() -> bool {
    platform::paths::Paths::discover().is_some_and(|p| store::take_reopen(&p.updates_dir()))
}
