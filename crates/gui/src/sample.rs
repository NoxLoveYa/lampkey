//! A 60 % keyboard (ANSI or ISO) in layout units. It is the dimmed drawing behind the "Connect a keyboard"
//! empty state, and the layout the tests and the off-screen screenshots use.

use led_core::{KeyDef, KeyId, Layout, LayoutVariant};

/// `(key, legend, width in key units)`, left to right.
type Row = Vec<(KeyId, &'static str, f32)>;

fn letters(keys: &[(KeyId, &'static str)]) -> Row {
    keys.iter().map(|&(k, l)| (k, l, 1.0)).collect()
}

fn rows(iso: bool) -> [Row; 5] {
    use KeyId::*;
    let mut r0 = letters(&[
        (Backquote, "`"),
        (Digit1, "1"),
        (Digit2, "2"),
        (Digit3, "3"),
        (Digit4, "4"),
        (Digit5, "5"),
        (Digit6, "6"),
        (Digit7, "7"),
        (Digit8, "8"),
        (Digit9, "9"),
        (Digit0, "0"),
        (Minus, "-"),
        (Equal, "="),
    ]);
    r0.push((Backspace, "Bksp", 2.0));

    let mut r1 = vec![(Tab, "Tab", 1.5)];
    r1.extend(letters(&[
        (KeyQ, "Q"),
        (KeyW, "W"),
        (KeyE, "E"),
        (KeyR, "R"),
        (KeyT, "T"),
        (KeyY, "Y"),
        (KeyU, "U"),
        (KeyI, "I"),
        (KeyO, "O"),
        (KeyP, "P"),
        (BracketLeft, "["),
        (BracketRight, "]"),
    ]));

    let mut r2 = vec![(CapsLock, "Caps", 1.75)];
    r2.extend(letters(&[
        (KeyA, "A"),
        (KeyS, "S"),
        (KeyD, "D"),
        (KeyF, "F"),
        (KeyG, "G"),
        (KeyH, "H"),
        (KeyJ, "J"),
        (KeyK, "K"),
        (KeyL, "L"),
        (Semicolon, ";"),
        (Quote, "'"),
    ]));

    let mut r3 = if iso {
        vec![(ShiftLeft, "Shift", 1.25), (IntlBackslash, "\\", 1.0)]
    } else {
        vec![(ShiftLeft, "Shift", 2.25)]
    };
    r3.extend(letters(&[
        (KeyZ, "Z"),
        (KeyX, "X"),
        (KeyC, "C"),
        (KeyV, "V"),
        (KeyB, "B"),
        (KeyN, "N"),
        (KeyM, "M"),
        (Comma, ","),
        (Period, "."),
        (Slash, "/"),
    ]));
    r3.push((ShiftRight, "Shift", 2.75));

    if iso {
        r2.push((Backslash, "#", 1.0));
    } else {
        r1.push((Backslash, "\\", 1.5));
        r2.push((Enter, "Enter", 2.25));
    }

    let r4 = vec![
        (ControlLeft, "Ctrl", 1.25),
        (MetaLeft, "Win", 1.25),
        (AltLeft, "Alt", 1.25),
        (Space, "Space", 6.25),
        (AltRight, "Alt", 1.25),
        (Fn, "Fn", 1.25),
        (ContextMenu, "Menu", 1.25),
        (ControlRight, "Ctrl", 1.25),
    ];
    [r0, r1, r2, r3, r4]
}

/// The layout, 15 x 5 key units, one matrix cell per key (row, position in the row).
pub fn ansi_60(iso: bool) -> Layout {
    let mut keys = Vec::new();
    for (row, cells) in rows(iso).into_iter().enumerate() {
        let mut x = 0.0;
        for (col, (id, label, w)) in cells.into_iter().enumerate() {
            keys.push(KeyDef {
                id,
                label: label.into(),
                rect: [x, row as f32, w, 1.0],
                matrix: (row as u8, col as u8),
            });
            x += w;
        }
    }
    if iso {
        // The ISO Enter spans two rows; its bounding rect is the lower, narrower part's width.
        keys.push(KeyDef {
            id: KeyId::Enter,
            label: "Enter".into(),
            rect: [13.75, 1.0, 1.25, 2.0],
            matrix: (1, 14),
        });
    }
    Layout {
        id: if iso {
            "sample-60-iso"
        } else {
            "sample-60-ansi"
        }
        .into(),
        name: if iso {
            "Sample 60% ISO"
        } else {
            "Sample 60% ANSI"
        }
        .into(),
        model: "Sample".into(),
        variant: if iso {
            LayoutVariant::Iso
        } else {
            LayoutVariant::Ansi
        },
        verified: true,
        keys,
        size: [15.0, 5.0],
    }
}

/// The ANSI board with Esc in its corner, as most 60 % boards are printed.
pub fn ansi_61() -> Layout {
    let mut layout = ansi_60(false);
    layout.keys[0].id = KeyId::Escape;
    layout.keys[0].label = "Esc".into();
    layout
}

/// Runs `f` on `layout`, or on the sample keyboard when there is none.
pub fn with_layout<R>(layout: Option<&Layout>, f: impl FnOnce(&Layout) -> R) -> R {
    match layout {
        Some(layout) => f(layout),
        None => f(&ansi_60(false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_variants_are_valid_layouts() {
        for iso in [false, true] {
            let l = ansi_60(iso);
            l.validate(6, 21)
                .unwrap_or_else(|e| panic!("iso {iso}: {e}"));
            assert_eq!(l.keys.len(), if iso { 62 } else { 61 });
        }
    }

    #[test]
    fn only_iso_has_the_extra_key_left_of_z() {
        assert!(ansi_60(false).key(KeyId::IntlBackslash).is_none());
        let iso = ansi_60(true);
        assert!(iso.key(KeyId::IntlBackslash).is_some());
        assert_eq!(iso.key(KeyId::Enter).unwrap().rect[3], 2.0);
    }
}
