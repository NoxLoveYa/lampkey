//! What the `Fn` layer of a keyboard holds, the profile it is on and what its keys are set to, for the ones that can be
//! asked.

use std::io;

use serde::{Deserialize, Serialize};

use crate::Rgb;

/// How a key of the layer is lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnLight {
    /// The colour the user gave it in the vendor's app.
    Colour(Rgb),
    /// The keyboard keeps no colours for its layers: the colour comes from what the key does.
    Use(FnUse),
}

/// What a key does while `Fn` is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FnUse {
    /// `F1` to `F24`.
    Function,
    /// Home, End, Page Up, Page Down, the mouse.
    Navigate,
    /// The arrows, and `Fn` itself.
    Arrow,
    /// A profile or mode of the keyboard.
    Profile,
    Media,
    Volume,
    Brightness,
    /// A symbol or an emoji.
    Text,
    /// Locks keys.
    Lock,
    /// Any other key: Delete, Print Screen, a letter.
    Other,
}

/// The keys to light while `Fn` is held, by matrix cell `(row, col)` as in [`crate::KeyDef::matrix`]. Where the user
/// chooses the colours, those with one; none at all means that `Fn` changes no light. Elsewhere, those that do
/// something else than without `Fn`.
pub type FnLayer = Vec<((u8, u8), FnLight)>;

/// What a key is set to do without `Fn`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyUse {
    /// The key of the HID keyboard page with this usage.
    Key(u8),
    /// Something else, with a short name for it.
    Named(String),
}

/// The keys as the user has set them, by matrix cell. One that does nothing, or what has no short name, is left out.
pub type KeyMap = Vec<((u8, u8), KeyUse)>;

/// The profile a board is on, as its user made it in the vendor's app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardProfile {
    /// Tells the profiles of a board apart; two of them may have one name.
    pub id: u32,
    /// Empty when the board does not tell it.
    pub name: String,
    /// How far a key goes down before it counts, in hundredths of a millimetre. Single keys may have their own.
    #[serde(default)]
    pub actuation: Option<u16>,
    #[serde(default)]
    pub rapid_trigger: Option<RapidTrigger>,
    /// How far a key goes down again before rapid trigger presses it, in hundredths of a millimetre.
    #[serde(default)]
    pub rapid_press: Option<u16>,
    /// How far it goes up before rapid trigger lets it go, when that is another way than down.
    #[serde(default)]
    pub rapid_release: Option<u16>,
    /// Two keys at least are set to cancel each other out.
    #[serde(default)]
    pub socd: bool,
    /// Keys work as a gamepad, with how far they are down.
    #[serde(default)]
    pub analog: bool,
    /// The board reads its keys faster, and has less light for it.
    #[serde(default)]
    pub tachyon: bool,
    /// What the profile leaves of the light, of 255.
    #[serde(default)]
    pub brightness: Option<u8>,
}

/// Which keys of a profile have rapid trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RapidTrigger {
    Off,
    /// Off, but for keys that have it on their own.
    SomeKeys,
    On,
}

/// What a profile does with its keys, apart from its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileTrait {
    Depth,
    RapidTrigger,
    Socd,
    Analog,
    Tachyon,
    /// It leaves less than the full light.
    Light,
}

/// Hundredths of a millimetre as a number: `0.1`, `1.05`.
fn millimetres(depth: u16) -> String {
    let (whole, rest) = (depth / 100, depth % 100);
    if rest % 10 == 0 {
        format!("{whole}.{}", rest / 10)
    } else {
        format!("{whole}.{rest:02}")
    }
}

impl BoardProfile {
    /// Its name, and `Tachyon` while that mode takes light from the board: `Arrows · Tachyon`. Empty when there is
    /// nothing to say.
    pub fn title(&self) -> String {
        let tachyon = if self.tachyon { "Tachyon" } else { "" };
        let parts = [self.name.as_str(), tachyon].into_iter();
        parts
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }

    /// How much of the light the profile leaves, in percent; `None` for all of it, or when the board does not tell.
    /// The board takes the rest from whatever a program sends, so no program can bring it back.
    pub fn dimmed_to(&self) -> Option<u8> {
        let left = self.brightness.filter(|&b| b < u8::MAX)?;
        // Never "100%" for less than that.
        Some(((u32::from(left) * 100 + 127) / 255).min(99) as u8)
    }

    /// What it has, in a few words each; what is off is not there.
    pub fn traits(&self) -> Vec<(ProfileTrait, String)> {
        let mut traits = Vec::new();
        if let Some(depth) = self.actuation {
            traits.push((ProfileTrait::Depth, format!("{} mm", millimetres(depth))));
        }
        let rapid = match (self.rapid_trigger, self.rapid_press, self.rapid_release) {
            (None | Some(RapidTrigger::Off), ..) => None,
            (Some(RapidTrigger::SomeKeys), ..) => Some("RT some keys".into()),
            (Some(RapidTrigger::On), Some(press), Some(release)) => Some(format!(
                "RT \u{2193}{} \u{2191}{} mm",
                millimetres(press),
                millimetres(release)
            )),
            (Some(RapidTrigger::On), Some(both), None) => {
                Some(format!("RT {} mm", millimetres(both)))
            }
            (Some(RapidTrigger::On), None, _) => Some("RT".into()),
        };
        traits.extend(rapid.map(|text| (ProfileTrait::RapidTrigger, text)));
        for (on, which, text) in [
            (self.socd, ProfileTrait::Socd, "SOCD"),
            (self.analog, ProfileTrait::Analog, "Analog"),
            (self.tachyon, ProfileTrait::Tachyon, "Tachyon"),
        ] {
            if on {
                traits.push((which, text.into()));
            }
        }
        if let Some(percent) = self.dimmed_to() {
            traits.push((ProfileTrait::Light, format!("Light {percent}%")));
        }
        traits
    }

    /// What the board told of it on one line: `Arrows · 0.1 mm · RT 0.1 mm`.
    pub fn summary(&self) -> String {
        let name = Some(self.name.clone()).filter(|name| !name.is_empty());
        let traits = self.traits().into_iter().map(|(_, text)| text);
        name.into_iter()
            .chain(traits)
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }
}

/// What a board tells of the setup its user gave it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySetup {
    pub profile: BoardProfile,
    pub keys: KeyMap,
    /// What the keys do while `Fn` is held; one that is not here does what it does without.
    pub with_fn: KeyMap,
}

/// A HID interface of a vendor that answers questions.
pub trait HidPort {
    /// Sends `question` as a feature report (the report id in front) and gives the first input report, as `ReadFile`
    /// returns it, that `is_answer` takes. Other programs' answers arrive too: `is_answer` must tell them apart.
    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>>;
}

/// How the `Fn` layer and the key map of a vendor's boards are read. It only asks: nothing on the board changes.
#[derive(Debug, Clone, Copy)]
pub struct FnInterface {
    /// Usage page of the interface's top-level collection.
    pub usage_page: u16,
    pub read: fn(&mut dyn HidPort) -> io::Result<FnLayer>,
    pub read_keys: fn(&mut dyn HidPort) -> io::Result<KeySetup>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_is_summed_up_with_what_is_known() {
        let mut profile = BoardProfile {
            name: "Arrows".into(),
            actuation: Some(120),
            rapid_trigger: Some(RapidTrigger::On),
            ..BoardProfile::default()
        };
        assert_eq!(profile.summary(), "Arrows \u{b7} 1.2 mm \u{b7} RT");
        profile.rapid_press = Some(15);
        assert_eq!(profile.summary(), "Arrows \u{b7} 1.2 mm \u{b7} RT 0.15 mm");
        profile.rapid_release = Some(30);
        assert_eq!(
            profile.summary(),
            "Arrows \u{b7} 1.2 mm \u{b7} RT \u{2193}0.15 \u{2191}0.3 mm"
        );
        profile.rapid_trigger = Some(RapidTrigger::SomeKeys);
        assert!(profile.summary().ends_with("RT some keys"));
        profile.actuation = Some(105);
        profile.rapid_trigger = Some(RapidTrigger::Off);
        profile.socd = true;
        assert_eq!(profile.summary(), "Arrows \u{b7} 1.05 mm \u{b7} SOCD");
        let racing = BoardProfile {
            name: "Racing".into(),
            analog: true,
            ..BoardProfile::default()
        };
        assert_eq!(racing.summary(), "Racing \u{b7} Analog");
        profile.tachyon = true;
        assert!(profile.summary().ends_with(" \u{b7} SOCD \u{b7} Tachyon"));
        assert_eq!(profile.title(), "Arrows \u{b7} Tachyon");
        assert_eq!(racing.title(), "Racing");
        for (brightness, left) in [
            (None, None),
            (Some(255), None),
            (Some(254), Some(99)),
            (Some(179), Some(70)),
            (Some(128), Some(50)),
            (Some(0), Some(0)),
        ] {
            profile.brightness = brightness;
            assert_eq!(profile.dimmed_to(), left, "{brightness:?}");
        }
        assert!(profile.summary().ends_with("Tachyon \u{b7} Light 0%"));
        assert_eq!(BoardProfile::default().title(), "");
        assert_eq!(BoardProfile::default().summary(), "");
    }
}
