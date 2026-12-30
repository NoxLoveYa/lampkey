//! What `devices.json` stores per board (`docs/SWITCHES.md` Â§4.3, Â§7), and the form the daemon renders with.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    color::Rgb,
    key::{KeyId, lookup},
    layout::Layout,
    text::valid_text,
};

use super::{
    MAX_TEXT, SwitchError,
    file::valid_switch_id,
    gains::{Gains, NEUTRAL, check_gains, factors, scale_by},
};

/// Most per-key corrections: no layout has more keys than a 32 x 32 generic grid.
pub const MAX_OVERRIDE_KEYS: usize = 1024;

/// Most bytes of a setting as JSON. 1024 keys with 64-character names reach 427 KB, and a few boards of that
/// would push `ListDevices` past the frame limit.
pub const MAX_SETTING_BYTES: usize = 64 * 1024;

/// The correction of one board: a snapshot of the gains the user picked, so a list update never changes the
/// output by itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwitchSetting {
    /// `<maker>/<slug>` of the list entry it came from, `yours/<slug>` for the user's own.
    pub id: String,
    /// Shown on the Devices screen.
    pub name: String,
    /// For every key without an entry in `keys`.
    pub gains: Gains,
    /// Keys with another switch (a mixed switch set): replace `gains` for that key. An entry on the physical
    /// key `Space` applies to every light `Space.n` of a segmented bar (see [`crate::key::lookup`]). Keys
    /// the layout lacks are ignored.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<KeyId, KeySwitch>,
}

/// The switch of one key that differs from the board's: a snapshot like [`SwitchSetting`], so the GUI can say
/// which switch the key has without the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeySwitch {
    /// `<maker>/<slug>`, as [`SwitchSetting::id`].
    pub id: String,
    pub name: String,
    pub gains: Gains,
}

impl KeySwitch {
    pub fn new(id: impl Into<String>, name: impl Into<String>, gains: Gains) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            gains,
        }
    }

    /// Id format, name (1 to 64 characters) and gains.
    pub fn validate(&self) -> Result<(), SwitchError> {
        check_switch(&self.id, &self.name, self.gains)
    }
}

fn check_switch(id: &str, name: &str, gains: Gains) -> Result<(), SwitchError> {
    if !valid_switch_id(id) {
        return Err(SwitchError::Id);
    }
    if !valid_text(name, 1, MAX_TEXT) {
        return Err(SwitchError::Text {
            field: "`name`",
            min: 1,
        });
    }
    check_gains(gains)
}

impl SwitchSetting {
    /// A setting without per-key entries.
    pub fn new(id: impl Into<String>, name: impl Into<String>, gains: Gains) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            gains,
            keys: BTreeMap::new(),
        }
    }

    /// Id format, name (1 to 64 characters), every gain triple, the number of per-key entries and the size as
    /// JSON ([`MAX_SETTING_BYTES`]); each per-key switch is checked like the board's.
    pub fn validate(&self) -> Result<(), SwitchError> {
        if self.keys.len() > MAX_OVERRIDE_KEYS {
            return Err(SwitchError::TooManyKeys);
        }
        check_switch(&self.id, &self.name, self.gains)?;
        self.keys.values().try_for_each(KeySwitch::validate)?;
        // The setting travels in every `DeviceEntry`; three boards must fit one `ListDevices` frame.
        let size = serde_json::to_vec(self)?.len();
        if size > MAX_SETTING_BYTES {
            return Err(SwitchError::TooLarge {
                size,
                limit: MAX_SETTING_BYTES,
            });
        }
        Ok(())
    }
}

/// A [`SwitchSetting`] resolved against a layout: base gains plus the frame index of each per-key entry.
/// The daemon builds it when the setting or the layout changes and applies it to every frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Correction {
    base: Gains,
    /// Ascending frame index, no repeats.
    per_key: Vec<(usize, Gains)>,
}

impl Default for Correction {
    /// No correction.
    fn default() -> Self {
        Self {
            base: NEUTRAL,
            per_key: Vec::new(),
        }
    }
}

impl Correction {
    /// `None` is no correction. Keys the layout lacks are dropped.
    pub fn new(setting: Option<&SwitchSetting>, layout: &Layout) -> Self {
        let Some(s) = setting else {
            return Self::default();
        };
        // By slot, so an override on `Space` (the switch is one key) scales every light of a segmented bar.
        let per_key = layout
            .keys
            .iter()
            .enumerate()
            .filter_map(|(i, k)| Some((i, lookup(&s.keys, k.id)?.gains)))
            .collect();
        Self {
            base: s.gains,
            per_key,
        }
    }

    /// Scales `frame` (one colour per key of the layout, in layout order) by `brightness` and the gains of each key.
    /// In place, no allocation; a frame shorter than the layout ignores the entries past its end.
    pub fn apply(&self, frame: &mut [Rgb], brightness: f32) {
        let base = factors(brightness, self.base);
        let mut done = 0;
        for &(i, gains) in &self.per_key {
            if i >= frame.len() {
                break;
            }
            scale_by(&mut frame[done..i], base);
            scale_by(&mut frame[i..=i], factors(brightness, gains));
            done = i + 1;
        }
        scale_by(&mut frame[done..], base);
    }

    /// [`Self::apply`] with a brightness of its own for each key, on top of `brightness`.
    pub fn apply_each(&self, frame: &mut [Rgb], brightness: f32, levels: &[f32]) {
        let mut own = self.per_key.iter().peekable();
        for (i, (light, level)) in frame.iter_mut().zip(levels).enumerate() {
            let gains = own.next_if(|(at, _)| *at == i).map_or(self.base, |k| k.1);
            scale_by(
                std::slice::from_mut(light),
                factors(brightness * level, gains),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::switches::gains::{from_uv, scale_channels};

    fn layout(n: u8) -> Layout {
        Layout::generic_grid(1, n)
    }

    fn ks(gains: Gains) -> KeySwitch {
        KeySwitch::new("tikken/other", "Other", gains)
    }

    fn setting(gains: Gains) -> SwitchSetting {
        SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", gains)
    }

    #[test]
    fn no_setting_and_unit_gains_change_nothing() {
        let layout = layout(4);
        let frame: Vec<Rgb> = (0..4).map(|i| Rgb::new(i * 60, 255 - i * 10, 7)).collect();
        for c in [
            Correction::new(None, &layout),
            Correction::new(Some(&setting(NEUTRAL)), &layout),
        ] {
            let mut f = frame.clone();
            c.apply(&mut f, 1.0);
            assert_eq!(f, frame);
        }
    }

    #[test]
    fn with_equal_levels_apply_each_is_apply() {
        let layout = layout(5);
        let mut s = setting(from_uv([0.3, 0.3]));
        s.keys.insert(layout.keys[2].id, ks(from_uv([0.2, 0.4])));
        let c = Correction::new(Some(&s), &layout);
        let frame: Vec<Rgb> = (0..5).map(|i| Rgb::new(i * 60, 255 - i * 10, 90)).collect();
        let (mut all, mut each) = (frame.clone(), frame);
        c.apply(&mut all, 0.4);
        c.apply_each(&mut each, 0.8, &[0.5; 5]);
        assert_eq!(all, each);
    }

    #[test]
    fn without_keys_it_is_scale_channels() {
        let layout = layout(5);
        let s = setting(from_uv([0.3, 0.3]));
        let frame: Vec<Rgb> = (0..5u8)
            .map(|i| Rgb::new(255 - i * 40, 200, i * 50))
            .collect();
        for b in [1.0, 0.6, 0.0] {
            let (mut a, mut c) = (frame.clone(), frame.clone());
            Correction::new(Some(&s), &layout).apply(&mut a, b);
            scale_channels(&mut c, b, s.gains);
            assert_eq!(a, c, "brightness {b}");
        }
    }

    #[test]
    fn a_per_key_entry_applies_to_its_key_only() {
        let layout = layout(6);
        let mut s = setting([1.0, 0.5, 0.5]);
        s.keys.insert(KeyId::Grid(1), ks([1.0, 1.0, 0.25]));
        s.keys.insert(KeyId::Grid(5), ks(NEUTRAL));
        s.keys.insert(KeyId::KeyQ, ks([0.25, 0.25, 1.0])); // not in this layout: ignored
        let c = Correction::new(Some(&s), &layout);

        let white = Rgb::new(200, 200, 200);
        let mut f = vec![white; 6];
        c.apply(&mut f, 1.0);
        let base = Rgb::new(200, 100, 100);
        assert_eq!(f, [base, Rgb::new(200, 200, 50), base, base, base, white]);

        // Brightness reaches the per-key entries too.
        let mut f = vec![white; 6];
        c.apply(&mut f, 0.5);
        assert_eq!(f[1], Rgb::new(100, 100, 25));
        assert_eq!(f[0], Rgb::new(100, 50, 50));
        assert_eq!(f[5], Rgb::new(100, 100, 100));
    }

    #[test]
    fn a_space_override_scales_all_five_slots_of_a_segmented_bar() {
        use crate::layout::{KeyDef, LayoutVariant};
        let key = |id: KeyId, col: u8| KeyDef {
            id,
            label: id.to_string(),
            rect: [f32::from(col), 0.0, 1.0, 1.0],
            matrix: (0, col),
        };
        let mut keys = vec![key(KeyId::KeyA, 0)];
        keys.extend((1..=5).map(|n| key(KeyId::SpaceLed(n), n + 1)));
        let layout = Layout {
            id: "bar".into(),
            name: "Bar".into(),
            model: "Bar".into(),
            variant: LayoutVariant::Ansi,
            verified: false,
            keys,
            size: [8.0, 1.0],
        };
        let mut s = setting(NEUTRAL);
        s.keys.insert(KeyId::Space, ks([0.5, 1.0, 1.0]));
        // A slot of its own wins over the physical key's entry.
        s.keys.insert(KeyId::SpaceLed(5), ks([1.0, 0.5, 1.0]));
        let mut f = vec![Rgb::new(100, 100, 100); 6];
        Correction::new(Some(&s), &layout).apply(&mut f, 1.0);
        let half_red = Rgb::new(50, 100, 100);
        assert_eq!(
            f,
            [
                Rgb::new(100, 100, 100),
                half_red,
                half_red,
                half_red,
                half_red,
                Rgb::new(100, 50, 100)
            ]
        );
    }

    #[test]
    fn per_key_entries_at_both_ends_and_short_frames_are_safe() {
        let layout = layout(3);
        let mut s = setting([1.0, 0.5, 1.0]);
        s.keys.insert(KeyId::Grid(0), ks([0.5, 1.0, 1.0]));
        s.keys.insert(KeyId::Grid(2), ks([1.0, 1.0, 0.5]));
        let c = Correction::new(Some(&s), &layout);
        let mut f = vec![Rgb::new(100, 100, 100); 3];
        c.apply(&mut f, 1.0);
        assert_eq!(
            f,
            [
                Rgb::new(50, 100, 100),
                Rgb::new(100, 50, 100),
                Rgb::new(100, 100, 50)
            ]
        );

        let mut short = vec![Rgb::new(100, 100, 100); 2];
        c.apply(&mut short, 1.0);
        assert_eq!(short, [Rgb::new(50, 100, 100), Rgb::new(100, 50, 100)]);
        c.apply(&mut [], 1.0);
    }

    #[test]
    fn per_key_unit_brightness_matches_the_plain_scale_for_every_key() {
        // The per-key path with every key listed equals scale_channels with that key's gains.
        let layout = layout(8);
        let mut s = setting(NEUTRAL);
        let g: Vec<Gains> = (0..8)
            .map(|i| from_uv([i as f32 * 0.1 - 0.4, 0.2]))
            .collect();
        for (i, g) in g.iter().enumerate() {
            s.keys.insert(KeyId::Grid(i as u16), ks(*g));
        }
        let frame: Vec<Rgb> = (0..8u8)
            .map(|i| Rgb::new(250 - i, 130 + i, i * 31))
            .collect();
        let mut got = frame.clone();
        Correction::new(Some(&s), &layout).apply(&mut got, 0.7);
        for i in 0..8 {
            let mut one = [frame[i]];
            scale_channels(&mut one, 0.7, g[i]);
            assert_eq!(got[i], one[0], "key {i}");
        }
    }

    #[test]
    fn validation() {
        setting([1.0, 0.7, 0.7]).validate().unwrap();
        assert_eq!(setting([0.9, 0.7, 0.7]).validate(), Err(SwitchError::Gains));
        let mut s = setting(NEUTRAL);
        s.id = "nope".into();
        assert_eq!(s.validate(), Err(SwitchError::Id));
        let mut s = setting(NEUTRAL);
        s.name = String::new();
        assert!(matches!(s.validate(), Err(SwitchError::Text { .. })));
        let mut s = setting(NEUTRAL);
        s.keys.insert(KeyId::KeyA, ks([1.0, 1.0, f32::NAN]));
        assert_eq!(s.validate(), Err(SwitchError::Gains));
        let mut s = setting(NEUTRAL);
        s.keys = (0..=MAX_OVERRIDE_KEYS as u16)
            .map(|i| (KeyId::Grid(i), ks(NEUTRAL)))
            .collect();
        assert_eq!(s.validate(), Err(SwitchError::TooManyKeys));
    }

    #[test]
    fn a_setting_over_64_kib_as_json_is_refused() {
        let key = |n: u16| {
            let name = "\u{1F600}".repeat(64);
            let id = format!("{}/{}", "m".repeat(48), "s".repeat(48));
            (KeyId::Grid(n), KeySwitch::new(id, name, [1.0, 0.7, 0.7]))
        };
        let mut s = setting(NEUTRAL);
        s.keys = (0..100).map(key).collect();
        s.validate().unwrap();
        assert!(serde_json::to_vec(&s).unwrap().len() <= MAX_SETTING_BYTES);

        s.keys = (0..MAX_OVERRIDE_KEYS as u16).map(key).collect();
        assert!(matches!(
            s.validate(),
            Err(SwitchError::TooLarge { limit, .. }) if limit == MAX_SETTING_BYTES
        ));
    }

    #[test]
    fn json_shape_keeps_keys_by_name_and_omits_an_empty_map() {
        let mut s = setting([1.0, 0.7, 0.7]);
        let plain = serde_json::to_string(&s).unwrap();
        assert!(!plain.contains("keys"), "{plain}");
        assert_eq!(serde_json::from_str::<SwitchSetting>(&plain).unwrap(), s);
        s.keys.insert(KeyId::KeyW, ks([0.5, 1.0, 1.0]));
        let json = serde_json::to_string(&s).unwrap();
        assert!(
            json.contains(
                r#""keys":{"KeyW":{"id":"tikken/other","name":"Other","gains":[0.5,1.0,1.0]}}"#
            ),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<SwitchSetting>(&json).unwrap(), s);
    }
}
