//! The effects as the screens name them (`docs/DESIGN.md` 5.6 and 6): one row per effect, grouped by kind.
//!
//! A scene is dropped by removing it from `scenes!` in `led-core`: its row here is then ignored. A new scene needs a
//! row (the test says which). Scene names and sentences are the scene's own.

use std::sync::LazyLock;

use led_core::{EffectKind, EffectSpec, Scene};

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

/// How an effect is shown on a card: its picture loops every 3 seconds, and it has one moment to say what it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    /// Instead of its own speed, for one that would be dark most of the loop.
    pub speed: Option<f32>,
    /// Some keys from close up. Otherwise the whole keyboard, for all whose picture is as wide as the board.
    pub close: bool,
}

/// An answer to a key is over long before the loop: slower, one follows the other.
const TYPING_SPEED: f32 = 0.25;
/// One breath in a loop: it takes 2.6 seconds at speed 1.
const BREATH: f32 = 2.6 / 3.0;
/// The effects that need a speed of their own.
const SPEEDS: [(&str, f32); 7] = [
    ("ripple", 0.35),
    ("star_field", 1.5),
    ("comet", 0.35),
    ("tide", 1.5),
    ("fireflies", 0.35),
    ("snake", 3.0),
    ("vines", 1.5),
];
/// Shown from close up though they do not react to typing: single keys, or the same all over the board.
const CLOSE: [&str; 13] = [
    "breathing",
    "spectrum",
    "night_sky",
    "lava_lamp",
    "embers",
    "candles",
    "pool_light",
    "rain",
    "snowfall",
    "plankton",
    "oil_slick",
    "slime_cells",
    "fireflies",
];
/// Shown whole though they react to typing: their answer to a key goes across the board.
const WIDE: [&str; 9] = [
    "ripple",
    "supernova",
    "gravity_well",
    "warp",
    "water_drop",
    "tidal_pull",
    "shockwave",
    "portal",
    "dominoes",
];

/// The card of an effect. One that no list here names has a rule: close up on the keys when it reacts to typing.
pub fn card(spec: &EffectSpec) -> Card {
    let kind = spec.kind();
    let id = effect(kind).map_or("", |e| e.id);
    let typing = kind.needs_input();
    let own = SPEEDS.iter().find(|(of, _)| *of == id).map(|p| p.1);
    Card {
        speed: match spec {
            // Two breaths have time to show two colours.
            EffectSpec::Breathing { colors, .. } => Some(BREATH * colors.len().clamp(1, 2) as f32),
            _ => own.or(typing.then_some(TYPING_SPEED)),
        },
        close: if typing {
            !WIDE.contains(&id)
        } else {
            CLOSE.contains(&id)
        },
    }
}
fn scene(id: &str) -> Option<Scene> {
    Scene::ALL
        .iter()
        .copied()
        .find(|s| serde_json::to_value(s).is_ok_and(|v| v == id))
}

/// Every effect, kind by kind.
pub fn all() -> Vec<Effect> {
    // Every card asks for its effect, and looking a scene up by its name in files is slow.
    static ALL: LazyLock<Vec<Effect>> = LazyLock::new(list);
    ALL.clone()
}

fn list() -> Vec<Effect> {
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
    fn the_lists_of_the_cards_name_rows() {
        let ids: Vec<&str> = (BASICS.iter().map(|b| b.1))
            .chain(SCENES.iter().flat_map(|s| s.1.iter().copied()))
            .collect();
        let named = (SPEEDS.iter().map(|p| p.0)).chain(CLOSE).chain(WIDE);
        for id in named {
            assert!(ids.contains(&id), "no effect is called {id}");
        }
    }

    #[test]
    fn rows_carry_the_words_of_the_design() {
        let still = effect(EffectKind::Static).unwrap();
        assert_eq!((still.name, still.group), ("Still", Group::Basics));
        for effect in all() {
            let EffectKind::Scene(scene) = effect.kind else {
                continue;
            };
            let words = (scene.label(), scene.description(), scene.needs_input());
            assert_eq!((effect.name, effect.sentence, effect.typing), words);
            assert_ne!(effect.group, Group::Basics);
        }
    }
}
