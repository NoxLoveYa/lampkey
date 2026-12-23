//! What the strip and the Presets page read of a preset (`docs/DESIGN.md` 5.1 and 5.7): the strip's twelve, search,
//! moods, and the line of its card.

use led_core::{
    Layer, Role,
    preset::{Kind, Preset, effect_kind_of_type},
    preset_index::IndexEntry,
};

use crate::{LayerRole, roles};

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
    pub typing: bool,
    /// Something in it moves without a key press.
    pub moves: bool,
    /// What it is made of, from the ground up; empty when the online list does not say.
    pub parts: Vec<LayerRole>,
    /// It has no base: it is made to lie on a look (`roles::lies_over`).
    pub over: bool,
    /// The most colours one layer has.
    pub colors: usize,
    /// Made by a newer led-setter: its version, empty when unknown.
    pub needs: Option<String>,
}

impl Card {
    pub fn of(preset: &Preset) -> Self {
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
            typing: preset.layers.iter().any(Layer::needs_input),
            moves: roles::moves(&preset.layers),
            parts: roles::made_of(&preset.layers),
            over: roles::lies_over(&preset.layers),
            colors: preset
                .layers
                .iter()
                .filter_map(|l| l.effect.colors().map(<[_]>::len))
                .max()
                .unwrap_or(0),
            needs: None,
        }
    }

    /// An online preset that is not downloaded: the index has no layers, so typing and motion are what its tags say.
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
            typing: tagged("reactive"),
            moves: tagged("animated") || tagged("ambient"),
            parts: role.map(roles::of).into_iter().collect(),
            over: matches!(role, Some(Role::Animated | Role::Reactive)),
            colors: entry.colors.len(),
            needs: entry.needs_newer_app().then(|| {
                let version = entry.app.as_deref().unwrap_or_default();
                version.trim_start_matches("led-setter-").to_owned()
            }),
        }
    }

    /// Search over name, description, author, tags and effects.
    pub fn found(&self, search: &str) -> bool {
        let needle = search.trim().to_lowercase();
        [
            Some(&self.name),
            self.description.as_ref(),
            self.author.as_ref(),
        ]
        .into_iter()
        .flatten()
        .chain(&self.tags)
        .chain(&self.effects)
        .any(|text| text.to_lowercase().contains(&needle))
    }
}

/// The moods of the filter menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Warm,
    Cool,
    Colourful,
}

impl Mood {
    pub const ALL: [Mood; 4] = [Mood::Calm, Mood::Warm, Mood::Cool, Mood::Colourful];

    pub fn label(self) -> &'static str {
        match self {
            Mood::Calm => "Calm",
            Mood::Warm => "Warm",
            Mood::Cool => "Cool",
            Mood::Colourful => "Colourful",
        }
    }

    pub fn has(self, card: &Card) -> bool {
        let tagged = |tag: &str| card.tags.iter().any(|t| t == tag);
        match self {
            Mood::Calm => tagged("calm"),
            Mood::Warm => tagged("warm"),
            Mood::Cool => tagged("cool"),
            // Besides the tag, the bright categories and a layer of many colours (the rainbows) count.
            Mood::Colourful => {
                tagged("neon") || tagged("pastel") || tagged("colourful") || card.colors >= 5
            }
        }
    }
}

/// The line under a card's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardLine {
    /// "Needs led-setter 0.4 or newer" (empty: "a newer led-setter"); Use is disabled.
    Needs(String),
    /// The button becomes Customise.
    OnKeyboard,
    /// "7 keys need a place".
    KeysNeedPlace(usize),
    /// The description, or the author.
    Text(String),
}

/// First match wins. `homeless`: the painted keys this keyboard has no place for (`presets::to_map`).
pub fn card_line(card: &Card, on_keyboard: bool, homeless: usize) -> CardLine {
    if let Some(version) = &card.needs {
        CardLine::Needs(version.clone())
    } else if on_keyboard {
        CardLine::OnKeyboard
    } else if homeless > 0 {
        CardLine::KeysNeedPlace(homeless)
    } else {
        let author = || card.author.as_ref().map(|by| format!("By {by}"));
        CardLine::Text(card.description.clone().or_else(author).unwrap_or_default())
    }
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
    fn search_and_moods() {
        let candy = card("effect/candy");
        assert!(candy.found(" CAND") && candy.found("led-setter") && candy.found(""));
        assert!(!candy.found("zzz"));
        assert!(candy.found("pastel") && candy.found("wave"), "tag, effect");
        assert!(Mood::Colourful.has(&candy) && Mood::Colourful.has(&card("effect/rainbow")));
        assert!(!Mood::Colourful.has(&card(WARM_WHITE)) && Mood::Warm.has(&card(WARM_WHITE)));
        assert!(card("profile/frost").typing && !candy.typing);
    }

    #[test]
    fn an_index_entry_moves_by_its_tags() {
        let moves = |tag: &str| {
            let entry: IndexEntry = serde_json::from_value(serde_json::json!({
                "id": "effect/x", "kind": "effect", "name": "X", "tags": [tag], "schema": 2,
                "size": 1, "sha256": "", "colors": [], "frame": ""
            }))
            .unwrap();
            Card::of_index(&entry).moves
        };
        assert!(moves("animated") && moves("ambient"));
        assert!(!moves("calm"));
    }

    #[test]
    fn the_card_line_takes_the_first_that_applies() {
        let mut card = card("profile/wasd-focus");
        let description = card.description.clone().unwrap();
        assert_eq!(card_line(&card, false, 0), CardLine::Text(description));
        assert_eq!(card_line(&card, false, 7), CardLine::KeysNeedPlace(7));
        assert_eq!(card_line(&card, true, 7), CardLine::OnKeyboard);
        card.needs = Some("0.4".into());
        assert_eq!(card_line(&card, true, 7), CardLine::Needs("0.4".into()));
        card.needs = None;
        card.description = None;
        assert_eq!(
            card_line(&card, false, 0),
            CardLine::Text("By led-setter".into())
        );
    }
}
