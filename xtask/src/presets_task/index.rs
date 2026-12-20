//! `presets index`: `presets/index.json` from the checked files (`docs/PRESETS.md` Â§3).
//!
//! The index is a pure function of the files, except `generated` and `commit`. Those two are kept
//! from the old index when no entry changed, so a run that changes nothing writes nothing.

use led_core::preset_index::{Index, IndexEntry};

use super::{
    check::Checked,
    frame,
    layouts::{self, REFERENCE_LAYOUT},
};

/// One entry per file, with its thumbnail frame, sorted by id (by [`Index::new`]).
pub fn build(files: &[Checked]) -> Result<Vec<IndexEntry>, String> {
    let reference = layouts::load(REFERENCE_LAYOUT).ok_or("the reference layout is missing")?;
    files
        .iter()
        .map(|c| {
            let layout = match &c.preset.layout {
                Some(l) => {
                    layouts::load(&l.id).ok_or_else(|| format!("{}: unknown layout", c.id))?
                }
                None => reference.clone(),
            };
            let colors = frame::render(&c.preset, &layout);
            IndexEntry::new(c.id.clone(), &c.preset, &c.bytes, &colors)
                .map_err(|e| format!("{}: {e}", c.id))
        })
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
    if old.is_some_and(|old| old.same_presets(&sorted)) {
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
    use crate::presets_task::{check::check, source::SourceFile};

    const WAVE: &str = r##"{ "schema": 2, "kind": "effect", "name": "Wave", "brightness": 1.0,
        "layers": [ { "effect": { "type": "wave", "colors": ["#ff0000", "#0000ff"] } } ] }"##;
    const RIPPLE: &str = r##"{ "schema": 2, "kind": "effect", "name": "Ring", "brightness": 1.0,
        "layers": [ { "effect": { "type": "ripple", "colors": ["#ffffff", "#0000ff"] } } ] }"##;
    const PAINT: &str = r##"{ "schema": 2, "kind": "profile", "name": "Home", "brightness": 1.0,
        "layout": { "id": "wooting/60he-ansi" },
        "layers": [ { "effect": { "type": "paint", "keys": { "KeyW": "#ff0000" } } },
                    { "effect": { "type": "static", "colors": ["#000010"] } } ] }"##;

    fn entries(files: &[(&str, &str)]) -> Vec<IndexEntry> {
        let files: Vec<SourceFile> = files
            .iter()
            .map(|(path, json)| SourceFile {
                path: (*path).into(),
                bytes: json.as_bytes().to_vec(),
            })
            .collect();
        let (good, problems) = check(&files, &[]);
        assert!(problems.is_empty(), "{problems:?}");
        build(&good).unwrap()
    }

    fn stamp(n: &str) -> impl FnOnce() -> Result<(String, String), String> {
        let (generated, commit) = (
            format!("2026-12-20T10:12:0{n}Z"),
            format!("{n}f3c0000000000000000000000000000000000a1"),
        );
        move || Ok((generated, commit))
    }

    #[test]
    fn index_is_valid_sorted_and_the_same_for_the_same_files() {
        let files = [
            ("profile/home.json", PAINT),
            ("effect/wave.json", WAVE),
            ("effect/ring.json", RIPPLE),
        ];
        let first = merge(entries(&files), None, stamp("1")).unwrap().unwrap();
        first.validate().unwrap();
        let ids: Vec<String> = first.presets.iter().map(|e| e.id.to_string()).collect();
        assert_eq!(ids, ["effect/ring", "effect/wave", "profile/home"]);

        let reversed = [files[2], files[1], files[0]];
        let second = merge(entries(&reversed), None, stamp("1"))
            .unwrap()
            .unwrap();
        assert_eq!(first.to_json().unwrap(), second.to_json().unwrap());
        assert_eq!(Index::parse(&first.to_json().unwrap()).unwrap(), first);
    }

    #[test]
    fn frames_have_one_color_per_key_of_the_source_layout() {
        let list = entries(&[("profile/home.json", PAINT), ("effect/wave.json", WAVE)]);
        let keys = |id: &str| layouts::load(id).unwrap().keys.len();
        let by_id = |id: &str| list.iter().find(|e| e.id.to_string() == id).unwrap();
        assert_eq!(
            by_id("profile/home").frame_colors().len(),
            keys("wooting/60he-ansi")
        );
        assert_eq!(
            by_id("effect/wave").frame_colors().len(),
            keys(REFERENCE_LAYOUT)
        );
        assert_eq!(by_id("profile/home").keys.len(), 1);
    }

    #[test]
    fn reactive_effects_show_one_press_and_still_effects_do_not() {
        let list = entries(&[("effect/ring.json", RIPPLE), ("effect/wave.json", WAVE)]);
        let lit = |id: &str| {
            let e = list.iter().find(|e| e.id.to_string() == id).unwrap();
            e.frame_colors()
                .iter()
                .filter(|c| **c != led_core::Rgb::BLACK)
                .count()
        };
        assert!(
            lit("effect/ring") > 0,
            "the ripple of the press is in the frame"
        );
        assert!(lit("effect/ring") < layouts::load(REFERENCE_LAYOUT).unwrap().keys.len());
        assert!(lit("effect/wave") > 0);
    }

    #[test]
    fn a_run_that_changes_nothing_keeps_the_old_index() {
        let files = [("effect/wave.json", WAVE), ("effect/ring.json", RIPPLE)];
        let old = merge(entries(&files), None, stamp("1")).unwrap().unwrap();
        let again = merge(entries(&files), Some(&old), || panic!("stamp must not run")).unwrap();
        assert!(again.is_none(), "same presets, nothing to write");
    }

    #[test]
    fn a_changed_file_gets_a_new_stamp() {
        let old = merge(entries(&[("effect/wave.json", WAVE)]), None, stamp("1"))
            .unwrap()
            .unwrap();
        let edited = WAVE.replace("#0000ff", "#00ff00");
        let new = merge(
            entries(&[("effect/wave.json", &edited)]),
            Some(&old),
            stamp("2"),
        )
        .unwrap()
        .expect("the file changed");
        assert_eq!(new.generated, "2026-12-20T10:12:02Z");
        assert!(new.commit.starts_with("2f3c"));
        new.validate().unwrap();

        let more = merge(
            entries(&[("effect/wave.json", WAVE), ("effect/ring.json", RIPPLE)]),
            Some(&old),
            stamp("3"),
        )
        .unwrap();
        assert!(more.is_some(), "a new file");
        let fewer = merge(Vec::new(), Some(&old), stamp("4")).unwrap();
        assert!(fewer.is_some(), "a removed file");
    }

    #[test]
    fn timestamps_are_utc_iso() {
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc_timestamp(1_700_000_000), "2023-11-14T22:13:20Z");
    }
}
