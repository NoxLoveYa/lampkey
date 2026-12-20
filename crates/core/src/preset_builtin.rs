//! The presets embedded in the app (`docs/PRESETS.md` §1): a subset of the files in the repo's
//! `presets/` folder, compiled in with `include_str!`. They work offline and the online list hides
//! their ids. `cargo xtask presets check` keeps them valid, within [`BUILTIN_LIMIT`], and listed
//! in the folder.

use crate::preset::PresetId;

/// All built-ins together, in bytes.
pub const BUILTIN_LIMIT: usize = 8 * 1024;

/// `(id, file)`, in the order the app lists them. To add one, add the file under `presets/` and a row here.
const FILES: [(&str, &str); 6] = [
    (
        "profile/aurora",
        include_str!("../../../presets/profile/aurora.json"),
    ),
    (
        "profile/wasd-focus",
        include_str!("../../../presets/profile/wasd-focus.json"),
    ),
    (
        "effect/ember-ripple",
        include_str!("../../../presets/effect/ember-ripple.json"),
    ),
    (
        "effect/ocean-wave",
        include_str!("../../../presets/effect/ocean-wave.json"),
    ),
    (
        "effect/sunset",
        include_str!("../../../presets/effect/sunset.json"),
    ),
    (
        "effect/movement-keys",
        include_str!("../../../presets/effect/movement-keys.json"),
    ),
];

/// The built-in presets: their ids and file text, ready for `Preset::parse`.
pub fn builtin() -> Vec<(PresetId, &'static str)> {
    FILES
        .iter()
        .map(|(id, json)| (id.parse().expect("a built-in id is valid"), *json))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::preset::{Kind, ONLINE_PRESET_LIMIT, Preset};

    #[test]
    fn built_ins_are_valid_shareable_presets_of_both_kinds() {
        let all = builtin();
        assert_eq!(all.len(), FILES.len());
        for (id, json) in &all {
            let preset = Preset::parse(json, ONLINE_PRESET_LIMIT)
                .unwrap_or_else(|e| panic!("{id} does not parse: {e}"));
            preset
                .validate_for_sharing()
                .unwrap_or_else(|e| panic!("{id} is not shareable: {e}"));
            assert_eq!(preset.kind, id.kind(), "{id}: kind and folder differ");
        }
        for kind in Kind::ALL {
            assert!(all.iter().any(|(id, _)| id.kind() == kind), "no {kind:?}");
        }
        let ids: BTreeSet<_> = all.iter().map(|(id, _)| id).collect();
        assert_eq!(ids.len(), all.len(), "an id is listed twice");
    }

    #[test]
    fn built_ins_fit_the_embedded_budget() {
        let total: usize = builtin().iter().map(|(_, json)| json.len()).sum();
        assert!(total <= BUILTIN_LIMIT, "{total} bytes");
    }
}
