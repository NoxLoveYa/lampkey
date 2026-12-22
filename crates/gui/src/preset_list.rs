//! What the strip and the Presets page read of a preset (`docs/DESIGN.md` 5.1 and 5.7): the strip's twelve, search,
//! moods, whether it fits the keyboard, and the line of its card.

use std::collections::BTreeSet;

use led_core::{
    KeyId, Layer, Layout,
    preset::{Kind, Preset},
    preset_index::IndexEntry,
    profile_file::PROFILE_SCHEMA,
};

pub const WARM_WHITE: &str = "effect/warm-white";

/// The presets of the strip, by their id in `presets/index.json`. All are built in, so they need no network.
pub const STRIP: [&str; 12] = [
    "effect/candy",
    "profile/aurora",
    "effect/wildfire",
    "effect/glacier",
    "effect/synthwave",
    "profile/wasd-focus",
    "effect/ocean-wave",
    "effect/rainbow",
    "effect/sunset",
    "effect/deep-sea",
    "effect/ember-ripple",
    WARM_WHITE,
];

/// The strip's cards: the preset in use first when it is not one of the twelve.
pub fn strip(in_use: Option<&str>) -> Vec<&str> {
    let extra = in_use.filter(|key| !key.is_empty() && !STRIP.contains(key));
    extra.into_iter().chain(STRIP).collect()
}

/// A built-in preset by its index id.
pub fn built_in(id: &str) -> Option<Preset> {
    led_core::preset_builtin::builtin()
        .into_iter()
        .find(|(found, _)| found.to_string() == id)
        .and_then(|(_, json)| Preset::parse(json, led_core::preset::ONLINE_PRESET_LIMIT).ok())
}

/// "Warm white": in use after the last look is deleted, and the start of a new look.
pub fn warm_white() -> Preset {
    built_in(WARM_WHITE).expect("Warm white is built in")
}

/// What the page reads of a preset, on disk or only in the online index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub kind: Kind,
    pub name: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub tags: Vec<String>,
    /// Painted keys and keys of masks.
    pub keys: BTreeSet<KeyId>,
    pub typing: bool,
    /// The most colours one layer has.
    pub colors: usize,
    /// Made by a newer led-setter: its version, empty when unknown.
    pub needs: Option<String>,
}

impl Card {
    pub fn of(preset: &Preset) -> Self {
        Self {
            kind: preset.kind,
            name: preset.name.clone(),
            description: preset.meta.description.clone(),
            author: preset.meta.author.clone(),
            tags: preset.meta.tags.clone(),
            keys: preset.used_keys(),
            typing: preset.layers.iter().any(Layer::needs_input),
            colors: preset
                .layers
                .iter()
                .filter_map(|l| l.effect.colors().map(<[_]>::len))
                .max()
                .unwrap_or(0),
            needs: None,
        }
    }

    /// An online preset that is not downloaded: the index has no layers, so typing is what its tags say.
    pub fn of_index(entry: &IndexEntry) -> Self {
        let newer = entry.schema > PROFILE_SCHEMA;
        Self {
            kind: entry.kind,
            name: entry.name.clone(),
            description: entry.description.clone(),
            author: entry.author.clone(),
            tags: entry.tags.clone(),
            keys: entry.keys.iter().copied().collect(),
            typing: entry.tags.iter().any(|t| t == "reactive"),
            colors: entry.colors.len(),
            needs: newer.then(|| {
                let version = entry.app.as_deref().unwrap_or_default();
                version.trim_start_matches("led-setter-").to_owned()
            }),
        }
    }

    /// Painted keys `layout` does not have.
    pub fn missing(&self, layout: &Layout) -> usize {
        let have: std::collections::HashSet<KeyId> = layout.keys.iter().map(|k| k.id).collect();
        self.keys.iter().filter(|k| !have.contains(k)).count()
    }

    /// Without a keyboard everything fits.
    pub fn fits(&self, layout: Option<&Layout>) -> bool {
        layout.is_none_or(|l| self.missing(l) == 0)
    }

    /// Search over name, description and author.
    pub fn found(&self, search: &str) -> bool {
        let needle = search.trim().to_lowercase();
        [
            Some(&self.name),
            self.description.as_ref(),
            self.author.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|text| text.to_lowercase().contains(&needle))
    }
}

/// The mood chips besides "All".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Warm,
    Cool,
    Colourful,
    Typing,
}

impl Mood {
    pub const ALL: [Mood; 5] = [
        Mood::Calm,
        Mood::Warm,
        Mood::Cool,
        Mood::Colourful,
        Mood::Typing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mood::Calm => "Calm",
            Mood::Warm => "Warm",
            Mood::Cool => "Cool",
            Mood::Colourful => "Colourful",
            Mood::Typing => "Reacts to typing",
        }
    }

    pub fn has(self, card: &Card) -> bool {
        let tagged = |tag: &str| card.tags.iter().any(|t| t == tag);
        match self {
            Mood::Calm => tagged("calm"),
            Mood::Warm => tagged("warm"),
            Mood::Cool => tagged("cool"),
            // No tag says it: the bright categories, or a layer of many colours (the rainbows).
            Mood::Colourful => {
                tagged("neon") || tagged("pastel") || tagged("colorful") || card.colors >= 5
            }
            Mood::Typing => card.typing,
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

/// First match wins.
pub fn card_line(card: &Card, on_keyboard: bool, layout: Option<&Layout>) -> CardLine {
    let missing = layout.map_or(0, |l| card.missing(l));
    if let Some(version) = &card.needs {
        CardLine::Needs(version.clone())
    } else if on_keyboard {
        CardLine::OnKeyboard
    } else if missing > 0 {
        CardLine::KeysNeedPlace(missing)
    } else {
        let text = card.description.as_ref().or(card.author.as_ref());
        CardLine::Text(text.cloned().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(strip(Some("effect/frost"))[0], "effect/frost");
    }

    #[test]
    fn search_and_moods() {
        let candy = card("effect/candy");
        assert!(candy.found(" CAND") && candy.found("led-setter") && candy.found(""));
        assert!(!candy.found("zzz"));
        assert!(Mood::Colourful.has(&candy) && Mood::Colourful.has(&card("effect/rainbow")));
        assert!(!Mood::Colourful.has(&card(WARM_WHITE)) && Mood::Warm.has(&card(WARM_WHITE)));
        assert!(Mood::Typing.has(&card("effect/frost")) && !Mood::Typing.has(&candy));
    }

    #[test]
    fn the_card_line_takes_the_first_that_applies() {
        let mut card = card("profile/wasd-focus");
        let mut small = crate::sample::ansi_60(false);
        let description = card.description.clone().unwrap();
        assert_eq!(card_line(&card, false, None), CardLine::Text(description));
        small.keys.clear();
        let missing = card.keys.len();
        assert!(!card.fits(Some(&small)) && card.fits(None));
        assert_eq!(
            card_line(&card, false, Some(&small)),
            CardLine::KeysNeedPlace(missing)
        );
        assert_eq!(card_line(&card, true, Some(&small)), CardLine::OnKeyboard);
        card.needs = Some("0.4".into());
        assert_eq!(
            card_line(&card, true, Some(&small)),
            CardLine::Needs("0.4".into())
        );
    }
}
