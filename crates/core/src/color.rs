//! Colors and frames.

use std::{collections::BTreeMap, fmt, ops::Deref, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{
    key::{KeyId, SPACE_LEDS},
    layout::Layout,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Rgb = Rgb::new(0, 0, 0);
    pub const WHITE: Rgb = Rgb::new(255, 255, 255);

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// `#rrggbb`, lower case. Also the JSON form, so profiles and IPC frames stay short.
impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected a colour like #1a2b3c, got {0:?}")]
pub struct ParseRgbError(String);

impl FromStr for Rgb {
    type Err = ParseRgbError;

    /// Accepts `#rrggbb` in either case.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || ParseRgbError(s.chars().take(16).collect());
        let hex = s.strip_prefix('#').ok_or_else(bad)?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
        Ok(Rgb::new(byte(0)?, byte(2)?, byte(4)?))
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(de::Error::custom)
    }
}

/// One color per key, in the key order of the [`Layout`] it was made for.
/// The length is fixed by the layout; the provider maps keys to LEDs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Frame(Vec<Rgb>);

impl Frame {
    pub fn filled(len: usize, color: Rgb) -> Self {
        Self(vec![color; len])
    }

    /// A frame with one entry per key of `layout`, all `color`.
    pub fn for_layout(layout: &Layout, color: Rgb) -> Self {
        Self::filled(layout.keys.len(), color)
    }

    /// True when the frame has exactly one color per key of `layout`.
    pub fn fits(&self, layout: &Layout) -> bool {
        self.0.len() == layout.keys.len()
    }

    pub fn into_vec(self) -> Vec<Rgb> {
        self.0
    }

    pub fn as_mut_slice(&mut self) -> &mut [Rgb] {
        &mut self.0
    }

    /// The colour of `key`: of its slot, or for `Space` on a board with a segmented bar, of the first segment.
    pub fn get(&self, layout: &Layout, key: KeyId) -> Option<Rgb> {
        self.0.get(layout.slots(key).next()?).copied()
    }

    /// Sets every slot of `key` (one, or every light of `Space` on a segmented bar). Returns false when the
    /// layout has none (or the frame is too short).
    pub fn set(&mut self, layout: &Layout, key: KeyId, color: Rgb) -> bool {
        let mut any = false;
        for i in layout.slots(key) {
            if let Some(slot) = self.0.get_mut(i) {
                *slot = color;
                any = true;
            }
        }
        any
    }

    /// Applies a sparse map. Each slot reads its colour through [`lookup_color`], so an old `Space`
    /// entry paints every light of the bar and a one-LED bar shows the average of painted segments. Keys the
    /// layout lacks are ignored (profiles are keyboard-independent). Returns how many slots were set.
    pub fn paint(&mut self, layout: &Layout, keys: &BTreeMap<KeyId, Rgb>) -> usize {
        let mut set = 0;
        for (slot, key) in self.0.iter_mut().zip(&layout.keys) {
            if let Some(color) = lookup_color(keys, key.id) {
                *slot = color;
                set += 1;
            }
        }
        set
    }
}

/// The colour a slot takes from a sparse map of painted keys: its own entry, else the physical key's
/// (`Space.n` reads `Space`); for a `Space` slot, `Space`, else the average of the `Space.n` entries
/// that exist (per channel, rounded). Owner decision: a one-LED bar shows what the segments average to.
pub fn lookup_color(map: &BTreeMap<KeyId, Rgb>, slot: KeyId) -> Option<Rgb> {
    if let Some(&color) = map.get(&slot) {
        return Some(color);
    }
    match slot {
        KeyId::SpaceLed(_) => map.get(&KeyId::Space).copied(),
        KeyId::Space => {
            let (mut n, mut r, mut g, mut b) = (0u32, 0u32, 0u32, 0u32);
            for c in map
                .range(KeyId::SpaceLed(1)..=KeyId::SpaceLed(SPACE_LEDS))
                .map(|(_, c)| c)
            {
                n += 1;
                r += u32::from(c.r);
                g += u32::from(c.g);
                b += u32::from(c.b);
            }
            let avg = |sum: u32| ((sum + n / 2) / n) as u8;
            (n > 0).then(|| Rgb::new(avg(r), avg(g), avg(b)))
        }
        _ => None,
    }
}

impl Deref for Frame {
    type Target = [Rgb];
    fn deref(&self) -> &[Rgb] {
        &self.0
    }
}

impl From<Vec<Rgb>> for Frame {
    fn from(colors: Vec<Rgb>) -> Self {
        Self(colors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_text_roundtrip_and_case() {
        let c = Rgb::new(0x1a, 0xFF, 0);
        assert_eq!(c.to_string(), "#1aff00");
        assert_eq!("#1AFF00".parse::<Rgb>().unwrap(), c);
        assert_eq!(serde_json::to_string(&c).unwrap(), "\"#1aff00\"");
        assert_eq!(serde_json::from_str::<Rgb>("\"#1aff00\"").unwrap(), c);
    }

    #[test]
    fn rgb_rejects_bad_text() {
        for bad in [
            "", "#", "ff0000", "#ff00", "#ff00000", "#gg0000", "#ff00é", "#+f0000",
        ] {
            assert!(bad.parse::<Rgb>().is_err(), "{bad:?} must fail");
        }
        assert!(serde_json::from_str::<Rgb>("[255,0,0]").is_err());
    }

    #[test]
    fn frame_set_get_paint() {
        let layout = Layout::generic_grid(2, 2);
        let mut frame = Frame::for_layout(&layout, Rgb::BLACK);
        assert!(frame.fits(&layout));
        assert!(frame.set(&layout, KeyId::Grid(3), Rgb::WHITE));
        assert!(!frame.set(&layout, KeyId::KeyA, Rgb::WHITE), "no such key");
        assert_eq!(frame.get(&layout, KeyId::Grid(3)), Some(Rgb::WHITE));
        assert_eq!(frame.get(&layout, KeyId::KeyA), None);

        let keys = BTreeMap::from([
            (KeyId::Grid(0), Rgb::new(1, 2, 3)),
            (KeyId::KeyW, Rgb::WHITE),
        ]);
        assert_eq!(frame.paint(&layout, &keys), 1);
        assert_eq!(frame[0], Rgb::new(1, 2, 3));
        assert_eq!(frame.len(), 4);
        assert!(!Frame::filled(3, Rgb::BLACK).fits(&layout));
    }

    /// `KeyA`, then a space bar: `Space.1..5` (matrix cells (1, 0..5)) or one `Space` (cell (1, 2)).
    fn bar_layout(segments: bool) -> Layout {
        use crate::layout::{KeyDef, LayoutVariant};
        let def = |id: KeyId, x: f32, w: f32, col: u8| KeyDef {
            id,
            label: id.to_string(),
            rect: [x, 1.0, w, 1.0],
            matrix: (1, col),
        };
        let mut keys = vec![KeyDef {
            id: KeyId::KeyA,
            label: "A".into(),
            rect: [0.0, 0.0, 1.0, 1.0],
            matrix: (0, 0),
        }];
        if segments {
            keys.extend((1..=5u8).map(|n| def(KeyId::SpaceLed(n), f32::from(n - 1), 1.0, n - 1)));
        } else {
            keys.push(def(KeyId::Space, 0.0, 5.0, 2));
        }
        Layout {
            id: "bar".into(),
            name: "Bar".into(),
            model: "Bar".into(),
            variant: LayoutVariant::Ansi,
            verified: false,
            keys,
            size: [5.0, 2.0],
        }
    }

    #[test]
    fn an_old_space_entry_paints_all_five_slots_equally() {
        let (segmented, whole) = (bar_layout(true), bar_layout(false));
        let red = Rgb::new(255, 0, 0);
        let keys = BTreeMap::from([(KeyId::Space, red)]);
        let mut frame = Frame::for_layout(&segmented, Rgb::BLACK);
        assert_eq!(frame.paint(&segmented, &keys), 5);
        assert_eq!(&frame[1..], [red; 5]);
        assert_eq!(frame[0], Rgb::BLACK);
        let mut frame = Frame::for_layout(&whole, Rgb::BLACK);
        assert_eq!(frame.paint(&whole, &keys), 1);
        assert_eq!(frame[1], red);
    }

    #[test]
    fn segment_entries_paint_their_slot_and_a_whole_bar_shows_the_average() {
        let (segmented, whole) = (bar_layout(true), bar_layout(false));
        let keys = BTreeMap::from([
            (KeyId::SpaceLed(2), Rgb::new(255, 0, 100)),
            (KeyId::SpaceLed(4), Rgb::new(0, 255, 51)),
        ]);
        let mut frame = Frame::for_layout(&segmented, Rgb::BLACK);
        assert_eq!(frame.paint(&segmented, &keys), 2);
        assert_eq!(frame[2], Rgb::new(255, 0, 100));
        assert_eq!(frame[4], Rgb::new(0, 255, 51));
        assert_eq!(frame[1], Rgb::BLACK, "unpainted segment");

        // One LED: the average of the entries that exist (not of all five), rounded per channel.
        let mut frame = Frame::for_layout(&whole, Rgb::BLACK);
        assert_eq!(frame.paint(&whole, &keys), 1);
        assert_eq!(frame[1], Rgb::new(128, 128, 76));
        // `Space` itself wins over segments on a whole bar.
        let both = BTreeMap::from([(KeyId::Space, Rgb::WHITE), (KeyId::SpaceLed(1), Rgb::BLACK)]);
        assert_eq!(lookup_color(&both, KeyId::Space), Some(Rgb::WHITE));
        assert_eq!(lookup_color(&both, KeyId::SpaceLed(1)), Some(Rgb::BLACK));
        assert_eq!(lookup_color(&both, KeyId::SpaceLed(2)), Some(Rgb::WHITE));
        assert_eq!(lookup_color(&both, KeyId::KeyA), None);
        assert_eq!(lookup_color(&BTreeMap::new(), KeyId::Space), None);
    }

    #[test]
    fn set_lights_every_slot_of_space_and_get_reads_the_first() {
        let segmented = bar_layout(true);
        let mut frame = Frame::for_layout(&segmented, Rgb::BLACK);
        assert!(frame.set(&segmented, KeyId::Space, Rgb::WHITE));
        assert_eq!(&frame[1..], [Rgb::WHITE; 5]);
        assert_eq!(frame[0], Rgb::BLACK);
        assert!(frame.set(&segmented, KeyId::SpaceLed(3), Rgb::new(1, 2, 3)));
        assert_eq!(
            frame.get(&segmented, KeyId::SpaceLed(3)),
            Some(Rgb::new(1, 2, 3))
        );
        assert_eq!(
            frame.get(&segmented, KeyId::Space),
            Some(Rgb::WHITE),
            "first slot"
        );
        // A one-LED bar has no `Space.n` slot.
        let mut whole_frame = Frame::for_layout(&bar_layout(false), Rgb::BLACK);
        assert!(!whole_frame.set(&bar_layout(false), KeyId::SpaceLed(3), Rgb::WHITE));
    }

    #[test]
    fn frame_json_is_a_list_of_hex_strings() {
        let f = Frame::from(vec![Rgb::BLACK, Rgb::WHITE]);
        let json = serde_json::to_string(&f).unwrap();
        assert_eq!(json, r##"["#000000","#ffffff"]"##);
        assert_eq!(serde_json::from_str::<Frame>(&json).unwrap(), f);
    }
}
