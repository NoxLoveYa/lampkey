//! `presets index`: `presets/index.json` from the checked files (`docs/PRESETS.md` Â§3).
//!
//! The index is a pure function of the files, except `generated`, `commit` and the date a preset was added. The
//! first two are kept from the old index when no entry changed, so a run that changes nothing writes nothing. A
//! date comes from the list of built-ins, else from the old index, else it is the day of this run: so a checkout
//! without history (CI's) gives the same dates.

use led_core::{
    preset::builtin_added,
    preset_index::{Index, IndexEntry},
};

use super::{
    check::Checked,
    frame,
    layouts::{self, REFERENCE_LAYOUT},
};
use crate::index_bot;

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
            let mut entry = IndexEntry::new(c.id.clone(), &c.preset, &c.bytes, &colors)
                .map_err(|e| format!("{}: {e}", c.id))?;
            entry.added = builtin_added(&c.id.to_string()).map(str::to_owned);
            Ok(entry)
        })
        .collect()
}

/// The index to write, or `None` when `old` already lists these entries (`generated` and `commit`
/// do not count). `stamp` gives `(generated, commit)` and runs only when there is something to write.
pub fn merge(
    mut entries: Vec<IndexEntry>,
    old: Option<&Index>,
    stamp: impl FnOnce() -> Result<(String, String), String>,
) -> Result<Option<Index>, String> {
    for entry in entries.iter_mut().filter(|e| e.added.is_none()) {
        entry.added = old
            .and_then(|old| old.find(&entry.id))
            .and_then(|old| old.added.clone());
    }
    let sorted = Index::new(String::new(), String::new(), entries);
    let unchanged = old.is_some_and(|old| old.same_presets(&sorted));
    index_bot::stamped(unchanged, stamp, |generated, commit| {
        let mut new = Index {
            generated,
            commit,
            ..sorted
        };
        // A preset nobody has dated is new today. A stamp that is no time stamp is refused by `validate`.
        let today = new.generated.get(..10).map(str::to_owned);
        for entry in &mut new.presets {
            if entry.added.is_none() {
                entry.added.clone_from(&today);
            }
        }
        new
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{folder::SourceFile, presets_task::check::check};

    const WAVE: &str = r##"{ "schema": 2, "kind": "effect", "name": "Wave", "brightness": 1.0,
        "layers": [ { "effect": { "type": "wave", "colors": ["#ff0000", "#0000ff"] } } ] }"##;
    const RIPPLE: &str = r##"{ "schema": 2, "kind": "profile", "name": "Ring", "brightness": 1.0,
        "layers": [ { "effect": { "type": "ripple", "colors": ["#ffffff", "#0000ff"] } },
                    { "effect": { "type": "static", "colors": ["#000010"] } } ] }"##;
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
            ("profile/ring.json", RIPPLE),
        ];
        let first = merge(entries(&files), None, stamp("1")).unwrap().unwrap();
        first.validate().unwrap();
        let ids: Vec<String> = first.presets.iter().map(|e| e.id.to_string()).collect();
        assert_eq!(ids, ["effect/wave", "profile/home", "profile/ring"]);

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
        let list = entries(&[("profile/ring.json", RIPPLE), ("effect/wave.json", WAVE)]);
        let lit = |id: &str| {
            let e = list.iter().find(|e| e.id.to_string() == id).unwrap();
            e.frame_colors()
                .iter()
                .filter(|c| **c != led_core::Rgb::new(0, 0, 0x10))
                .count()
        };
        assert!(
            lit("profile/ring") > 0,
            "the ripple of the press is in the frame"
        );
        assert!(lit("profile/ring") < layouts::load(REFERENCE_LAYOUT).unwrap().keys.len());
        assert!(lit("effect/wave") > 0);
    }

    #[test]
    fn a_run_that_changes_nothing_keeps_the_old_index() {
        let files = [("effect/wave.json", WAVE), ("profile/ring.json", RIPPLE)];
        let old = merge(entries(&files), None, stamp("1")).unwrap().unwrap();
        let again = merge(entries(&files), Some(&old), || panic!("stamp must not run")).unwrap();
        assert!(again.is_none(), "same presets, nothing to write");
    }

    #[test]
    fn a_date_is_kept_and_a_new_preset_gets_today() {
        let old = merge(entries(&[("effect/wave.json", WAVE)]), None, stamp("1"))
            .unwrap()
            .unwrap();
        assert_eq!(old.presets[0].added.as_deref(), Some("2026-12-20"));
        let both = [("effect/wave.json", WAVE), ("profile/ring.json", RIPPLE)];
        let later = || Ok(("2027-01-02T03:04:05Z".into(), "a".repeat(40)));
        let new = merge(entries(&both), Some(&old), later).unwrap().unwrap();
        let added: Vec<_> = new.presets.iter().map(|e| e.added.as_deref()).collect();
        assert_eq!(added, [Some("2026-12-20"), Some("2027-01-02")]);
        // A built-in keeps the day of the app's list, whatever the old index says.
        let id = "profile/aurora";
        let json = led_core::preset_builtin::builtin_text(id).unwrap();
        let file = SourceFile {
            path: "profile/aurora.json".into(),
            bytes: json.as_bytes().to_vec(),
        };
        let (good, problems) = check(&[file], &[(id.parse().unwrap(), json)]);
        assert!(problems.is_empty(), "{problems:?}");
        let built = build(&good).unwrap();
        assert_eq!(built[0].added.as_deref(), builtin_added(id));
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
            entries(&[("effect/wave.json", WAVE), ("profile/ring.json", RIPPLE)]),
            Some(&old),
            stamp("3"),
        )
        .unwrap();
        assert!(more.is_some(), "a new file");
        let fewer = merge(Vec::new(), Some(&old), stamp("4")).unwrap();
        assert!(fewer.is_some(), "a removed file");
    }
}
