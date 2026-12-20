//! Stable, keyboard-independent key identity.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

macro_rules! named_keys {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        /// Key name from the W3C UI Events `code` table (`KeyW`, `Space`, `IntlBackslash`, ...),
        /// plus extras. The name is the same on ANSI, ISO and JIS boards; the layout decides where
        /// the key sits. Serialized as that text, so it also works as a JSON map key.
        ///
        /// ISO notes: the key left of `KeyZ` is `IntlBackslash`; the key next to Enter is `Backslash`.
        /// The L-shaped ISO Enter is `Enter`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum KeyId {
            $($(#[$doc])* $name,)*
            /// Cell `n` of a generic grid (row-major), for boards with an unknown model. Text `Grid17`.
            Grid(u16),
        }

        impl KeyId {
            /// Every named key, in declaration order.
            pub const NAMED: &'static [KeyId] = &[$(KeyId::$name,)*];

            fn named_str(self) -> Option<&'static str> {
                match self {
                    $(KeyId::$name => Some(stringify!($name)),)*
                    KeyId::Grid(_) => None,
                }
            }
        }
    };
}

named_keys! {
    Escape,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    PrintScreen, ScrollLock, Pause,
    Backquote,
    Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    Minus, Equal, Backspace,
    Insert, Home, PageUp,
    Tab,
    KeyQ, KeyW, KeyE, KeyR, KeyT, KeyY, KeyU, KeyI, KeyO, KeyP,
    BracketLeft, BracketRight, Backslash,
    Delete, End, PageDown,
    CapsLock,
    KeyA, KeyS, KeyD, KeyF, KeyG, KeyH, KeyJ, KeyK, KeyL,
    Semicolon, Quote, Enter,
    ShiftLeft,
    /// ISO: the extra key left of `KeyZ`.
    IntlBackslash,
    KeyZ, KeyX, KeyC, KeyV, KeyB, KeyN, KeyM,
    Comma, Period, Slash,
    ShiftRight,
    ArrowUp, ArrowLeft, ArrowDown, ArrowRight,
    ControlLeft, MetaLeft, AltLeft,
    Space,
    /// Split space bar: left half. A layout has either `Space` or these two.
    SpaceLeft,
    /// Split space bar: right half.
    SpaceRight,
    AltRight, MetaRight, ContextMenu, ControlRight,
    Fn,
    NumLock,
    Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    NumpadDivide, NumpadMultiply, NumpadSubtract, NumpadAdd, NumpadEnter, NumpadDecimal,
    /// JIS: the `\ ろ` key left of the right shift.
    IntlRo,
    /// JIS: the `¥` key.
    IntlYen,
    /// JIS: 変換.
    Convert,
    /// JIS: 無変換.
    NonConvert,
    /// JIS: カタカナひらがな.
    KanaMode,
    MediaPlayPause, MediaStop, MediaTrackNext, MediaTrackPrevious,
    AudioVolumeMute, AudioVolumeUp, AudioVolumeDown,
    /// Vendor-specific extra keys (profile or mode switches) that have no standard name.
    Vendor1, Vendor2, Vendor3, Vendor4,
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.named_str() {
            Some(name) => f.write_str(name),
            None => match self {
                KeyId::Grid(n) => write!(f, "Grid{n}"),
                _ => unreachable!("named keys have a name"),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown key name {0:?}")]
pub struct ParseKeyIdError(String);

impl FromStr for KeyId {
    type Err = ParseKeyIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Some(key) = Self::NAMED
            .iter()
            .copied()
            .find(|k| k.named_str() == Some(s))
        {
            return Ok(key);
        }
        // `Grid7` only; "Grid07" or "Grid+7" would give one key two names.
        s.strip_prefix("Grid")
            .and_then(|n| n.parse::<u16>().ok().filter(|v| v.to_string() == n))
            .map(KeyId::Grid)
            .ok_or_else(|| ParseKeyIdError(s.chars().take(32).collect()))
    }
}

impl Serialize for KeyId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for KeyId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashSet};

    use super::*;

    #[test]
    fn every_named_key_roundtrips_and_names_are_unique() {
        let mut seen = HashSet::new();
        for &key in KeyId::NAMED {
            let text = key.to_string();
            assert!(seen.insert(text.clone()), "{text} listed twice");
            assert_eq!(text.parse::<KeyId>().unwrap(), key);
            let json = serde_json::to_string(&key).unwrap();
            assert_eq!(serde_json::from_str::<KeyId>(&json).unwrap(), key);
        }
        assert!(KeyId::NAMED.len() > 120, "full-size boards need this many");
    }

    #[test]
    fn grid_keys_roundtrip_and_reject_alias_spellings() {
        assert_eq!(KeyId::Grid(17).to_string(), "Grid17");
        assert_eq!("Grid17".parse::<KeyId>().unwrap(), KeyId::Grid(17));
        assert_eq!("Grid0".parse::<KeyId>().unwrap(), KeyId::Grid(0));
        for bad in [
            "Grid",
            "Grid017",
            "Grid+1",
            "Grid-1",
            "Grid65536",
            "grid1",
            "Keyw",
            "",
        ] {
            assert!(bad.parse::<KeyId>().is_err(), "{bad:?} must fail");
        }
    }

    #[test]
    fn works_as_json_map_key() {
        let map = BTreeMap::from([(KeyId::KeyW, 1), (KeyId::Space, 2), (KeyId::Grid(3), 3)]);
        let json = serde_json::to_string(&map).unwrap();
        assert!(json.contains("\"KeyW\":1") && json.contains("\"Grid3\":3"));
        assert_eq!(
            serde_json::from_str::<BTreeMap<KeyId, i32>>(&json).unwrap(),
            map
        );
    }
}
