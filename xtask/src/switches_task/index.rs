//! `switches index`: `switches/index.json` from the checked files (`docs/SWITCHES.md` A4.1).
//!
//! The index is a pure function of the files, except `generated` and `commit`. Those two are kept
//! from the old index when no entry changed, so a run that changes nothing writes nothing.

use led_core::{
    switch_index::{Index, IndexEntry},
    switches::SwitchFile,
};

use crate::index_bot;

/// One entry per file (sorted by id by [`Index::new`]).
pub fn build(files: &[SwitchFile]) -> Result<Vec<IndexEntry>, String> {
    files
        .iter()
        .map(|f| IndexEntry::from_file(f).map_err(|e| format!("{}: {e}", f.id)))
        .collect()
}

/// The index to write, or `None` when `old` already lists these entries (`generated` and `commit`
/// do not count). `stamp` gives `(generated, commit)` and runs only when there is something to write.
pub fn merge(
    entries: Vec<IndexEntry>,
    old: Option<&Index>,
    stamp: impl FnOnce() -> Result<(String, String), String>,
) -> Result<Option<Index>, String> {
    let sorted = Index::new(String::new(), String::new(), entries);
    let unchanged = old.is_some_and(|old| old.same_switches(&sorted));
    index_bot::stamped(unchanged, stamp, |generated, commit| Index {
        generated,
        commit,
        ..sorted
    })
}
