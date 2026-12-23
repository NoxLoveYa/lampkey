//! The presets embedded in the app (`docs/PRESETS.md` §1): a subset of the files in the repo's
//! `presets/` folder, compiled in with `include_str!`. They work offline and the online list hides
//! their ids. `cargo xtask presets check` keeps them valid, within [`BUILTIN_LIMIT`], and listed
//! in the folder.

use crate::preset::PresetId;

/// All built-ins together, in bytes.
pub const BUILTIN_LIMIT: usize = 128 * 1024;

/// Each id with the text of its file.
macro_rules! files {
    ($($id:literal),+ $(,)?) => {
        &[$(($id, include_str!(concat!("../../../presets/", $id, ".json")))),+]
    };
}

/// `(id, file)`, in the order the app lists them: the looks, then the effect presets. In each, the presets of the
/// plain effects first (`docs/PRESETS.md` §1.1), then those of the scenes in the order of `Scene::ALL`, by the scene
/// of the top layer. To add one, add the file under `presets/` and a row here.
const FILES: &[(&str, &str)] = files![
    "profile/aurora",
    "profile/wasd-focus",
    "profile/movement-keys",
    "profile/ember-ripple",
    "profile/ice-ripple",
    "profile/toxic-ripple",
    "profile/plasma-ripple",
    "profile/afterglow",
    "profile/neon-trail",
    "profile/embers",
    "profile/frost",
    "profile/quiet-desk",
    "profile/star-field-drift",
    "profile/star-field-prism",
    "profile/star-field-warp",
    "profile/night-sky-clear",
    "profile/night-sky-fireflies",
    "profile/galaxy-tide",
    "profile/pulsar-beacon",
    "profile/pulsar-lighthouse",
    "profile/rainbow-beacon",
    "profile/meteor-shower-august",
    "profile/meteor-shower-neon",
    "profile/comet-firebrand",
    "profile/comet-ice",
    "profile/comet-in-cloud",
    "profile/magenta-hour",
    "profile/lava-lamp-mint",
    "profile/lava-lamp-retro",
    "profile/lemon-grove",
    "profile/candles-seance",
    "profile/candles-vigil",
    "profile/plasma-storm-sprite",
    "profile/plasma-storm-voltage",
    "profile/tide-lava",
    "profile/tide-shore",
    "profile/rain-neon",
    "profile/rain-window",
    "profile/rainy-shore",
    "profile/stained-rain",
    "profile/moss-and-rain",
    "profile/rain-on-the-platform",
    "profile/snowfall-petals",
    "profile/snowfall-quiet",
    "profile/winter-window",
    "profile/plankton-bay",
    "profile/plankton-koi",
    "profile/dripping-goo-honey",
    "profile/dripping-goo-ooze",
    "profile/dripping-goo-slime",
    "profile/milk-and-honey",
    "profile/jelly-berry",
    "profile/jelly-lime",
    "profile/ink-in-water-red",
    "profile/ink-in-water-three",
    "profile/fireflies-fairy",
    "profile/fireflies-meadow",
    "profile/snake-comet",
    "profile/snake-garden",
    "profile/sahara-noon",
    "profile/carrara",
    "profile/malachite",
    "profile/highland",
    "profile/first-light",
    "profile/magenta-sash",
    "profile/silk-road",
    "profile/two-sashes",
    "profile/ghost-carp",
    "profile/koi-and-lotus",
    "profile/buttercup-field",
    "profile/luna-moths",
    "profile/grandfather-clock",
    "profile/negative-swing",
    "profile/total-eclipse",
    "profile/eclipse-reef",
    "profile/harbour-lights",
    "profile/opening-night",
    "profile/basement-tape",
    "profile/organ-loft",
    "profile/last-train-home",
    "profile/water-drop-ink",
    "profile/water-drop-oil",
    "profile/water-drop-still",
    "profile/splash-zone",
    "profile/jelly-poke-midnight",
    "profile/jelly-poke-raspberry",
    "profile/beach",
    "profile/jelly-plate",
    "profile/sticky-goo-bubblegum",
    "profile/sticky-goo-honey",
    "profile/sticky-goo-slime",
    "profile/slime-lab",
    "profile/ink-bloom-blue",
    "profile/ink-bloom-marbled",
    "profile/gingham",
    "profile/rainbow-ink",
    "profile/porcelain",
    "profile/x-ray",
    "profile/paint-splat-fight",
    "profile/paint-splat-lacquer",
    "profile/cut-paper",
    "profile/bubble-blower-fizz",
    "profile/bubble-blower-soap",
    "profile/frost-crystals-amethyst",
    "profile/frost-crystals-window",
    "profile/fluorite",
    "profile/star-yume",
    "profile/vines-night",
    "profile/vines-rose",
    "profile/orchid-house",
    "profile/typing-heat-iron",
    "profile/typing-heat-thermal",
    "profile/infrared",
    "profile/radium-dial",
    "profile/firefly-swarm-marsh",
    "profile/firefly-swarm-summer",
    "profile/footprints-lantern",
    "profile/footprints-snow",
    "profile/moon-dunes",
    "profile/negative-steps",
    "profile/tidal-pull-lava",
    "profile/tidal-pull-spring",
    "profile/dwarf-over-blue",
    "profile/supernova-dwarf",
    "profile/supernova-giant",
    "profile/gravity-well-horizon",
    "profile/gravity-well-undertow",
    "profile/violet-sinkhole",
    "profile/constellation-chart",
    "profile/constellation-city",
    "profile/constellation-night",
    "profile/stars-at-last-light",
    "profile/deep-sky",
    "profile/warp-drive",
    "profile/warp-light",
    "profile/meteor-strike-ice",
    "profile/meteor-strike-lava",
    "profile/scorched-ground",
    "profile/impact-on-ash",
    "profile/fireworks-gold",
    "profile/fireworks-year",
    "profile/gold-over-dusk",
    "profile/festival-night",
    "profile/sparks-fountain",
    "profile/sparks-grinder",
    "profile/poke-the-fire",
    "profile/lightning-coil",
    "profile/lightning-storm",
    "profile/storm-clouds",
    "profile/bass-cut",
    "profile/bass-floor",
    "profile/shockwave-bass",
    "profile/shockwave-front",
    "profile/portal-gates",
    "profile/portal-well",
    "profile/trapdoor-floor",
    "profile/dominoes-chain",
    "profile/dominoes-ivory",
    "profile/brass-band",
    "profile/canyon-at-dawn",
    "profile/echo-canyon",
    "profile/echo-sonar",
    "profile/yellow-raincoat",
    "profile/velvet-lining",
    "profile/after-hours",
    "profile/toy-bricks",
    "profile/peacock",
    "profile/cherry-fan",
    "profile/home-and-away",
    "effect/rainbow",
    "effect/ocean-wave",
    "effect/synthwave",
    "effect/aurora",
    "effect/wildfire",
    "effect/glacier",
    "effect/forest",
    "effect/candy",
    "effect/sunset",
    "effect/warm-white",
    "effect/cool-white",
    "effect/dusk",
    "effect/lagoon",
    "effect/cyber",
    "effect/calm-blue",
    "effect/heartbeat",
    "effect/pastel-breath",
    "effect/glowing-coal",
    "effect/spectrum",
    "effect/pastel-cycle",
    "effect/neon-cycle",
    "effect/deep-sea",
    "effect/nebula-abyss",
    "effect/nebula-ember",
    "effect/nebula-orion",
    "effect/galaxy-andromeda",
    "effect/galaxy-rose",
    "effect/black-hole-cold",
    "effect/black-hole-horizon",
    "effect/solar-wind-gale",
    "effect/solar-wind-polar",
    "effect/fire-gas",
    "effect/fire-hearth",
    "effect/fire-witch",
    "effect/embers-campfire",
    "effect/embers-forge",
    "effect/pool-light-lantern",
    "effect/pool-light-noon",
    "effect/aurora-curtains-north",
    "effect/aurora-curtains-red",
    "effect/slime-cells-coral",
    "effect/slime-cells-culture",
    "effect/oil-slick-copper",
    "effect/oil-slick-street",
    "effect/vortex-deep",
    "effect/vortex-drain",
    "effect/kaleidoscope-glass",
    "effect/kaleidoscope-ice",
];

/// How many presets are built in.
pub const BUILTIN_COUNT: usize = FILES.len();

/// The file text of the built-in preset `id`, such as `effect/rainbow`.
pub fn builtin_text(id: &str) -> Option<&'static str> {
    FILES
        .iter()
        .find(|(of, _)| *of == id)
        .map(|(_, json)| *json)
}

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
    fn built_ins_are_listed_looks_first_then_by_scene() {
        use crate::{Scene, effect::EffectSpec};

        let order: Vec<(bool, usize)> = builtin()
            .iter()
            .map(|(id, json)| {
                let preset = Preset::parse(json, ONLINE_PRESET_LIMIT).unwrap();
                let top = preset.layers.iter().find_map(|l| match l.effect {
                    EffectSpec::Scene { scene, .. } => Scene::ALL.iter().position(|&s| s == scene),
                    _ => None,
                });
                (id.kind() == Kind::Effect, top.map_or(0, |i| i + 1))
            })
            .collect();
        assert!(order.is_sorted(), "{order:?}");
    }

    #[test]
    fn built_ins_that_1_0_0_cannot_read_name_the_version_they_need() {
        for (id, json) in builtin() {
            let file: serde_json::Value = serde_json::from_str(json).unwrap();
            if file["schema"] == 5 {
                assert_eq!(file["meta"]["app"], "1.1.0", "{id}");
            }
        }
    }

    #[test]
    fn built_ins_fit_the_embedded_budget() {
        let total: usize = builtin().iter().map(|(_, json)| json.len()).sum();
        assert!(total <= BUILTIN_LIMIT, "{total} bytes");
    }
}
