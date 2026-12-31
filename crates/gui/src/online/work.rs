//! Starts the blocking jobs on worker threads and reports back through a [`Post`] the UI thread listens to. The
//! thread, the post and the clock are injected, so tests run a job on the spot and read its messages from a queue.
//! Every message carries the generation of the job: leaving the Presets screen bumps it, so a late answer is ignored.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use catalog::{Http, Transport};
use led_core::{
    preset::{Preset, PresetId},
    preset_index::{Index, IndexEntry},
};

use super::{
    cache::Cache,
    job::{self, Failure, IndexOutcome},
};
use crate::{sdk::backend::Cancel, worker};

/// The repository the presets are read from, and the index in it (`docs/PRESETS.md` §3).
pub const FILES_URL: &str = "https://raw.githubusercontent.com/NoxLoveYa/lampkey";
pub const INDEX_URL: &str =
    "https://raw.githubusercontent.com/NoxLoveYa/lampkey/main/presets/index.json";

/// A worker's report. Every job ends with exactly one result message, even when it panics.
#[derive(Debug)]
pub enum Msg {
    /// The files in the cache that were asked for, each with the entry it was checked against, and its preset when
    /// it passes.
    Cached(Vec<(IndexEntry, Option<Preset>)>),
    Index {
        round: u64,
        outcome: IndexOutcome,
    },
    Progress {
        round: u64,
        id: PresetId,
        pct: u8,
    },
    Downloaded {
        round: u64,
        /// What the file was fetched and checked for: a refresh may have listed something else since.
        entry: Box<IndexEntry>,
        result: Box<Result<Preset, Failure>>,
    },
}

pub type Post = crate::worker::Post<Msg>;
pub use crate::worker::Spawn;

/// Where the list and the files come from and where they are kept.
pub struct Backend {
    pub transport: Arc<dyn Transport + Send + Sync>,
    pub cache: Cache,
    pub index_url: String,
    /// `<files_url>/<commit>/presets/<id>.json`.
    pub files_url: String,
    /// Taken by a refresh while it writes the cache.
    pub writing: Mutex<()>,
}

impl Backend {
    /// The user's folders and the real HTTP client. `None` when the OS tells no home folder.
    pub fn native() -> Option<Self> {
        let paths = platform::paths::Paths::discover()?;
        Some(Self::new(
            Arc::new(Http::same_host()),
            paths.online_presets_dir(),
            INDEX_URL.into(),
            FILES_URL.into(),
        ))
    }

    pub fn new(
        transport: Arc<dyn Transport + Send + Sync>,
        dir: PathBuf,
        index_url: String,
        files_url: String,
    ) -> Self {
        Self {
            transport,
            cache: Cache::new(dir),
            index_url,
            files_url,
            writing: Mutex::default(),
        }
    }

    pub fn file_url(&self, commit: &str, entry: &IndexEntry) -> String {
        format!("{}/{commit}/presets/{}.json", self.files_url, entry.id)
    }
}

pub struct Env {
    pub backend: Arc<Backend>,
    post: Post,
    spawn: Spawn,
    now: Box<dyn Fn() -> u64>,
}

impl Env {
    /// Real threads and the real clock.
    pub fn native(backend: Backend, post: Post) -> Self {
        Self::new(
            backend,
            post,
            worker::thread("online-presets"),
            Box::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs())
            }),
        )
    }

    pub fn new(backend: Backend, post: Post, spawn: Spawn, now: Box<dyn Fn() -> u64>) -> Self {
        Self {
            backend: Arc::new(backend),
            post,
            spawn,
            now,
        }
    }

    pub fn now(&self) -> u64 {
        (self.now)()
    }

    /// The index in the cache and when it was fetched. Read on the calling thread: at most 1 MiB from disk.
    pub fn cached_index(&self) -> Option<(Index, u64)> {
        let (json, at) = self.backend.cache.index()?;
        Some((Index::parse(&json).ok()?, at))
    }

    /// The hashes of the files in the cache.
    pub fn stored(&self) -> HashSet<String> {
        self.backend.cache.stored()
    }

    /// The preset of `entry` from the cache, checked. At most 64 KiB from disk.
    pub fn cached(&self, entry: &IndexEntry) -> Option<Preset> {
        job::cached(&self.backend, entry)
    }

    /// [`Env::cached`] of every entry on a worker.
    pub fn load_cached(&self, entries: Vec<IndexEntry>) {
        let backend = self.backend.clone();
        (self.spawn)(worker::job(
            self.post.clone(),
            || Msg::Cached(Vec::new()),
            move || {
                let read = |e: IndexEntry| {
                    let preset = job::cached(&backend, &e);
                    (e, preset)
                };
                Msg::Cached(entries.into_iter().map(read).collect())
            },
        ));
    }

    /// [`job::refresh_index`] on a worker.
    pub fn refresh(&self, round: u64, cancel: Cancel) {
        let (backend, now) = (self.backend.clone(), self.now());
        let outcome = IndexOutcome::Offline;
        (self.spawn)(worker::job(
            self.post.clone(),
            move || Msg::Index { round, outcome },
            move || Msg::Index {
                round,
                outcome: job::refresh_index(&backend, &cancel, now),
            },
        ));
    }

    /// [`job::download`] on a worker. Progress goes out when the whole percent changes.
    pub fn download(&self, round: u64, entry: IndexEntry, commit: String, cancel: Cancel) {
        let (backend, post) = (self.backend.clone(), self.post.clone());
        let report = move |entry: IndexEntry, result| Msg::Downloaded {
            round,
            entry: Box::new(entry),
            result: Box::new(result),
        };
        let started = entry.clone();
        (self.spawn)(worker::job(
            self.post.clone(),
            move || report(started, Err(Failure::Damaged)),
            move || {
                let mut last = u8::MAX;
                let result =
                    job::download(&backend, &entry, &commit, &cancel, &mut |done, total| {
                        let pct = (done * 100).checked_div(total).unwrap_or(0).min(100) as u8;
                        if pct != last {
                            last = pct;
                            post(Msg::Progress {
                                round,
                                id: entry.id.clone(),
                                pct,
                            });
                        }
                    });
                report(entry, result)
            },
        ));
    }
}
