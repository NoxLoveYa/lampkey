//! The online presets, the GUI's half (`docs/PRESETS.md` §3). Plain Rust: the screen is `app/online.rs`.
//!
//! - `answer`: whether Lampkey may go online at all, asked once.
//! - `cache`: `index.json` with its fetch time and the preset files by SHA-256, in the user's local data folder.
//! - `job`: the blocking work (fetch the index, download and check one file) and its failure words.
//! - `work`: starts the jobs on worker threads and reports back; `Backend` holds the transport and the folders.
//! - `entries`: the index as list entries and the sentences a row shows before the file is here.
//!
//! The network is touched only by a worker, only after a yes, only while the Presets screen is open, and only when the
//! cached index is missing or an hour old, or the person asks (Try again, F5), or a preset is opened for its file.
//! Without a yes nothing of the shared presets is read either, also not what is in the cache.

pub mod answer;
pub mod cache;
pub mod entries;
pub mod job;
pub mod work;

#[cfg(test)]
mod tests;

pub use job::{Failure, IndexOutcome};
pub use work::{Backend, Env, Msg, Post};
