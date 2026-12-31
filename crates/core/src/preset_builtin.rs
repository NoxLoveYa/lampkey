//! The presets embedded in the app (`docs/PRESETS.md` §1): a subset of the files in the repo's
//! `presets/` folder, compiled in with `include_str!`. They work offline and the online list hides
//! their ids. `cargo xtask presets check` keeps them valid, within [`BUILTIN_LIMIT`], and listed
//! in the folder.

use crate::preset::PresetId;

/// All built-ins together, in bytes.
pub const BUILTIN_LIMIT: usize = 128 * 1024;

/// Each id with the day it was added and the text of its file.
macro_rules! files {
    ($($id:literal => $added:literal),+ $(,)?) => {
        &[$(($id, $added, include_str!(concat!("../../../presets/", $id, ".json")))),+]
    };
}

/// `(id, date added, file)`, in the order the app lists them: the looks, then the effect presets. In each, the
/// presets of the plain effects first (`docs/PRESETS.md` §1.1), then those of the scenes in the order of
/// `Scene::ALL`, by the scene of the top layer. To add one, add the file under `presets/` and a row here.
/// The other files of `presets/` were shared by users and are not in the app.
const FILES: &[(&str, &str, &str)] = files![
    "profile/aurora" => "2026-12-20",
    "profile/wasd-focus" => "2026-12-20",
    "profile/movement-keys" => "2026-12-22",
    "profile/ember-ripple" => "2026-12-22",
    "profile/ice-ripple" => "2026-12-22",
    "profile/toxic-ripple" => "2026-12-22",
    "profile/plasma-ripple" => "2026-12-22",
    "profile/afterglow" => "2026-12-22",
    "profile/neon-trail" => "2026-12-22",
    "profile/embers" => "2026-12-22",
    "profile/frost" => "2026-12-22",
    "profile/quiet-desk" => "2026-12-23",
    "profile/star-field-drift" => "2026-12-23",
    "profile/star-field-prism" => "2026-12-23",
    "profile/star-field-warp" => "2026-12-23",
    "profile/night-sky-clear" => "2026-12-23",
    "profile/night-sky-fireflies" => "2026-12-23",
    "profile/galaxy-tide" => "2026-12-23",
    "profile/pulsar-beacon" => "2026-12-23",
    "profile/pulsar-lighthouse" => "2026-12-23",
    "profile/rainbow-beacon" => "2026-12-23",
    "profile/meteor-shower-august" => "2026-12-23",
    "profile/meteor-shower-neon" => "2026-12-23",
    "profile/comet-firebrand" => "2026-12-23",
    "profile/comet-ice" => "2026-12-23",
    "profile/comet-in-cloud" => "2026-12-23",
    "profile/magenta-hour" => "2026-12-23",
    "profile/lava-lamp-mint" => "2026-12-23",
    "profile/lava-lamp-retro" => "2026-12-23",
    "profile/lemon-grove" => "2026-12-23",
    "profile/candles-seance" => "2026-12-23",
    "profile/candles-vigil" => "2026-12-23",
    "profile/plasma-storm-sprite" => "2026-12-23",
    "profile/plasma-storm-voltage" => "2026-12-23",
    "profile/tide-lava" => "2026-12-23",
    "profile/tide-shore" => "2026-12-23",
    "profile/rain-neon" => "2026-12-23",
    "profile/rain-window" => "2026-12-23",
    "profile/rainy-shore" => "2026-12-23",
    "profile/stained-rain" => "2026-12-23",
    "profile/moss-and-rain" => "2026-12-23",
    "profile/rain-on-the-platform" => "2026-12-23",
    "profile/snowfall-petals" => "2026-12-23",
    "profile/snowfall-quiet" => "2026-12-23",
    "profile/winter-window" => "2026-12-23",
    "profile/plankton-bay" => "2026-12-23",
    "profile/plankton-koi" => "2026-12-23",
    "profile/dripping-goo-honey" => "2026-12-23",
    "profile/dripping-goo-ooze" => "2026-12-23",
    "profile/dripping-goo-slime" => "2026-12-23",
    "profile/milk-and-honey" => "2026-12-23",
    "profile/jelly-berry" => "2026-12-23",
    "profile/jelly-lime" => "2026-12-23",
    "profile/ink-in-water-red" => "2026-12-23",
    "profile/ink-in-water-three" => "2026-12-23",
    "profile/fireflies-fairy" => "2026-12-23",
    "profile/fireflies-meadow" => "2026-12-23",
    "profile/snake-comet" => "2026-12-23",
    "profile/snake-garden" => "2026-12-23",
    "profile/sahara-noon" => "2026-12-23",
    "profile/carrara" => "2026-12-23",
    "profile/malachite" => "2026-12-23",
    "profile/highland" => "2026-12-23",
    "profile/first-light" => "2026-12-23",
    "profile/magenta-sash" => "2026-12-23",
    "profile/silk-road" => "2026-12-23",
    "profile/two-sashes" => "2026-12-23",
    "profile/ghost-carp" => "2026-12-23",
    "profile/koi-and-lotus" => "2026-12-23",
    "profile/buttercup-field" => "2026-12-23",
    "profile/luna-moths" => "2026-12-23",
    "profile/grandfather-clock" => "2026-12-23",
    "profile/negative-swing" => "2026-12-23",
    "profile/total-eclipse" => "2026-12-23",
    "profile/eclipse-reef" => "2026-12-23",
    "profile/harbour-lights" => "2026-12-23",
    "profile/opening-night" => "2026-12-23",
    "profile/basement-tape" => "2026-12-23",
    "profile/organ-loft" => "2026-12-23",
    "profile/last-train-home" => "2026-12-23",
    "profile/water-drop-ink" => "2026-12-23",
    "profile/water-drop-oil" => "2026-12-23",
    "profile/water-drop-still" => "2026-12-23",
    "profile/splash-zone" => "2026-12-23",
    "profile/jelly-poke-midnight" => "2026-12-23",
    "profile/jelly-poke-raspberry" => "2026-12-23",
    "profile/beach" => "2026-12-23",
    "profile/jelly-plate" => "2026-12-23",
    "profile/sticky-goo-bubblegum" => "2026-12-23",
    "profile/sticky-goo-honey" => "2026-12-23",
    "profile/sticky-goo-slime" => "2026-12-23",
    "profile/slime-lab" => "2026-12-23",
    "profile/ink-bloom-blue" => "2026-12-23",
    "profile/ink-bloom-marbled" => "2026-12-23",
    "profile/gingham" => "2026-12-23",
    "profile/rainbow-ink" => "2026-12-23",
    "profile/porcelain" => "2026-12-23",
    "profile/x-ray" => "2026-12-23",
    "profile/paint-splat-fight" => "2026-12-23",
    "profile/paint-splat-lacquer" => "2026-12-23",
    "profile/cut-paper" => "2026-12-23",
    "profile/bubble-blower-fizz" => "2026-12-23",
    "profile/bubble-blower-soap" => "2026-12-23",
    "profile/frost-crystals-amethyst" => "2026-12-23",
    "profile/frost-crystals-window" => "2026-12-23",
    "profile/fluorite" => "2026-12-23",
    "profile/star-yume" => "2026-12-23",
    "profile/vines-night" => "2026-12-23",
    "profile/vines-rose" => "2026-12-23",
    "profile/orchid-house" => "2026-12-23",
    "profile/typing-heat-iron" => "2026-12-23",
    "profile/typing-heat-thermal" => "2026-12-23",
    "profile/infrared" => "2026-12-23",
    "profile/radium-dial" => "2026-12-23",
    "profile/firefly-swarm-marsh" => "2026-12-23",
    "profile/firefly-swarm-summer" => "2026-12-23",
    "profile/footprints-lantern" => "2026-12-23",
    "profile/footprints-snow" => "2026-12-23",
    "profile/moon-dunes" => "2026-12-23",
    "profile/negative-steps" => "2026-12-23",
    "profile/tidal-pull-lava" => "2026-12-23",
    "profile/tidal-pull-spring" => "2026-12-23",
    "profile/dwarf-over-blue" => "2026-12-23",
    "profile/supernova-dwarf" => "2026-12-23",
    "profile/supernova-giant" => "2026-12-23",
    "profile/gravity-well-horizon" => "2026-12-23",
    "profile/gravity-well-undertow" => "2026-12-23",
    "profile/violet-sinkhole" => "2026-12-23",
    "profile/constellation-chart" => "2026-12-23",
    "profile/constellation-city" => "2026-12-23",
    "profile/constellation-night" => "2026-12-23",
    "profile/stars-at-last-light" => "2026-12-23",
    "profile/deep-sky" => "2026-12-23",
    "profile/warp-drive" => "2026-12-23",
    "profile/warp-light" => "2026-12-23",
    "profile/meteor-strike-ice" => "2026-12-23",
    "profile/meteor-strike-lava" => "2026-12-23",
    "profile/scorched-ground" => "2026-12-23",
    "profile/impact-on-ash" => "2026-12-23",
    "profile/fireworks-gold" => "2026-12-23",
    "profile/fireworks-year" => "2026-12-23",
    "profile/gold-over-dusk" => "2026-12-23",
    "profile/festival-night" => "2026-12-23",
    "profile/sparks-fountain" => "2026-12-23",
    "profile/sparks-grinder" => "2026-12-23",
    "profile/poke-the-fire" => "2026-12-23",
    "profile/lightning-coil" => "2026-12-23",
    "profile/lightning-storm" => "2026-12-23",
    "profile/storm-clouds" => "2026-12-23",
    "profile/bass-cut" => "2026-12-23",
    "profile/bass-floor" => "2026-12-23",
    "profile/shockwave-bass" => "2026-12-23",
    "profile/shockwave-front" => "2026-12-23",
    "profile/portal-gates" => "2026-12-23",
    "profile/portal-well" => "2026-12-23",
    "profile/trapdoor-floor" => "2026-12-23",
    "profile/dominoes-chain" => "2026-12-23",
    "profile/dominoes-ivory" => "2026-12-23",
    "profile/brass-band" => "2026-12-23",
    "profile/canyon-at-dawn" => "2026-12-23",
    "profile/echo-canyon" => "2026-12-23",
    "profile/echo-sonar" => "2026-12-23",
    "profile/yellow-raincoat" => "2026-12-23",
    "profile/velvet-lining" => "2026-12-23",
    "profile/after-hours" => "2026-12-23",
    "profile/toy-bricks" => "2026-12-23",
    "profile/peacock" => "2026-12-23",
    "profile/cherry-fan" => "2026-12-23",
    "profile/home-and-away" => "2026-12-23",
    "effect/rainbow" => "2026-12-20",
    "effect/ocean-wave" => "2026-12-20",
    "effect/synthwave" => "2026-12-20",
    "effect/aurora" => "2026-12-20",
    "effect/wildfire" => "2026-12-20",
    "effect/glacier" => "2026-12-20",
    "effect/forest" => "2026-12-20",
    "effect/candy" => "2026-12-20",
    "effect/sunset" => "2026-12-20",
    "effect/warm-white" => "2026-12-20",
    "effect/cool-white" => "2026-12-20",
    "effect/dusk" => "2026-12-20",
    "effect/lagoon" => "2026-12-20",
    "effect/cyber" => "2026-12-20",
    "effect/calm-blue" => "2026-12-20",
    "effect/heartbeat" => "2026-12-20",
    "effect/pastel-breath" => "2026-12-20",
    "effect/glowing-coal" => "2026-12-20",
    "effect/spectrum" => "2026-12-20",
    "effect/pastel-cycle" => "2026-12-20",
    "effect/neon-cycle" => "2026-12-20",
    "effect/deep-sea" => "2026-12-20",
    "effect/nebula-abyss" => "2026-12-23",
    "effect/nebula-ember" => "2026-12-23",
    "effect/nebula-orion" => "2026-12-23",
    "effect/galaxy-andromeda" => "2026-12-23",
    "effect/galaxy-rose" => "2026-12-23",
    "effect/black-hole-cold" => "2026-12-23",
    "effect/black-hole-horizon" => "2026-12-23",
    "effect/solar-wind-gale" => "2026-12-23",
    "effect/solar-wind-polar" => "2026-12-23",
    "effect/fire-gas" => "2026-12-23",
    "effect/fire-hearth" => "2026-12-23",
    "effect/fire-witch" => "2026-12-23",
    "effect/embers-campfire" => "2026-12-23",
    "effect/embers-forge" => "2026-12-23",
    "effect/pool-light-lantern" => "2026-12-23",
    "effect/pool-light-noon" => "2026-12-23",
    "effect/aurora-curtains-north" => "2026-12-23",
    "effect/aurora-curtains-red" => "2026-12-23",
    "effect/slime-cells-coral" => "2026-12-23",
    "effect/slime-cells-culture" => "2026-12-23",
    "effect/oil-slick-copper" => "2026-12-23",
    "effect/oil-slick-street" => "2026-12-23",
    "effect/vortex-deep" => "2026-12-23",
    "effect/vortex-drain" => "2026-12-23",
    "effect/kaleidoscope-glass" => "2026-12-23",
    "effect/kaleidoscope-ice" => "2026-12-23",
];

/// How many presets are built in.
pub const BUILTIN_COUNT: usize = FILES.len();

/// The file text of the built-in preset `id`, such as `effect/rainbow`.
pub fn builtin_text(id: &str) -> Option<&'static str> {
    FILES
        .iter()
        .find(|(of, ..)| *of == id)
        .map(|(.., json)| *json)
}

/// The day the built-in preset `id` was added, `2026-12-20`, for "New first". How it moves is
/// [`crate::preset::Preset::motion`] of its file.
pub fn builtin_added(id: &str) -> Option<&'static str> {
    FILES
        .iter()
        .find(|(of, ..)| *of == id)
        .map(|(_, added, _)| *added)
}

/// The built-in presets: their ids and file text, ready for `Preset::parse`.
pub fn builtin() -> Vec<(PresetId, &'static str)> {
    FILES
        .iter()
        .map(|(id, _, json)| (id.parse().expect("a built-in id is valid"), *json))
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
            assert_eq!(p.meta.author.as_deref(), Some("Lampkey"), "{}", p.name);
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
    fn built_ins_that_an_older_version_cannot_read_name_the_one_they_need() {
        for (id, json) in builtin() {
            let file: serde_json::Value = serde_json::from_str(json).unwrap();
            let needs = match file["schema"].as_u64().unwrap() {
                5 => "1.1.0",
                6 => "1.3.0",
                _ => continue,
            };
            assert_eq!(file["meta"]["app"], needs, "{id}");
        }
    }

    #[test]
    fn every_built_in_has_the_day_it_was_added() {
        for (id, _) in builtin() {
            let added = builtin_added(&id.to_string()).unwrap();
            assert!(crate::index_file::valid_date(added), "{id}: {added}");
        }
        assert_eq!(builtin_added("profile/no-such-preset"), None);
    }

    #[test]
    fn built_ins_fit_the_embedded_budget() {
        let total: usize = builtin().iter().map(|(_, json)| json.len()).sum();
        assert!(total <= BUILTIN_LIMIT, "{total} bytes");
    }
}
