//! `switches index`: `switches/index.json` from the checked files (`docs/SWITCHES.md` A4.1).
//!
//! The index is a pure function of the files, except `generated` and `commit`. Those two are kept
//! from the old index when no entry changed, so a run that changes nothing writes nothing.

use led_core::{
    switch_index::{Index, IndexEntry},
    switches::SwitchFile,
};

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
    if old.is_some_and(|old| old.same_switches(&sorted)) {
        return Ok(None);
    }
    let (generated, commit) = stamp()?;
    Ok(Some(Index {
        generated,
        commit,
        ..sorted
    }))
}

/// `2026-12-20T10:12:00Z` from Unix seconds.
pub fn utc_timestamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days since 1970-01-01 to a civil date (H. Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps() {
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc_timestamp(1_000_000_000), "2001-09-09T01:46:40Z");
    }
}
