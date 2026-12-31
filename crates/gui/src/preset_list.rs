//! What the strip and the Presets page read of a preset (`docs/DESIGN.md` 5.1 and 5.7): the strip's twelve, its facts,
//! and the tags that have a word on screen.

use led_core::{
    APP_VERSION, ProfileId, Role,
    preset::{Kind, Preset, effect_kind_of_type},
    preset_index::IndexEntry,
    preset_motion::Motion,
};

use crate::{LayerRole, hue::Hues, roles};

pub const WARM_WHITE: &str = "effect/warm-white";

/// The presets of the strip, by their id in `presets/index.json`. All are built in, so they need no network.
pub const STRIP: [&str; 12] = [
    "profile/lava-lamp-retro",
    "profile/aurora",
    "profile/water-drop-ink",
    "profile/candles-vigil",
    "profile/ice-ripple",
    "profile/galaxy-tide",
    "profile/typing-heat-thermal",
    "effect/sunset",
    "profile/plankton-bay",
    "profile/festival-night",
    "profile/wasd-focus",
    WARM_WHITE,
];

/// The strip's cards: the preset in use first when it is not one of the twelve.
pub fn strip(in_use: Option<&str>) -> Vec<&str> {
    let extra = in_use.filter(|key| !key.is_empty() && !STRIP.contains(key));
    extra.into_iter().chain(STRIP).collect()
}

/// A built-in preset by its index id.
pub fn built_in(id: &str) -> Option<Preset> {
    let json = led_core::preset_builtin::builtin_text(id)?;
    Preset::parse(json, led_core::preset::ONLINE_PRESET_LIMIT).ok()
}

/// "Warm white": in use after the last look is deleted, and the start of a new look.
pub fn warm_white() -> Preset {
    built_in(WARM_WHITE).expect("Warm white is built in")
}

/// What the page reads of a preset, on disk or only in the online index.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub kind: Kind,
    pub name: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub tags: Vec<String>,
    /// The effects of its layers, as the screens name them, each once.
    pub effects: Vec<String>,
    pub motion: Motion,
    /// What it is made of, from the ground up; empty when the online list does not say.
    pub parts: Vec<LayerRole>,
    /// It has no base: it is made to lie on a look (`roles::lies_over`).
    pub over: bool,
    pub hues: Hues,
    /// Made by a newer Lampkey: its version, empty when unknown.
    pub needs: Option<String>,
}

impl Card {
    pub fn of(preset: &Preset) -> Self {
        let id = ProfileId::new("preset").expect("a valid id");
        let mut effects = Vec::new();
        for layer in &preset.layers {
            let name = layer.effect.kind().label().to_owned();
            if !effects.contains(&name) {
                effects.push(name);
            }
        }
        Self {
            kind: preset.kind,
            name: preset.name.clone(),
            description: preset.meta.description.clone(),
            author: preset.meta.author.clone(),
            tags: preset.meta.tags.clone(),
            effects,
            motion: preset.motion(),
            parts: roles::made_of(&preset.layers),
            over: roles::lies_over(&preset.layers),
            hues: Hues::of(&preset.profile(id).summary().colors),
            needs: None,
        }
    }

    /// An online preset that is not downloaded. An index from before it told how a preset moves has only its tags.
    pub fn of_index(entry: &IndexEntry) -> Self {
        let effect = entry.effect.as_deref().and_then(effect_kind_of_type);
        let role = effect.map(|kind| kind.role());
        let tagged = |tag: &str| entry.tags.iter().any(|t| t == tag);
        Self {
            kind: entry.kind,
            name: entry.name.clone(),
            description: entry.description.clone(),
            author: entry.author.clone(),
            tags: entry.tags.clone(),
            effects: effect
                .map(|kind| kind.label().to_owned())
                .into_iter()
                .collect(),
            motion: entry.motion.unwrap_or(if tagged("reactive") {
                Motion::Reacts
            } else if tagged("animated") || tagged("ambient") {
                Motion::Moves
            } else {
                Motion::Still
            }),
            parts: role.map(roles::of).into_iter().collect(),
            over: matches!(role, Some(Role::Animated | Role::Reactive)),
            hues: Hues::of(&entry.colors),
            needs: entry.needs_newer_app().then(|| {
                let version = entry.app.as_deref().unwrap_or_default();
                above_this(version)
            }),
        }
    }

    pub fn typing(&self) -> bool {
        self.motion == Motion::Reacts
    }

    /// Whether the search finds it by its name, description, author, a tag or an effect.
    pub fn found(&self, search: &str) -> bool {
        self.words().contains(&search.trim().to_lowercase())
    }

    /// All the search looks at, in lower case, a line each.
    pub fn words(&self) -> String {
        let texts: Vec<&str> = [
            Some(&self.name),
            self.description.as_ref(),
            self.author.as_ref(),
        ]
        .into_iter()
        .flatten()
        .chain(&self.tags)
        .chain(&self.effects)
        .map(String::as_str)
        .collect();
        texts.join("\n").to_lowercase()
    }
}

/// The tags that have a word on screen, in this order: under a preset, and to choose from when one is shared. Others
/// are only found by the search.
pub const TAGS: [(&str, &str); 8] = [
    ("calm", "Calm"),
    ("warm", "Warm"),
    ("cool", "Cool"),
    ("neon", "Neon"),
    ("pastel", "Pastel"),
    ("colourful", "Colourful"),
    ("dark", "Dark"),
    ("gaming", "Gaming"),
];

/// The version of `app` as a person says it, when it is above this one: a preset can need a newer Lampkey and not say
/// which.
pub fn above_this(app: &str) -> String {
    let parts = |version: &str| -> Vec<u32> {
        let parts = plain_version(version).split('.');
        parts.map(|p| p.parse().unwrap_or(0)).collect()
    };
    let version = plain_version(app);
    // Text of a stranger: a version is short.
    let sound = version.len() <= 12 && version.chars().all(|c| c.is_ascii_digit() || c == '.');
    if sound && parts(app) > parts(APP_VERSION) {
        version.to_owned()
    } else {
        String::new()
    }
}

/// "1.4" of `led-setter-1.4.0`, as `meta.app` has it.
pub fn plain_version(app: &str) -> &str {
    let version = app.trim_start_matches("led-setter-");
    let short = version.strip_suffix(".0");
    short.filter(|v| v.contains('.')).unwrap_or(version)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn card(id: &str) -> Card {
        Card::of(&built_in(id).unwrap_or_else(|| panic!("no built-in {id}")))
    }

    #[test]
    fn the_strip_is_twelve_built_ins_with_the_one_in_use_in_front() {
        assert_eq!(STRIP.iter().collect::<BTreeSet<_>>().len(), 12);
        for id in STRIP {
            card(id);
        }
        assert_eq!(strip(Some(WARM_WHITE)).len(), 12);
        assert_eq!(strip(Some("")).len(), 12);
        assert_eq!(strip(Some("profile/frost"))[0], "profile/frost");
    }

    #[test]
    fn search_looks_at_the_words_of_a_preset_and_what_it_is_made_of() {
        let candy = card("effect/candy");
        assert!(candy.found(" CAND") && candy.found("Lampkey") && candy.found(""));
        assert!(!candy.found("zzz"));
        assert!(candy.found("pastel") && candy.found("wave"), "tag, effect");
        assert!(card("profile/frost").typing() && !candy.typing());
    }

    #[test]
    fn a_version_is_said_short() {
        assert_eq!(plain_version("led-setter-1.4.0"), "1.4");
        assert_eq!(plain_version("1.4.2"), "1.4.2");
        assert_eq!(plain_version("2.0"), "2.0");
        assert_eq!(plain_version(""), "");
        assert_eq!(above_this("led-setter-99.4.0"), "99.4");
        assert_eq!(above_this(APP_VERSION), "");
        assert_eq!(above_this("led-setter-99<b>"), "");
    }

    #[test]
    fn an_index_entry_moves_as_it_says_or_else_by_its_tags() {
        let motion = |tag: &str, said: Option<&str>| {
            let entry: IndexEntry = serde_json::from_value(serde_json::json!({
                "id": "effect/x", "kind": "effect", "name": "X", "tags": [tag], "schema": 2,
                "size": 1, "sha256": "", "colors": [], "frame": "", "motion": said
            }))
            .unwrap();
            Card::of_index(&entry).motion
        };
        assert_eq!(motion("animated", None), Motion::Moves);
        assert_eq!(motion("ambient", None), Motion::Moves);
        assert_eq!(motion("reactive", None), Motion::Reacts);
        assert_eq!(motion("calm", None), Motion::Still);
        assert_eq!(motion("reactive", Some("still")), Motion::Still);
    }
}
