//! The keys of a board for assistive technology: where they are and what they are called.

use std::collections::BTreeMap;

use led_core::{KeyId, Layout};

use crate::BoardKey;

/// The rows of `BoardView.keys`, in the order of the layout. A key in `labels` also says what it is set to. They
/// change with the layout, the selection and the labels only, never with a frame.
pub fn board_keys(
    layout: &Layout,
    selected: &[KeyId],
    labels: &BTreeMap<KeyId, String>,
) -> Vec<BoardKey> {
    layout
        .keys
        .iter()
        .map(|key| {
            let [x, y, w, h] = key.rect;
            let mut said = name(layout, key.id);
            if let Some(label) = labels.get(&key.id) {
                said = format!("{said}, set to {label}");
            }
            BoardKey {
                x,
                y,
                w,
                h,
                name: said.into(),
                selected: selected.contains(&key.id),
            }
        })
        .collect()
}

/// `KeyA` is "A", `ShiftLeft` "Shift Left", `Numpad7` "Numpad 7". The lights of a space bar are counted
/// among those the board has.
fn name(layout: &Layout, key: KeyId) -> String {
    if key.is_space_led() {
        let count = layout.space_lights().count();
        let before = layout
            .space_lights()
            .take_while(|&light| light != key)
            .count();
        return format!("Space bar, part {} of {count}", before + 1);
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
        let layout = test_layout("60he-plus-ansi");
        for (key, want) in [
            (KeyId::KeyA, "A"),
            (KeyId::Digit7, "7"),
            (KeyId::F11, "F11"),
            (KeyId::ShiftLeft, "Shift Left"),
            (KeyId::Numpad7, "Numpad 7"),
            (KeyId::SpaceLed(2), "Space bar, part 2 of 4"),
            (KeyId::SpaceLed(4), "Space bar, part 3 of 4"),
        ] {
            assert_eq!(name(&layout, key), want);
        }
        let five = test_layout("60he-v2-ansi");
        assert_eq!(name(&five, KeyId::SpaceLed(3)), "Space bar, part 3 of 5");
    }

    #[test]
    fn every_key_of_a_board_has_its_own_name() {
        let layout = test_layout("two-he-iso");
        let keys = board_keys(&layout, &[KeyId::KeyG], &BTreeMap::new());
        let mut names: Vec<_> = keys.iter().map(|k| k.name.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), layout.keys.len());
        assert_eq!(keys.iter().filter(|k| k.selected).count(), 1);
    }
}
