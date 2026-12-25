//! The one layout of this crate.

use std::sync::OnceLock;

use led_core::Layout;

pub const LAYOUT_ID: &str = "qwertykey/qk61-he-phantom-ansi";

const PHANTOM: &str = include_str!("../layouts/qwertykey/qk61-he-phantom-ansi.json");

/// The embedded layout with this id, or the generic grid its id names (`generic-RxC`); `None` for any other id.
pub fn load_layout_or_generic(id: &str) -> Option<Layout> {
    static LAYOUT: OnceLock<Option<Layout>> = OnceLock::new();
    if id == LAYOUT_ID {
        // A file that does not parse is absent; the tests catch that.
        return LAYOUT
            .get_or_init(|| Layout::from_json(PHANTOM).ok())
            .clone();
    }
    let (rows, cols) = Layout::parse_generic_id(id)?;
    Some(Layout::generic_grid(rows, cols))
}

#[cfg(test)]
mod tests {
    use led_core::{KeyId, Rgb};

    use super::*;
    use crate::slots::{self, COLS, ROWS};

    /// Each key with the slot the vendor's web app gives it for this board.
    #[test]
    fn every_key_of_the_layout_lights_its_own_slot() {
        let layout = load_layout_or_generic(LAYOUT_ID).expect("the file parses");
        layout.validate(ROWS, COLS).expect("the layout is valid");
        assert_eq!(layout.id, LAYOUT_ID);
        assert!(!layout.verified);
        let rows: [(usize, &str); 5] = [
            (
                22,
                "Escape Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal _ Backspace",
            ),
            (
                44,
                "Tab KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight _ Backslash",
            ),
            (
                66,
                "CapsLock _ KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote _ Enter",
            ),
            (
                88,
                "ShiftLeft _ KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash _ _ ShiftRight",
            ),
            (
                110,
                "ControlLeft MetaLeft AltLeft _ _ _ Space _ _ _ AltRight ContextMenu ControlRight _ Fn",
            ),
        ];
        let mut want = Vec::new();
        for (start, names) in rows {
            for (offset, name) in names.split(' ').enumerate() {
                if name != "_" {
                    want.push((name.parse::<KeyId>().unwrap(), start + offset));
                }
            }
        }
        let got: Vec<(KeyId, usize)> = layout
            .keys
            .iter()
            .map(|key| {
                let frame: Vec<Rgb> = layout
                    .keys
                    .iter()
                    .map(|k| {
                        if k.id == key.id {
                            Rgb::WHITE
                        } else {
                            Rgb::BLACK
                        }
                    })
                    .collect();
                let lit: Vec<usize> = slots::from_frame(&layout, &frame)
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| **c != Rgb::BLACK)
                    .map(|(i, _)| i)
                    .collect();
                assert_eq!(lit.len(), 1, "{}", key.id);
                (key.id, lit[0])
            })
            .collect();
        assert_eq!(got, want);
    }
}
