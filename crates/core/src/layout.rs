//! Physical keyboard layouts: where each key sits and which matrix cell lights it.
//!
//! Layouts are JSON files in the provider crates (`layouts/wooting/80he-iso.json`), packed by `crates/brands`.
//! `Layout::from_json` parses one, `Layout::validate` checks it against the device's matrix size.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::key::KeyId;

/// Rects may overlap or leave the layout bounds by this much (key units) before validation fails.
pub const RECT_TOLERANCE: f32 = 0.02;

/// Longest side of a generic grid, in cells.
pub const MAX_GENERIC_SIDE: u8 = 32;

/// Physical layout variant, in the Wooting SDK's naming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LayoutVariant {
    #[serde(rename = "ANSI")]
    Ansi,
    #[serde(rename = "ISO")]
    Iso,
    #[serde(rename = "JIS")]
    Jis,
    #[serde(rename = "ANSI_SPLIT")]
    AnsiSplit,
    #[serde(rename = "ISO_SPLIT")]
    IsoSplit,
}

impl LayoutVariant {
    pub const ALL: [LayoutVariant; 5] = [
        LayoutVariant::Ansi,
        LayoutVariant::Iso,
        LayoutVariant::Jis,
        LayoutVariant::AnsiSplit,
        LayoutVariant::IsoSplit,
    ];

    /// Suffix of layout file names and ids: `ansi`, `iso`, `jis`, `ansi-split`, `iso-split`.
    pub fn slug(self) -> &'static str {
        match self {
            LayoutVariant::Ansi => "ansi",
            LayoutVariant::Iso => "iso",
            LayoutVariant::Jis => "jis",
            LayoutVariant::AnsiSplit => "ansi-split",
            LayoutVariant::IsoSplit => "iso-split",
        }
    }

    /// Human name for the Devices screen.
    pub fn label(self) -> &'static str {
        match self {
            LayoutVariant::Ansi => "ANSI",
            LayoutVariant::Iso => "ISO",
            LayoutVariant::Jis => "JIS",
            LayoutVariant::AnsiSplit => "ANSI, split space bar",
            LayoutVariant::IsoSplit => "ISO, split space bar",
        }
    }
}

/// One key: identity, label, rect in key units (1u = 19.05 mm) and the matrix cell that lights it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyDef {
    pub id: KeyId,
    /// Text on the key cap, as drawn in the GUI.
    pub label: String,
    /// `[x, y, w, h]`. A non-rectangular key (ISO Enter) is stored as its bounding rect.
    pub rect: [f32; 4],
    /// `(row, col)` in the device's LED matrix. Opaque to the engine; the provider maps it.
    pub matrix: (u8, u8),
}

/// A keyboard layout. `keys` order is the order of a [`crate::Frame`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    /// Unique, stable. File name without extension, e.g. `wooting/80he-iso`; `generic-6x21` for grids.
    pub id: String,
    pub name: String,
    /// Model name, e.g. `Wooting 80HE`; `generic` for grids.
    pub model: String,
    pub variant: LayoutVariant,
    /// False until a user confirmed the layout with the layout check on a real board.
    pub verified: bool,
    pub keys: Vec<KeyDef>,
    /// `[width, height]` in key units.
    pub size: [f32; 2],
}

#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    #[error("layout JSON: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("layout has no keys")]
    Empty,
    #[error("layout size {0:?} must be positive and finite")]
    BadSize([f32; 2]),
    #[error("key {0} has a rect that is not finite or has no area")]
    BadRect(KeyId),
    #[error("key {0} lies outside the layout size")]
    OutsideBounds(KeyId),
    #[error("key {0} appears twice")]
    DuplicateKey(KeyId),
    #[error("keys {first} and {second} share matrix cell ({}, {})", .cell.0, .cell.1)]
    DuplicateCell {
        first: KeyId,
        second: KeyId,
        cell: (u8, u8),
    },
    #[error("key {key} uses cell ({}, {}) outside the {max_rows} x {max_cols} matrix", .cell.0, .cell.1)]
    CellOutsideMatrix {
        key: KeyId,
        cell: (u8, u8),
        max_rows: u8,
        max_cols: u8,
    },
    #[error("keys {0} and {1} overlap")]
    Overlap(KeyId, KeyId),
    /// The layout has `Space` and a `Space.n`: the bar is one key or one slot per light, not both.
    #[error("layout has both the whole space bar {0} and its segments")]
    WholeAndSegments(KeyId),
}

impl Layout {
    /// Parses a layout file. Does not validate: call [`Layout::validate`] with the matrix size.
    pub fn from_json(json: &str) -> Result<Layout, LayoutError> {
        Ok(serde_json::from_str(json)?)
    }

    pub fn to_json(&self) -> Result<String, LayoutError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Position of `key` in `keys` (and so in a frame).
    pub fn index_of(&self, key: KeyId) -> Option<usize> {
        self.keys.iter().position(|k| k.id == key)
    }

    pub fn key(&self, key: KeyId) -> Option<&KeyDef> {
        self.keys.iter().find(|k| k.id == key)
    }

    /// The slots (frame indexes) that show `key`: its own, or for the physical key `Space` every
    /// `Space.n` (4 on a 60HE). Empty when the layout has none.
    pub fn slots(&self, key: KeyId) -> impl Iterator<Item = usize> + '_ {
        self.keys
            .iter()
            .enumerate()
            .filter(move |(_, k)| k.id == key || (key == KeyId::Space && k.id.base() == key))
            .map(|(i, _)| i)
    }

    /// The matrix place of the switch behind each key, in the order of `keys`: the key's own, but for the lights under
    /// a space bar, which share one. `Space.n` sits at `(row, 3 + n)` and the bar's switch at `(row, 6)`, also on a bar
    /// of four that has no light there (`docs/SPACE-LEDS.md`).
    pub fn switches(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        self.keys.iter().map(|k| match (k.id, k.matrix) {
            (KeyId::SpaceLed(n), (row, col)) => (row, col.saturating_add(3).saturating_sub(n)),
            (_, own) => own,
        })
    }

    /// The board's `Space.n`, left to right: empty when its bar is one key or split.
    pub fn space_lights(&self) -> impl Iterator<Item = KeyId> + '_ {
        self.keys
            .iter()
            .map(|k| k.id)
            .filter(|id| id.is_space_led())
    }

    /// True when this board shows `key`: it has a slot for it, or for `key.fallback()` (`Space.2` on a
    /// board with one space LED).
    pub fn covers(&self, key: KeyId) -> bool {
        self.slots(key).next().is_some()
            || key
                .fallback()
                .is_some_and(|f| self.slots(f).next().is_some())
    }

    /// Checks the layout against a device matrix of `max_rows` x `max_cols`: no duplicate key ids or
    /// matrix cells, cells inside the matrix, rects valid, inside `size` and not overlapping
    /// (within [`RECT_TOLERANCE`]). Reports the first failure.
    pub fn validate(&self, max_rows: u8, max_cols: u8) -> Result<(), LayoutError> {
        if self.keys.is_empty() {
            return Err(LayoutError::Empty);
        }
        let [w, h] = self.size;
        if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
            return Err(LayoutError::BadSize(self.size));
        }
        let mut ids = HashSet::new();
        let mut cells = std::collections::HashMap::new();
        for key in &self.keys {
            if !ids.insert(key.id) {
                return Err(LayoutError::DuplicateKey(key.id));
            }
            let cell = key.matrix;
            if cell.0 >= max_rows || cell.1 >= max_cols {
                return Err(LayoutError::CellOutsideMatrix {
                    key: key.id,
                    cell,
                    max_rows,
                    max_cols,
                });
            }
            if let Some(first) = cells.insert(cell, key.id) {
                return Err(LayoutError::DuplicateCell {
                    first,
                    second: key.id,
                    cell,
                });
            }
            let [x, y, kw, kh] = key.rect;
            if !key.rect.iter().all(|v| v.is_finite()) || kw <= 0.0 || kh <= 0.0 {
                return Err(LayoutError::BadRect(key.id));
            }
            if x < -RECT_TOLERANCE
                || y < -RECT_TOLERANCE
                || x + kw > w + RECT_TOLERANCE
                || y + kh > h + RECT_TOLERANCE
            {
                return Err(LayoutError::OutsideBounds(key.id));
            }
        }
        if ids.contains(&KeyId::Space) && self.keys.iter().any(|k| k.id.is_space_led()) {
            return Err(LayoutError::WholeAndSegments(KeyId::Space));
        }
        // shortcut: O(n^2) pair check, fine for ~130 keys; use a sweep line if layouts ever pass ~1000.
        for (i, a) in self.keys.iter().enumerate() {
            for b in &self.keys[i + 1..] {
                if rects_overlap(a.rect, b.rect) {
                    return Err(LayoutError::Overlap(a.id, b.id));
                }
            }
        }
        Ok(())
    }

    /// Id of the generic grid for a matrix size.
    pub fn generic_id(rows: u8, cols: u8) -> String {
        format!("generic-{rows}x{cols}")
    }

    /// Inverse of [`Layout::generic_id`]; `None` for any other id, and for a side longer than [`MAX_GENERIC_SIDE`].
    pub fn parse_generic_id(id: &str) -> Option<(u8, u8)> {
        let (rows, cols) = id.strip_prefix("generic-")?.split_once('x')?;
        let (rows, cols): (u8, u8) = (rows.parse().ok()?, cols.parse().ok()?);
        (rows <= MAX_GENERIC_SIDE && cols <= MAX_GENERIC_SIDE && Self::generic_id(rows, cols) == id)
            .then_some((rows, cols))
    }

    /// A layout for a model we do not know: one 1u key per matrix cell, row-major, ids `Grid0..`.
    /// Per-key painting works on it; effects sample the grid positions. Marked verified because it
    /// matches the matrix by construction. Each side is cut to [`MAX_GENERIC_SIDE`] (real boards are about
    /// 6 x 21), so a grid always fits an IPC frame.
    pub fn generic_grid(rows: u8, cols: u8) -> Layout {
        let (rows, cols) = (rows.min(MAX_GENERIC_SIDE), cols.min(MAX_GENERIC_SIDE));
        let keys = (0..rows)
            .flat_map(|row| (0..cols).map(move |col| (row, col)))
            .map(|(row, col)| KeyDef {
                id: KeyId::Grid(u16::from(row) * u16::from(cols) + u16::from(col)),
                label: format!("{}.{}", row + 1, col + 1),
                rect: [f32::from(col), f32::from(row), 1.0, 1.0],
                matrix: (row, col),
            })
            .collect();
        Layout {
            id: Self::generic_id(rows, cols),
            name: format!("Generic grid {rows} x {cols}"),
            model: "generic".into(),
            variant: LayoutVariant::Ansi,
            verified: true,
            keys,
            size: [f32::from(cols), f32::from(rows)],
        }
    }
}

fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    let dx = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let dy = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    dx > RECT_TOLERANCE && dy > RECT_TOLERANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: KeyId, x: f32, y: f32, cell: (u8, u8)) -> KeyDef {
        KeyDef {
            id,
            label: id.to_string(),
            rect: [x, y, 1.0, 1.0],
            matrix: cell,
        }
    }

    fn small() -> Layout {
        Layout {
            id: "test-ansi".into(),
            name: "Test".into(),
            model: "Test".into(),
            variant: LayoutVariant::Ansi,
            verified: false,
            keys: vec![
                key(KeyId::KeyA, 0.0, 0.0, (0, 0)),
                key(KeyId::KeyS, 1.0, 0.0, (0, 1)),
                key(KeyId::KeyD, 0.0, 1.0, (1, 0)),
            ],
            size: [2.0, 2.0],
        }
    }

    #[test]
    fn valid_layout_passes() {
        small().validate(2, 2).unwrap();
    }

    #[test]
    fn empty_layout_fails() {
        let mut l = small();
        l.keys.clear();
        assert!(matches!(l.validate(2, 2), Err(LayoutError::Empty)));
    }

    #[test]
    fn bad_size_fails() {
        for size in [
            [0.0, 2.0],
            [2.0, -1.0],
            [f32::NAN, 2.0],
            [2.0, f32::INFINITY],
        ] {
            let mut l = small();
            l.size = size;
            assert!(
                matches!(l.validate(2, 2), Err(LayoutError::BadSize(_))),
                "{size:?}"
            );
        }
    }

    #[test]
    fn duplicate_key_id_fails() {
        let mut l = small();
        l.keys[2].id = KeyId::KeyA;
        assert!(matches!(
            l.validate(2, 2),
            Err(LayoutError::DuplicateKey(KeyId::KeyA))
        ));
    }

    #[test]
    fn duplicate_matrix_cell_fails() {
        let mut l = small();
        l.keys[2].matrix = (0, 1);
        assert!(matches!(
            l.validate(2, 2),
            Err(LayoutError::DuplicateCell {
                first: KeyId::KeyS,
                second: KeyId::KeyD,
                cell: (0, 1)
            })
        ));
    }

    #[test]
    fn cell_outside_matrix_fails_on_row_and_col() {
        let mut l = small();
        l.keys[1].matrix = (0, 2);
        assert!(matches!(
            l.validate(2, 2),
            Err(LayoutError::CellOutsideMatrix {
                key: KeyId::KeyS,
                ..
            })
        ));
        let mut l = small();
        l.keys[2].matrix = (2, 0);
        assert!(matches!(
            l.validate(2, 2),
            Err(LayoutError::CellOutsideMatrix {
                key: KeyId::KeyD,
                ..
            })
        ));
        // The same layout is fine on a bigger matrix.
        l.validate(3, 2).unwrap();
    }

    #[test]
    fn space_bar_slots_covers_and_whole_and_segments() {
        let seg = |n: u8, col: u8| {
            let mut k = key(KeyId::SpaceLed(n), f32::from(n) + 1.0, 1.0, (1, col));
            k.rect[2] = 1.0;
            k
        };
        let mut bar = small();
        bar.size = [8.0, 2.0];
        bar.keys.extend((1..=5).map(|n| seg(n, n + 3)));
        bar.validate(2, 9).unwrap();
        // The physical key has 5 slots; a slot has itself; others have one.
        assert_eq!(bar.slots(KeyId::Space).collect::<Vec<_>>(), [3, 4, 5, 6, 7]);
        assert_eq!(bar.slots(KeyId::SpaceLed(2)).collect::<Vec<_>>(), [4]);
        assert_eq!(bar.slots(KeyId::KeyA).collect::<Vec<_>>(), [0]);
        assert_eq!(bar.slots(KeyId::KeyQ).count(), 0);
        assert_eq!(bar.index_of(KeyId::Space), None, "index_of stays exact");
        assert!(bar.covers(KeyId::Space) && bar.covers(KeyId::SpaceLed(5)));
        assert!(!bar.covers(KeyId::KeyQ) && !bar.covers(KeyId::SpaceLeft));

        // One LED: `Space` has one slot, and `Space.n` is covered through it.
        let mut one = small();
        one.keys.push(key(KeyId::Space, 1.0, 1.0, (1, 1)));
        one.validate(2, 2).unwrap();
        assert_eq!(one.slots(KeyId::Space).collect::<Vec<_>>(), [3]);
        assert!(one.slots(KeyId::SpaceLed(1)).next().is_none());
        assert!(one.covers(KeyId::Space) && (1..=5).all(|n| one.covers(KeyId::SpaceLed(n))));

        // Both the whole key and a segment is refused.
        let mut both = bar.clone();
        both.keys.push(key(KeyId::Space, 0.0, 1.0, (0, 8)));
        assert!(matches!(
            both.validate(2, 9),
            Err(LayoutError::WholeAndSegments(KeyId::Space))
        ));
    }

    #[test]
    fn extra_leds_are_no_longer_a_layout_field() {
        let json = r#"{ "id": "x", "name": "X", "model": "X", "variant": "ANSI", "verified": false,
            "size": [1.0, 1.0], "keys": [{ "id": "KeyA", "label": "A", "rect": [0,0,1,1],
            "matrix": [0,0], "extra_leds": [[0,1]] }] }"#;
        assert!(matches!(
            Layout::from_json(json),
            Err(LayoutError::Parse(_))
        ));
    }

    #[test]
    fn overlapping_rects_fail_but_touching_and_tolerance_pass() {
        let mut l = small();
        l.keys[1].rect = [0.5, 0.0, 1.0, 1.0];
        assert!(matches!(
            l.validate(2, 2),
            Err(LayoutError::Overlap(KeyId::KeyA, KeyId::KeyS))
        ));
        // Overlap inside the tolerance is accepted.
        let mut l = small();
        l.keys[1].rect = [1.0 - RECT_TOLERANCE / 2.0, 0.0, 1.0, 1.0];
        l.size = [2.0, 2.0];
        l.validate(2, 2).unwrap();
    }

    #[test]
    fn bad_rects_fail() {
        for rect in [
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, -1.0],
            [f32::NAN, 0.0, 1.0, 1.0],
        ] {
            let mut l = small();
            l.keys[0].rect = rect;
            assert!(
                matches!(l.validate(2, 2), Err(LayoutError::BadRect(KeyId::KeyA))),
                "{rect:?}"
            );
        }
    }

    #[test]
    fn rect_outside_size_fails() {
        let mut l = small();
        l.keys[1].rect = [1.5, 0.0, 1.0, 1.0];
        assert!(matches!(
            l.validate(2, 2),
            Err(LayoutError::OutsideBounds(KeyId::KeyS))
        ));
        let mut l = small();
        l.keys[0].rect = [-0.5, 0.0, 1.0, 1.0];
        assert!(matches!(
            l.validate(2, 2),
            Err(LayoutError::OutsideBounds(KeyId::KeyA))
        ));
    }

    #[test]
    fn generic_grid_is_valid_and_row_major() {
        let g = Layout::generic_grid(6, 21);
        g.validate(6, 21).unwrap();
        assert_eq!(g.keys.len(), 126);
        assert_eq!(g.id, "generic-6x21");
        assert_eq!(g.size, [21.0, 6.0]);
        let k = g.key(KeyId::Grid(22)).unwrap();
        assert_eq!(k.matrix, (1, 1));
        assert_eq!(k.rect, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(g.index_of(KeyId::Grid(22)), Some(22));
        assert_eq!(g.index_of(KeyId::KeyA), None);
        // A grid fails on a smaller matrix.
        assert!(g.validate(5, 21).is_err());
    }

    #[test]
    fn generic_grid_edges() {
        assert!(matches!(
            Layout::generic_grid(0, 5).validate(5, 5),
            Err(LayoutError::Empty)
        ));
        // A matrix the SDK reports bigger than any real board is cut, so the layout fits an IPC frame.
        let max = Layout::generic_grid(255, 255);
        assert_eq!(max.id, "generic-32x32");
        assert_eq!(max.keys.len(), 32 * 32);
        assert_eq!(max.keys.last().unwrap().id, KeyId::Grid(1023));
        assert!(max.to_json().unwrap().len() < 1 << 18);
    }

    #[test]
    fn generic_id_roundtrip() {
        assert_eq!(Layout::parse_generic_id("generic-6x21"), Some((6, 21)));
        assert_eq!(Layout::parse_generic_id("generic-32x32"), Some((32, 32)));
        for bad in [
            "generic-33x1",
            "generic-1x33",
            "generic-255x255",
            "generic-06x21",
            "generic-6x",
            "generic-x2",
            "generic-256x1",
            "wooting-80he-iso",
            "generic-6x21x1",
        ] {
            assert_eq!(Layout::parse_generic_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn json_roundtrip() {
        let l = small();
        let json = l.to_json().unwrap();
        assert!(json.contains("\"KeyA\"") && json.contains("\"ANSI\""));
        assert_eq!(Layout::from_json(&json).unwrap(), l);
        let g = Layout::generic_grid(3, 4);
        assert_eq!(Layout::from_json(&g.to_json().unwrap()).unwrap(), g);
    }

    #[test]
    fn json_file_shape() {
        let json = r#"{
            "id": "x-iso", "name": "X ISO", "model": "X", "variant": "ISO_SPLIT",
            "verified": true, "size": [2.0, 1.0],
            "keys": [{ "id": "IntlBackslash", "label": "<", "rect": [0, 0, 1, 1], "matrix": [3, 4] }]
        }"#;
        let l = Layout::from_json(json).unwrap();
        assert_eq!(l.variant, LayoutVariant::IsoSplit);
        assert_eq!(l.keys[0].id, KeyId::IntlBackslash);
        assert_eq!(l.keys[0].matrix, (3, 4));
        l.validate(6, 21).unwrap();
    }

    #[test]
    fn json_rejects_unknown_key_field_and_bad_values() {
        let base = r#"{ "id": "x", "name": "X", "model": "X", "variant": "ANSI", "verified": false,
            "size": [1.0, 1.0], "keys": [KEYS] }"#;
        let with = |keys: &str| base.replace("KEYS", keys);
        let ok = r#"{ "id": "KeyA", "label": "A", "rect": [0,0,1,1], "matrix": [0,0] }"#;
        assert!(Layout::from_json(&with(ok)).is_ok());
        let typo =
            r#"{ "id": "KeyA", "label": "A", "rect": [0,0,1,1], "matrix": [0,0], "extra": 1 }"#;
        assert!(matches!(
            Layout::from_json(&with(typo)),
            Err(LayoutError::Parse(_))
        ));
        let bad_id = r#"{ "id": "KeyAA", "label": "A", "rect": [0,0,1,1], "matrix": [0,0] }"#;
        assert!(matches!(
            Layout::from_json(&with(bad_id)),
            Err(LayoutError::Parse(_))
        ));
        let big_cell = r#"{ "id": "KeyA", "label": "A", "rect": [0,0,1,1], "matrix": [0,300] }"#;
        assert!(matches!(
            Layout::from_json(&with(big_cell)),
            Err(LayoutError::Parse(_))
        ));
        let bad_variant = base.replace("\"ANSI\"", "\"DVORAK\"").replace("KEYS", ok);
        assert!(matches!(
            Layout::from_json(&bad_variant),
            Err(LayoutError::Parse(_))
        ));
    }

    #[test]
    fn variant_slugs_are_unique() {
        let slugs: HashSet<_> = LayoutVariant::ALL.iter().map(|v| v.slug()).collect();
        assert_eq!(slugs.len(), 5);
    }
}
