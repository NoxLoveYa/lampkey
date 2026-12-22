//! The effects as the screens name them (`docs/DESIGN.md` 5.6 and 6): one row per effect, grouped by kind.
//!
//! A scene is dropped by removing it from `scenes!` in `led-core`: its row here is then ignored. A new scene needs a
//! row (the test says which). Scene names and sentences are the scene's own.

use led_core::{EffectKind, Scene};

/// The kinds of the picker, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Basics,
    Sky,
    Fire,
    Water,
    Shapes,
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::Basics,
        Group::Sky,
        Group::Fire,
        Group::Water,
        Group::Shapes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Group::Basics => "Basics",
            Group::Sky => "Sky",
            Group::Fire => "Fire",
            Group::Water => "Water",
            Group::Shapes => "Shapes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    pub kind: EffectKind,
    /// The name in files: `wave`, `star_field`.
    pub id: &'static str,
    pub name: &'static str,
    pub sentence: &'static str,
    pub group: Group,
    /// "Reacts to typing".
    pub typing: bool,
}

const BASICS: [(EffectKind, &str, &str, &str); 7] = [
    (
        EffectKind::Static,
        "static",
        "Still",
        "One colour, or a still blend.",
    ),
    (
        EffectKind::Paint,
        "paint",
        "Painted keys",
        "Colour keys by hand.",
    ),
    (
        EffectKind::Breathing,
        "breathing",
        "Breathing",
        "All keys swell and fade.",
    ),
    (
        EffectKind::Wave,
        "wave",
        "Wave",
        "Colours roll across the board.",
    ),
    (
        EffectKind::Spectrum,
        "spectrum",
        "Colour cycle",
        "All keys change colour together.",
    ),
    (
        EffectKind::Ripple,
        "ripple",
        "Ripple",
        "Rings spread from each key you press.",
    ),
    (
        EffectKind::Fade,
        "fade",
        "Key fade",
        "Keys you press light up and fade.",
    ),
];

/// Scene ids by kind, in the order of the picker.
const SCENES: [(Group, &[&str]); 4] = [
    (
        Group::Sky,
        &[
            "galaxy",
            "nebula",
            "star_field",
            "aurora_curtains",
            "black_hole",
            "night_sky",
            "comet",
            "meteor_shower",
            "pulsar",
            "solar_wind",
            "supernova",
            "gravity_well",
            "constellation",
            "warp",
            "meteor_strike",
            "lightning",
        ],
    ),
    (
        Group::Fire,
        &[
            "fire",
            "lava_lamp",
            "embers",
            "candles",
            "plasma_storm",
            "typing_heat",
            "fireworks",
            "sparks",
        ],
    ),
    (
        Group::Water,
        &[
            "pool_light",
            "tide",
            "rain",
            "snowfall",
            "plankton",
            "ink_in_water",
            "water_drop",
            "ink_bloom",
            "bubble_blower",
            "frost_crystals",
            "tidal_pull",
        ],
    ),
    (
        Group::Shapes,
        &[
            "oil_slick",
            "kaleidoscope",
            "vortex",
            "jelly",
            "slime_cells",
            "dripping_goo",
            "fireflies",
            "snake",
            "jelly_poke",
            "sticky_goo",
            "paint_splat",
            "vines",
            "firefly_swarm",
            "footprints",
            "shockwave",
            "portal",
            "dominoes",
            "echo",
        ],
    ),
];

fn scene(id: &str) -> Option<Scene> {
    Scene::ALL
        .iter()
        .copied()
        .find(|s| serde_json::to_value(s).is_ok_and(|v| v == id))
}

/// Every effect, kind by kind.
pub fn all() -> Vec<Effect> {
    let basics = BASICS.iter().map(|&(kind, id, name, sentence)| Effect {
        kind,
        id,
        name,
        sentence,
        group: Group::Basics,
        typing: kind.needs_input(),
    });
    let scenes = SCENES.iter().flat_map(|&(group, ids)| {
        ids.iter().filter_map(move |&id| {
            let scene = scene(id)?;
            Some(Effect {
                kind: EffectKind::Scene(scene),
                id,
                name: scene.label(),
                sentence: scene.description(),
                group,
                typing: scene.needs_input(),
            })
        })
    });
    basics.chain(scenes).collect()
}

/// The headings and chips: a kind with no effect has neither.
pub fn groups() -> Vec<(Group, Vec<Effect>)> {
    let effects = all();
    Group::ALL
        .into_iter()
        .map(|group| {
            let of_group = effects.iter().filter(|e| e.group == group).copied();
            (group, of_group.collect::<Vec<_>>())
        })
        .filter(|(_, effects)| !effects.is_empty())
        .collect()
}

pub fn effect(kind: EffectKind) -> Option<Effect> {
    all().into_iter().find(|e| e.kind == kind)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_effect_has_one_row() {
        let listed = all();
        let kinds: HashSet<String> = listed.iter().map(|e| format!("{:?}", e.kind)).collect();
        assert_eq!(kinds.len(), listed.len(), "an effect is listed twice");
        let scenes = Scene::ALL.iter().map(|&s| EffectKind::Scene(s));
        for kind in EffectKind::ALL.into_iter().chain(scenes) {
            assert!(effect(kind).is_some(), "{kind:?} has no row in effect_list");
        }
    }

    #[test]
    fn rows_carry_the_words_of_the_design() {
        let still = effect(EffectKind::Static).unwrap();
        assert_eq!((still.name, still.group), ("Still", Group::Basics));
        let drop = effect(EffectKind::Scene(Scene::WaterDrop)).unwrap();
        assert_eq!(
            (drop.name, drop.group, drop.typing),
            ("Water drop", Group::Water, true)
        );
        assert_eq!(groups().len(), Group::ALL.len());
    }
}
