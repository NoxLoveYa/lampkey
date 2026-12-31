//! The blocking work of the online presets (`docs/PRESETS.md` §3): fetch the index, download one file. Both run on a
//! worker (`work.rs`); nothing here touches the UI. A [`Failure`] is a state the screen shows in plain words.

use std::{
    collections::HashSet,
    sync::{PoisonError, atomic::Ordering},
};

use catalog::{FetchError, fetch};
use led_core::{
    preset::{ONLINE_PRESET_LIMIT, Preset, PresetError},
    preset_index::{DownloadError, INDEX_LIMIT, Index, IndexEntry},
};

use super::work::Backend;
use crate::sdk::backend::{Cancel, Cancellable};

/// Why a preset is not on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The network did not answer: nothing is wrong with the preset.
    Offline,
    /// Wrong size, hash, text or content: nothing was kept.
    Damaged,
    TooLarge,
    /// The file needs a newer Lampkey (`app` is the version it names, when it names one).
    Newer(Option<String>),
}

impl Failure {
    /// The sentence the detail card shows.
    pub fn text(&self) -> String {
        match self {
            Failure::Offline => "Not downloaded yet".into(),
            Failure::Damaged => "This preset is damaged. Try again later.".into(),
            Failure::TooLarge => "This preset is too large to use.".into(),
            Failure::Newer(Some(app)) => format!("Needs a newer Lampkey ({app})."),
            Failure::Newer(None) => "Needs a newer Lampkey.".into(),
        }
    }

    /// The word at the right of the row.
    pub fn state(&self) -> &'static str {
        match self {
            Failure::Offline => "Not downloaded",
            Failure::Damaged => "Damaged",
            Failure::TooLarge => "Too large",
            Failure::Newer(_) => "Needs a newer Lampkey",
        }
    }
}

/// How a refresh of the index ended.
#[derive(Debug)]
pub enum IndexOutcome {
    /// A good index, stored in the cache at `at` (unix seconds).
    Fresh { index: Box<Index>, at: u64 },
    /// No answer from the server.
    Offline,
    /// The answer is too large, not an index, or of a newer schema: the cached one stays.
    Unreadable,
    /// The server has no index (404): there are no online presets yet. Not an error.
    Missing,
}

/// Fetches `index.json`. A good one is stored with the time and the files it no longer lists are deleted. A refresh
/// that was cancelled writes nothing: a newer one may have written already.
pub fn refresh_index(backend: &Backend, cancel: &Cancel, now: u64) -> IndexOutcome {
    // The turn to write the cache, `None` once cancelled. Asked inside the turn, so no newer one is written over.
    let turn = || {
        let turn = backend
            .writing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        (!cancel.load(Ordering::Relaxed)).then_some(turn)
    };
    let transport = Cancellable {
        inner: backend.transport.as_ref(),
        cancel: cancel.clone(),
    };
    let mut bytes = Vec::new();
    match fetch(
        &transport,
        &backend.index_url,
        INDEX_LIMIT as u64,
        &mut bytes,
        &mut |_| {},
    ) {
        Ok(_) => {}
        Err(FetchError::NotFound) => {
            // No list any more: the cached one and its files must not come back when the view opens again.
            if let Some(_turn) = turn() {
                backend.cache.clear_index();
                backend.cache.prune(&HashSet::new());
            }
            return IndexOutcome::Missing;
        }
        Err(FetchError::TooLarge { .. } | FetchError::NotHttps(_)) => {
            return IndexOutcome::Unreadable;
        }
        Err(FetchError::Network(_) | FetchError::Io(_)) => return IndexOutcome::Offline,
    }
    let Some((text, index, skipped)) = String::from_utf8(bytes).ok().and_then(|text| {
        let (index, skipped) = Index::parse_counting(&text).ok()?;
        Some((text, index, skipped))
    }) else {
        return IndexOutcome::Unreadable;
    };
    if skipped > 0 {
        log::warn!("{skipped} online presets need a newer Lampkey");
    }
    if let Some(_turn) = turn() {
        if let Err(e) = backend.cache.store_index(&text, now) {
            // The list still shows; the next start fetches again.
            log::warn!("cannot keep the online preset list: {e}");
        }
        let keep = index.presets.iter().map(|e| e.sha256.as_str()).collect();
        backend.cache.prune(&keep);
    }
    IndexOutcome::Fresh {
        index: Box::new(index),
        at: now,
    }
}

/// The preset of `entry` from the cache, when its file is there and still passes the check.
pub fn cached(backend: &Backend, entry: &IndexEntry) -> Option<Preset> {
    let bytes = backend.cache.file(&entry.sha256)?;
    entry.check_download(&bytes).ok()
}

/// The preset of `entry`: the cache, else the file pinned to `commit`. Checked (size, hash, content) before it is
/// kept or returned. `progress(done, total)` runs after each chunk.
pub fn download(
    backend: &Backend,
    entry: &IndexEntry,
    commit: &str,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Preset, Failure> {
    if let Some(preset) = cached(backend, entry) {
        return Ok(preset);
    }
    let transport = Cancellable {
        inner: backend.transport.as_ref(),
        cancel: cancel.clone(),
    };
    let limit = entry.size.min(ONLINE_PRESET_LIMIT) as u64;
    let mut bytes = Vec::new();
    fetch(
        &transport,
        &backend.file_url(commit, entry),
        limit,
        &mut bytes,
        &mut |done| progress(done, entry.size as u64),
    )
    .map_err(|e| match e {
        // Over the size the index names, which is itself within the limit: the file is not the one listed.
        FetchError::TooLarge { .. } if entry.size < ONLINE_PRESET_LIMIT => Failure::Damaged,
        FetchError::TooLarge { .. } => Failure::TooLarge,
        FetchError::Network(_) | FetchError::Io(_) => Failure::Offline,
        // Listed, but not there, or not an https address: the list and the files do not agree.
        FetchError::NotFound | FetchError::NotHttps(_) => Failure::Damaged,
    })?;
    let preset = entry.check_download(&bytes).map_err(|e| match e {
        DownloadError::TooLarge { .. } => Failure::TooLarge,
        DownloadError::Preset(PresetError::Newer { app }) => Failure::Newer(app),
        _ => Failure::Damaged,
    })?;
    if let Err(e) = backend.cache.store_file(&entry.sha256, &bytes) {
        log::warn!("cannot keep the preset {}: {e}", entry.id);
    }
    Ok(preset)
}
