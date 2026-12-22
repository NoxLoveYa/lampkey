//! The keys of a board for assistive technology: where they are and what they are called.

use led_core::{KeyId, Layout, key::SPACE_LEDS};

use crate::BoardKey;

/// The rows of `BoardView.keys`, in the order of the layout. They change with the layout and the selection only,
/// never with a frame.
pub fn board_keys(layout: &Layout, selected: &[KeyId]) -> Vec<BoardKey> {
    layout
        .keys
        .iter()
        .map(|key| {
            let [x, y, w, h] = key.rect;
            BoardKey {
                x,
                y,
                w,
                h,
                name: name(key.id).into(),
                selected: selected.contains(&key.id),
            }
        })
        .collect()
}

/// `KeyA` is "A", `ShiftLeft` "Shift Left", `Numpad7` "Numpad 7".
fn name(key: KeyId) -> String {
    if let KeyId::SpaceLed(n) = key {
        return format!("Space bar, part {n} of {SPACE_LEDS}");
    }
    let id = key.to_string();
    if let Some(rest) = id.strip_prefix("Key").or_else(|| id.strip_prefix("Digit")) {
        return rest.to_owned();
    }
    let mut out = String::new();
    let mut last = ' ';
    for c in id.chars() {
        let word = c.is_ascii_uppercase() || (c.is_ascii_digit() && last.is_ascii_lowercase());
        if word && !out.is_empty() {
            out.push(' ');
        }
        out.push(c);
        last = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::test_layout;

    #[test]
    fn names_are_words() {
        for (key, want) in [
            (KeyId::KeyA, "A"),
            (KeyId::Digit7, "7"),
            (KeyId::F11, "F11"),
            (KeyId::ShiftLeft, "Shift Left"),
            (KeyId::Numpad7, "Numpad 7"),
            (KeyId::SpaceLed(2), "Space bar, part 2 of 5"),
        ] {
            assert_eq!(name(key), want);
        }
    }

    #[test]
    fn every_key_of_a_board_has_its_own_name() {
        let layout = test_layout("two-he-iso");
        let keys = board_keys(&layout, &[KeyId::KeyG]);
        let mut names: Vec<_> = keys.iter().map(|k| k.name.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), layout.keys.len());
        assert_eq!(keys.iter().filter(|k| k.selected).count(), 1);
    }
}
