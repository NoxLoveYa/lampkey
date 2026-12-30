//! Wooting model table and embedded layouts.
//!
//! One table row per PID in the Wooting RGB SDK at tag v1.8.0, one layout file per (model, physical
//! layout) pair in `layouts/wooting/`. Sources:
//! - PIDs, names, device type, matrix size: `src/wooting-usb.c` (`#define *_PID` l.36-57, `set_meta_*` l.110-234,
//!   enumeration l.341-400): <https://raw.githubusercontent.com/WootingKb/wooting-rgb-sdk/v1.8.0/src/wooting-usb.c>
//! - `WOOTING_DEVICE_TYPE`, `WOOTING_DEVICE_LAYOUT`: `src/wooting-usb.h` (same tag).
//! - Matrix cells: see the header of `layouts/generate.py` (SDK matrix pictures, OpenRGB for 60HE/80HE).
//!   `cargo xtask layouts` draws and checks every file.
//!
//! Bumping the SDK tag: update `SDK_MODELS` in the tests from `wooting-usb.c`; the tests then fail until
//! `MODELS` and the layout files cover the new PID.

use std::{collections::HashMap, sync::OnceLock};

use led_core::{Layout, LayoutVariant};

/// USB vendor ids: current (`0x31E3`) and the old One / Two (`0x03EB`).
pub const VENDOR_IDS: &[u16] = &[0x31E3, 0x03EB];

/// One Wooting product, keyed by its SDK PID.
pub struct Model {
    /// Base PID. The gamepad-mode alternatives are `pid | 0..=2` (SDK `V2_ALT_PID_*`, mask `0xFFF0`).
    pub pid: u16,
    /// Name as the SDK reports it in `WOOTING_USB_META.model`.
    pub name: &'static str,
    /// File name stem and layout id part: `60he-plus`.
    pub slug: &'static str,
    /// `WOOTING_DEVICE_TYPE` value.
    pub device_type: u8,
    pub max_rows: u8,
    pub max_cols: u8,
    /// Physical layouts the model ships in; each has a layout file.
    pub variants: &'static [LayoutVariant],
    /// The variant to guess when the board reports an unknown layout.
    pub default_variant: LayoutVariant,
}

/// Old Wooting One / Two PIDs (VID `0x03EB`) and the base PID of the same model on the new VID.
const LEGACY_PIDS: &[(u16, u16)] = &[(0xFF01, 0x1100), (0xFF02, 0x1200)];

const DEVICE_KEYBOARD_TKL: u8 = 1;
const DEVICE_KEYBOARD: u8 = 2;
const DEVICE_KEYBOARD_60: u8 = 3;
const DEVICE_KEYPAD_3KEY: u8 = 4;
const DEVICE_KEYBOARD_80: u8 = 5;

use LayoutVariant::{Ansi, AnsiSplit, Iso, IsoSplit, Jis};

const ANSI_ISO: &[LayoutVariant] = &[Ansi, Iso];
const ANSI_ISO_SPLIT: &[LayoutVariant] = &[Ansi, Iso, AnsiSplit, IsoSplit];
const ANSI_ISO_JIS: &[LayoutVariant] = &[Ansi, Iso, Jis];
const ANSI_ONLY: &[LayoutVariant] = &[Ansi];

const fn model(
    pid: u16,
    name: &'static str,
    slug: &'static str,
    device_type: u8,
    (max_rows, max_cols): (u8, u8),
    variants: &'static [LayoutVariant],
) -> Model {
    Model {
        pid,
        name,
        slug,
        device_type,
        max_rows,
        max_cols,
        variants,
        default_variant: Ansi,
    }
}

/// Table order is the SDK's enumeration order; `by_device_type` returns the first match.
static MODELS: &[Model] = &[
    model(
        0x1100,
        "Wooting One",
        "one",
        DEVICE_KEYBOARD_TKL,
        (6, 17),
        ANSI_ISO,
    ),
    model(
        0x1200,
        "Wooting Two",
        "two",
        DEVICE_KEYBOARD,
        (6, 21),
        ANSI_ISO,
    ),
    model(
        0x1210,
        "Wooting Two Lekker Edition",
        "two-le",
        DEVICE_KEYBOARD,
        (6, 21),
        ANSI_ISO,
    ),
    model(
        0x1220,
        "Wooting Two HE",
        "two-he",
        DEVICE_KEYBOARD,
        (6, 21),
        ANSI_ISO,
    ),
    model(
        0x1230,
        "Wooting Two HE (ARM)",
        "two-he-arm",
        DEVICE_KEYBOARD,
        (6, 21),
        ANSI_ISO,
    ),
    model(
        0x1300,
        "Wooting 60HE",
        "60he",
        DEVICE_KEYBOARD_60,
        (6, 14),
        ANSI_ISO,
    ),
    model(
        0x1310,
        "Wooting 60HE (ARM)",
        "60he-arm",
        DEVICE_KEYBOARD_60,
        (6, 14),
        ANSI_ISO,
    ),
    model(
        0x1320,
        "Wooting 60HE+",
        "60he-plus",
        DEVICE_KEYBOARD_60,
        (6, 14),
        ANSI_ISO,
    ),
    model(
        0x1340,
        "Wooting 60HE V2",
        "60he-v2",
        DEVICE_KEYBOARD_60,
        (6, 14),
        ANSI_ISO_SPLIT,
    ),
    model(
        0x1400,
        "Wooting 80HE",
        "80he",
        DEVICE_KEYBOARD_80,
        (6, 17),
        ANSI_ISO_JIS,
    ),
    model(
        0x1500,
        "Wooting UwU",
        "uwu",
        DEVICE_KEYPAD_3KEY,
        (5, 7),
        ANSI_ONLY,
    ),
    model(
        0x1510,
        "Wooting UwU RGB",
        "uwu-rgb",
        DEVICE_KEYPAD_3KEY,
        (5, 7),
        ANSI_ONLY,
    ),
];

/// `(id, JSON)` of every embedded layout file; ids are `wooting/<file stem>`.
macro_rules! layout_files {
    ($($stem:literal),* $(,)?) => {
        &[$((
            concat!("wooting/", $stem),
            include_str!(concat!("../layouts/wooting/", $stem, ".json")),
        )),*]
    };
}

static LAYOUT_FILES: &[(&str, &str)] = layout_files!(
    "one-ansi",
    "one-iso",
    "two-ansi",
    "two-iso",
    "two-le-ansi",
    "two-le-iso",
    "two-he-ansi",
    "two-he-iso",
    "two-he-arm-ansi",
    "two-he-arm-iso",
    "60he-ansi",
    "60he-iso",
    "60he-arm-ansi",
    "60he-arm-iso",
    "60he-plus-ansi",
    "60he-plus-iso",
    "60he-v2-ansi",
    "60he-v2-iso",
    "60he-v2-ansi-split",
    "60he-v2-iso-split",
    "80he-ansi",
    "80he-iso",
    "80he-jis",
    "uwu-ansi",
    "uwu-rgb-ansi",
);

pub fn all() -> &'static [Model] {
    MODELS
}

/// The model for a USB PID: a base PID, a gamepad-mode alternative (`0xFFF0` mask) or a legacy One / Two PID.
pub fn by_pid(pid: u16) -> Option<&'static Model> {
    let base = LEGACY_PIDS
        .iter()
        .find(|(legacy, _)| *legacy == pid)
        .map_or(pid & 0xFFF0, |&(_, base)| base);
    MODELS.iter().find(|m| m.pid == base)
}

/// The first model with this `WOOTING_DEVICE_TYPE`, for boards whose PID is newer than this table.
pub fn by_device_type(device_type: u8) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.device_type == device_type)
}

/// Layout id of a model and variant: `wooting/60he-plus-ansi`.
pub fn layout_id(model: &Model, v: LayoutVariant) -> String {
    format!("wooting/{}-{}", model.slug, v.slug())
}

/// The embedded layout with this id. Parsed and validated once; a file that fails is absent (the
/// tests catch that), so callers fall back to a generic grid instead of panicking.
pub fn load_layout(id: &str) -> Option<Layout> {
    static LAYOUTS: OnceLock<HashMap<String, Layout>> = OnceLock::new();
    LAYOUTS.get_or_init(parse_all).get(id).cloned()
}

/// The embedded layout with this id, or the generic grid its id names (`generic-RxC`); `None` for any other id.
pub fn load_layout_or_generic(id: &str) -> Option<Layout> {
    load_layout(id).or_else(|| {
        let (rows, cols) = Layout::parse_generic_id(id)?;
        Some(Layout::generic_grid(rows, cols))
    })
}

fn parse_all() -> HashMap<String, Layout> {
    let mut layouts = HashMap::new();
    for m in MODELS {
        for &v in m.variants {
            let id = layout_id(m, v);
            let Some((_, json)) = LAYOUT_FILES.iter().find(|(file_id, _)| *file_id == id) else {
                continue;
            };
            let Ok(layout) = Layout::from_json(json) else {
                continue;
            };
            let ok = layout.id == id
                && layout.model == m.name
                && layout.variant == v
                && layout.validate(m.max_rows, m.max_cols).is_ok();
            if ok {
                layouts.insert(id, layout);
            }
        }
    }
    layouts
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, fs, path::Path};

    use led_core::{KeyDef, KeyId};

    use super::*;

    /// Every PID of `wooting-usb.c` at v1.8.0 (l.36-57 and l.341-400):
    /// `(pid, SDK model name, device type, max_rows, max_cols)`. Update when the pinned tag changes.
    const SDK_MODELS: &[(u16, &str, u8, u8, u8)] = &[
        (0xFF01, "Wooting One", 1, 6, 17),
        (0x1100, "Wooting One", 1, 6, 17),
        (0xFF02, "Wooting Two", 2, 6, 21),
        (0x1200, "Wooting Two", 2, 6, 21),
        (0x1210, "Wooting Two Lekker Edition", 2, 6, 21),
        (0x1220, "Wooting Two HE", 2, 6, 21),
        (0x1230, "Wooting Two HE (ARM)", 2, 6, 21),
        (0x1300, "Wooting 60HE", 3, 6, 14),
        (0x1310, "Wooting 60HE (ARM)", 3, 6, 14),
        (0x1320, "Wooting 60HE+", 3, 6, 14),
        (0x1340, "Wooting 60HE V2", 3, 6, 14),
        (0x1400, "Wooting 80HE", 5, 6, 17),
        (0x1500, "Wooting UwU", 4, 5, 7),
        (0x1510, "Wooting UwU RGB", 4, 5, 7),
    ];

    fn layouts_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("layouts/wooting")
    }

    fn all_pairs() -> impl Iterator<Item = (&'static Model, LayoutVariant)> {
        all()
            .iter()
            .flat_map(|m| m.variants.iter().map(move |&v| (m, v)))
    }

    fn keys(m: &Model, v: LayoutVariant) -> HashSet<KeyId> {
        let layout = load_layout(&layout_id(m, v)).unwrap();
        layout.keys.iter().map(|k| k.id).collect()
    }

    #[test]
    fn every_sdk_pid_has_a_model_with_matching_data() {
        for &(pid, name, device_type, rows, cols) in SDK_MODELS {
            let m =
                by_pid(pid).unwrap_or_else(|| panic!("SDK PID {pid:#06x} ({name}) has no model"));
            assert_eq!(
                (m.name, m.device_type, m.max_rows, m.max_cols),
                (name, device_type, rows, cols),
                "{pid:#06x}"
            );
        }
        // Nothing in the table that the SDK does not know.
        for m in all() {
            assert!(
                SDK_MODELS.iter().any(|s| s.0 == m.pid),
                "{} not in SDK list",
                m.name
            );
        }
    }

    #[test]
    fn names_slugs_and_pids_are_unique_and_defaults_are_offered() {
        let names: HashSet<_> = all().iter().map(|m| m.name).collect();
        let slugs: HashSet<_> = all().iter().map(|m| m.slug).collect();
        let pids: HashSet<_> = all().iter().map(|m| m.pid).collect();
        assert_eq!(
            (names.len(), slugs.len(), pids.len()),
            (all().len(), all().len(), all().len())
        );
        for m in all() {
            assert!(m.variants.contains(&m.default_variant), "{}", m.name);
            assert!(
                m.pid & 0xF == 0,
                "{} base PID must have a clear low nibble",
                m.name
            );
        }
        let ids: HashSet<_> = all_pairs().map(|(m, v)| layout_id(m, v)).collect();
        assert_eq!(ids.len(), all_pairs().count(), "two layouts share an id");
    }

    #[test]
    fn by_pid_handles_alternative_and_legacy_pids() {
        assert_eq!(by_pid(0x1320).unwrap().name, "Wooting 60HE+");
        for low in 0..=2 {
            assert_eq!(by_pid(0x1320 | low).unwrap().slug, "60he-plus");
        }
        assert_eq!(by_pid(0xFF01).unwrap().slug, "one");
        assert_eq!(by_pid(0xFF02).unwrap().slug, "two");
        assert_eq!(by_pid(0x1101).unwrap().slug, "one");
        for unknown in [0x0000, 0x1600, 0x1330, 0xFF00, 0xFF03] {
            assert!(by_pid(unknown).is_none(), "{unknown:#06x}");
        }
        assert_eq!(VENDOR_IDS, &[0x31E3, 0x03EB]);
    }

    #[test]
    fn by_device_type_returns_first_model_of_the_type() {
        assert_eq!(by_device_type(1).unwrap().slug, "one");
        assert_eq!(by_device_type(2).unwrap().slug, "two");
        assert_eq!(by_device_type(3).unwrap().slug, "60he");
        assert_eq!(by_device_type(4).unwrap().slug, "uwu");
        assert_eq!(by_device_type(5).unwrap().slug, "80he");
        assert!(by_device_type(0).is_none() && by_device_type(6).is_none());
        assert!(by_device_type(u8::MAX).is_none());
    }

    #[test]
    fn every_model_variant_has_a_valid_layout() {
        for (m, v) in all_pairs() {
            let id = layout_id(m, v);
            let layout = load_layout(&id).unwrap_or_else(|| panic!("{id} missing or invalid"));
            assert_eq!(layout.id, id);
            assert_eq!(layout.model, m.name);
            assert_eq!(layout.variant, v);
            layout
                .validate(m.max_rows, m.max_cols)
                .unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        assert!(load_layout("wooting/nope-ansi").is_none());
        assert!(load_layout("").is_none());
        // A variant the model does not ship has no layout.
        assert!(load_layout("wooting/two-jis").is_none());
    }

    #[test]
    fn layout_files_match_the_table_one_to_one() {
        let on_disk: HashSet<String> = fs::read_dir(layouts_dir())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .map(|p| format!("wooting/{}", p.file_stem().unwrap().to_str().unwrap()))
            .collect();
        let wanted: HashSet<String> = all_pairs().map(|(m, v)| layout_id(m, v)).collect();
        assert_eq!(on_disk, wanted, "layout files and model table differ");
        let embedded: HashSet<String> = LAYOUT_FILES.iter().map(|(id, _)| id.to_string()).collect();
        assert_eq!(embedded, wanted, "LAYOUT_FILES and model table differ");
        assert_eq!(LAYOUT_FILES.len(), wanted.len(), "a file is embedded twice");
        // The id inside each file is its own path.
        for (id, json) in LAYOUT_FILES {
            assert_eq!(Layout::from_json(json).unwrap().id, *id);
        }
    }

    #[test]
    fn key_counts_and_blocks_fit_the_form_factor() {
        for (m, v) in all_pairs() {
            let layout = load_layout(&layout_id(m, v)).unwrap();
            let ids = keys(m, v);
            let n = layout.keys.len();
            let has = |k: KeyId| ids.contains(&k);
            let f_row = has(KeyId::F1) || has(KeyId::F12);
            let numpad = has(KeyId::Numpad5) || has(KeyId::NumLock);
            let name = &layout.id;
            match m.device_type {
                DEVICE_KEYBOARD_60 => {
                    // 64..=66 keys with the space bar as 4 or 5 slots, 63..=64 on the split variants.
                    assert!((63..=66).contains(&n), "{name}: {n} keys");
                    assert!(!f_row && !numpad, "{name}: 60% board with F-row or numpad");
                    assert!(
                        !has(KeyId::ArrowUp) && !has(KeyId::Insert),
                        "{name}: nav keys on a 60%"
                    );
                    assert!(has(KeyId::Escape) && has(KeyId::ShiftRight), "{name}");
                }
                DEVICE_KEYBOARD_80 => {
                    assert!((87..=92).contains(&n), "{name}: {n} keys");
                    assert!(f_row && !numpad && has(KeyId::ArrowUp), "{name}");
                }
                DEVICE_KEYBOARD_TKL => {
                    assert!((87..=88).contains(&n), "{name}: {n} keys");
                    assert!(f_row && !numpad && has(KeyId::PageDown), "{name}");
                }
                DEVICE_KEYBOARD => {
                    assert!((108..=109).contains(&n), "{name}: {n} keys");
                    assert!(f_row && numpad && has(KeyId::NumpadEnter), "{name}");
                }
                DEVICE_KEYPAD_3KEY => {
                    assert_eq!(n, 17, "{name}: 3 keys + 14 lightbar LEDs");
                    assert!(!f_row && !numpad && !has(KeyId::KeyA), "{name}");
                }
                other => panic!("{name}: device type {other} has no sanity rule"),
            }
        }
    }

    #[test]
    fn variant_specific_keys_are_where_the_variant_says() {
        for (m, v) in all_pairs().filter(|(m, _)| m.device_type != DEVICE_KEYPAD_3KEY) {
            let ids = keys(m, v);
            let name = layout_id(m, v);
            let iso_like = matches!(v, Iso | IsoSplit);
            assert_eq!(
                ids.contains(&KeyId::IntlBackslash),
                iso_like,
                "{name}: extra key left of Z"
            );
            let jis = v == Jis;
            for k in [
                KeyId::IntlYen,
                KeyId::IntlRo,
                KeyId::Convert,
                KeyId::NonConvert,
                KeyId::KanaMode,
            ] {
                assert_eq!(ids.contains(&k), jis, "{name}: {k}");
            }
            // `Backslash` exists on every variant: the ANSI `\` or the ISO/JIS key next to Enter.
            assert!(ids.contains(&KeyId::Backslash), "{name}");
            let split = matches!(v, AnsiSplit | IsoSplit);
            let bar = ids.contains(&KeyId::Space) || ids.iter().any(|id| id.is_space_led());
            assert_eq!(bar, !split, "{name}: space bar");
            assert_eq!(ids.contains(&KeyId::SpaceLeft), split, "{name}: SpaceLeft");
            assert_eq!(
                ids.contains(&KeyId::SpaceRight),
                split,
                "{name}: SpaceRight"
            );
        }
    }

    #[test]
    fn the_space_bar_is_one_slot_per_light_on_60_and_80_percent_boards_only() {
        for (m, v) in all_pairs() {
            let layout = load_layout(&layout_id(m, v)).unwrap();
            let name = &layout.id;
            let split = matches!(v, AnsiSplit | IsoSplit);
            let slots: Vec<&KeyDef> = layout.keys.iter().filter(|k| k.id.is_space_led()).collect();
            match (m.device_type, split) {
                (DEVICE_KEYBOARD_60 | DEVICE_KEYBOARD_80, false) => {
                    assert!(
                        layout.key(KeyId::Space).is_none(),
                        "{name}: Space and slots"
                    );
                    // The lights of each board, as `SPACE_BAR_LEDS` in generate.py lists them.
                    let lights: &[u8] = if m.slug == "60he-v2" || v == Jis {
                        &[1, 2, 3, 4, 5]
                    } else {
                        &[1, 2, 4, 5]
                    };
                    // Left to right: Space.n at cell (5, 3 + n), an equal part of the bar each, one legend.
                    let ids: Vec<_> = slots.iter().map(|k| k.id).collect();
                    assert_eq!(
                        ids,
                        lights
                            .iter()
                            .map(|&n| KeyId::SpaceLed(n))
                            .collect::<Vec<_>>(),
                        "{name}"
                    );
                    let cells: Vec<_> = slots.iter().map(|k| k.matrix).collect();
                    assert_eq!(
                        cells,
                        lights.iter().map(|&n| (5, 3 + n)).collect::<Vec<_>>(),
                        "{name}"
                    );
                    let [x, y, w, h] = slots[0].rect;
                    let bar_w = if v == Jis { 4.5 } else { 6.25 };
                    let part = bar_w / lights.len() as f32;
                    for (n, k) in slots.iter().enumerate() {
                        let want = [x + n as f32 * part, y, part, h];
                        assert!(
                            k.rect.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3),
                            "{name}: {} rect {:?} want {want:?}",
                            k.id,
                            k.rect
                        );
                    }
                    assert!((w - part).abs() < 1e-3, "{name}");
                    let legends: Vec<_> = slots.iter().map(|k| k.label.as_str()).collect();
                    let want: Vec<&str> = (0..lights.len())
                        .map(|i| if i == lights.len() / 2 { "Space" } else { "" })
                        .collect();
                    assert_eq!(legends, want, "{name}");
                    // The row order of the whole layout keeps the bar where `Space` was: after the left
                    // modifiers, before the right ones.
                    let at = layout.index_of(KeyId::SpaceLed(1)).unwrap();
                    assert_eq!(
                        layout.keys[at - 1].id,
                        if v == Jis {
                            KeyId::NonConvert
                        } else {
                            KeyId::AltLeft
                        },
                        "{name}"
                    );
                }
                // Split space bar: which LED belongs to which half is undocumented, so the three keys stay.
                // Full-size and TKL boards have no LED there: one `Space` key.
                _ => assert!(slots.is_empty(), "{name}: slots without a source"),
            }
        }
    }
    #[test]
    fn ansi_and_iso_enter_cells_follow_the_sdk_picture() {
        let cell = |slug: &str, v: LayoutVariant, k: KeyId| {
            let m = all().iter().find(|m| m.slug == slug).unwrap();
            load_layout(&layout_id(m, v))
                .unwrap()
                .key(k)
                .unwrap()
                .matrix
        };
        // SDK v1.8.0 keyboard-matrix-rows-columns.png.
        assert_eq!(cell("two", Ansi, KeyId::Escape), (0, 0));
        assert_eq!(cell("two", Ansi, KeyId::F1), (0, 2));
        assert_eq!(cell("two", Ansi, KeyId::Backslash), (2, 13));
        assert_eq!(cell("two", Iso, KeyId::Backslash), (3, 12));
        assert_eq!(cell("two", Iso, KeyId::IntlBackslash), (4, 1));
        assert_eq!(cell("two", Ansi, KeyId::Enter), (3, 13));
        assert_eq!(cell("two", Ansi, KeyId::NumpadEnter), (4, 20));
        assert_eq!(cell("two", Ansi, KeyId::Space), (5, 6));
        assert_eq!(cell("one", Ansi, KeyId::ArrowRight), (5, 16));
        // The 60% boards use the full-size cells for rows 1..5, Escape in the ` cell.
        assert_eq!(cell("60he-plus", Ansi, KeyId::Escape), (1, 0));
        assert_eq!(cell("60he-plus", Ansi, KeyId::ShiftRight), (4, 13));
    }
}
