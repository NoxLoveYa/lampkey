//! The presets embedded in the app (`docs/PRESETS.md` §1): a subset of the files in the repo's
//! `presets/` folder, compiled in with `include_str!`. They work offline and the online list hides
//! their ids. `cargo xtask presets check` keeps them valid, within [`BUILTIN_LIMIT`], and listed
//! in the folder.

use crate::preset::PresetId;

/// All built-ins together, in bytes.
pub const BUILTIN_LIMIT: usize = 16 * 1024;

/// `(id, file)`, in the order the app lists them (the effect presets by effect, as `docs/PRESETS.md` §1.1). To add
/// one, add the file under `presets/` and a row here.
const FILES: [(&str, &str); 33] = [
    (
        "profile/aurora",
        include_str!("../../../presets/profile/aurora.json"),
    ),
    (
        "profile/wasd-focus",
        include_str!("../../../presets/profile/wasd-focus.json"),
    ),
    (
        "profile/movement-keys",
        include_str!("../../../presets/profile/movement-keys.json"),
    ),
    (
        "profile/ember-ripple",
        include_str!("../../../presets/profile/ember-ripple.json"),
    ),
    (
        "profile/ice-ripple",
        include_str!("../../../presets/profile/ice-ripple.json"),
    ),
    (
        "profile/toxic-ripple",
        include_str!("../../../presets/profile/toxic-ripple.json"),
    ),
    (
        "profile/plasma-ripple",
        include_str!("../../../presets/profile/plasma-ripple.json"),
    ),
    (
        "profile/afterglow",
        include_str!("../../../presets/profile/afterglow.json"),
    ),
    (
        "profile/neon-trail",
        include_str!("../../../presets/profile/neon-trail.json"),
    ),
    (
        "profile/embers",
        include_str!("../../../presets/profile/embers.json"),
    ),
    (
        "profile/frost",
        include_str!("../../../presets/profile/frost.json"),
    ),
    (
        "effect/rainbow",
        include_str!("../../../presets/effect/rainbow.json"),
    ),
    (
        "effect/ocean-wave",
        include_str!("../../../presets/effect/ocean-wave.json"),
    ),
    (
        "effect/synthwave",
        include_str!("../../../presets/effect/synthwave.json"),
    ),
    (
        "effect/aurora",
        include_str!("../../../presets/effect/aurora.json"),
    ),
    (
        "effect/wildfire",
        include_str!("../../../presets/effect/wildfire.json"),
    ),
    (
        "effect/glacier",
        include_str!("../../../presets/effect/glacier.json"),
    ),
    (
        "effect/forest",
        include_str!("../../../presets/effect/forest.json"),
    ),
    (
        "effect/candy",
        include_str!("../../../presets/effect/candy.json"),
    ),
    (
        "effect/sunset",
        include_str!("../../../presets/effect/sunset.json"),
    ),
    (
        "effect/warm-white",
        include_str!("../../../presets/effect/warm-white.json"),
    ),
    (
        "effect/cool-white",
        include_str!("../../../presets/effect/cool-white.json"),
    ),
    (
        "effect/dusk",
        include_str!("../../../presets/effect/dusk.json"),
    ),
    (
        "effect/lagoon",
        include_str!("../../../presets/effect/lagoon.json"),
    ),
    (
        "effect/cyber",
        include_str!("../../../presets/effect/cyber.json"),
    ),
    (
        "effect/calm-blue",
        include_str!("../../../presets/effect/calm-blue.json"),
    ),
    (
        "effect/heartbeat",
        include_str!("../../../presets/effect/heartbeat.json"),
    ),
    (
        "effect/pastel-breath",
        include_str!("../../../presets/effect/pastel-breath.json"),
    ),
    (
        "effect/glowing-coal",
        include_str!("../../../presets/effect/glowing-coal.json"),
    ),
    (
        "effect/spectrum",
        include_str!("../../../presets/effect/spectrum.json"),
    ),
    (
        "effect/pastel-cycle",
        include_str!("../../../presets/effect/pastel-cycle.json"),
    ),
    (
        "effect/neon-cycle",
        include_str!("../../../presets/effect/neon-cycle.json"),
    ),
    (
        "effect/deep-sea",
        include_str!("../../../presets/effect/deep-sea.json"),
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
    fn the_effect_presets_are_the_ones_the_lighting_menu_promises() {
        use crate::effect::{EffectKind, EffectSpec};

        let effects: Vec<Preset> = builtin()
            .iter()
            .filter(|(id, _)| id.kind() == Kind::Effect)
            .map(|(_, json)| Preset::parse(json, ONLINE_PRESET_LIMIT).unwrap())
            .collect();
        let count = |kind: EffectKind| {
            effects
                .iter()
                .filter(|p| p.layers[0].effect.kind() == kind)
                .count()
        };
        for (kind, n) in [
            (EffectKind::Wave, 8),
            (EffectKind::Static, 6),
            (EffectKind::Breathing, 4),
            (EffectKind::Spectrum, 4),
            // These need a base below them, so their presets are whole looks.
            (EffectKind::Ripple, 0),
            (EffectKind::Fade, 0),
            (EffectKind::Paint, 0),
        ] {
            assert_eq!(count(kind), n, "{kind:?}");
        }
        // A new Wave or Spectrum layer equals its preset, so the menu names it instead of "Custom".
        for kind in [EffectKind::Wave, EffectKind::Spectrum] {
            let fresh = EffectSpec::default_for(kind);
            let first = effects
                .iter()
                .find(|p| p.layers[0].effect.kind() == kind)
                .unwrap();
            assert_eq!(first.layers[0].effect, fresh, "{kind:?}");
        }
        for p in &effects {
            assert_eq!(p.meta.author.as_deref(), Some("led-setter"), "{}", p.name);
            assert!(
                !p.meta.tags.is_empty() && p.meta.tags.len() <= 3,
                "{}",
                p.name
            );
            assert!(p.meta.description.is_some(), "{}", p.name);
        }
    }

    #[test]
    fn built_ins_fit_the_embedded_budget() {
        let total: usize = builtin().iter().map(|(_, json)| json.len()).sum();
        assert!(total <= BUILTIN_LIMIT, "{total} bytes");
    }
}
