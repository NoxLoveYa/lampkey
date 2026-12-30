//! What differs between layouts that should be alike: the variants of one model, and the models of one brand that share
//! a variant and a size.

use led_core::{KeyDef, KeyId, Layout, LayoutVariant};

use super::check::{Board, Finding, Level, same, units};

fn brand(l: &Layout) -> &str {
    l.id.split('/').next().unwrap_or_default()
}

/// Every difference between boards that belong together.
pub fn compare(boards: &[Board]) -> Vec<Finding> {
    let mut out = Vec::new();
    for (i, board) in boards.iter().enumerate() {
        let l = &board.layout;
        // the plain variant this one was made from
        let base = match l.variant {
            LayoutVariant::Ansi => None,
            LayoutVariant::Iso | LayoutVariant::Jis | LayoutVariant::AnsiSplit => {
                Some(LayoutVariant::Ansi)
            }
            LayoutVariant::IsoSplit => Some(LayoutVariant::Iso),
        };
        if let Some(b) = base.and_then(|v| {
            boards
                .iter()
                .map(|b| &b.layout)
                .find(|b| brand(b) == brand(l) && b.model == l.model && b.variant == v)
        }) {
            differences(l, b, "variant", b.variant.label(), &mut out);
        }
        if let Some(b) = boards[..i].iter().map(|b| &b.layout).find(|b| {
            brand(b) == brand(l)
                && b.model != l.model
                && b.variant == l.variant
                && same(b.size[0], l.size[0])
                && same(b.size[1], l.size[1])
        }) {
            differences(l, b, "sibling", &b.model, &mut out);
        }
    }
    out
}

/// Whether a variant is known to change this key: where it stands, what it is called or whether it is there.
fn varies(variant: LayoutVariant, id: KeyId, bottom: bool) -> bool {
    use KeyId::*;
    match variant {
        LayoutVariant::Ansi => false,
        LayoutVariant::Iso => matches!(id, Backslash | Enter | ShiftLeft | IntlBackslash),
        LayoutVariant::Jis => {
            bottom
                || matches!(
                    id,
                    Backslash | Enter | Backspace | ShiftRight | IntlYen | IntlRo
                )
        }
        LayoutVariant::AnsiSplit | LayoutVariant::IsoSplit => {
            id.base() == Space || matches!(id, SpaceLeft | SpaceRight | Vendor1)
        }
    }
}

/// Whether the caps of a variant say something else on this key.
fn relabels(variant: LayoutVariant, id: KeyId) -> bool {
    use KeyId::*;
    variant == LayoutVariant::Jis
        && matches!(
            id,
            Backquote | Minus | Equal | BracketLeft | BracketRight | CapsLock | Semicolon | Quote
        )
}

fn differences(
    l: &Layout,
    other: &Layout,
    check: &'static str,
    name: &str,
    out: &mut Vec<Finding>,
) {
    let mut say = |keys: &[KeyId], text: String| {
        out.push(Finding::new(Level::Oddity, check, &l.id, keys, text));
    };
    let of_variant = check == "variant";
    let bottom = l
        .key(KeyId::ControlLeft)
        .map_or(f32::INFINITY, |k| k.rect[1]);
    let expected = |k: &KeyDef| {
        of_variant
            && varies(
                l.variant,
                k.id,
                same(k.rect[1], bottom) && !k.id.to_string().starts_with("Arrow"),
            )
    };

    if of_variant && !(same(l.size[0], other.size[0]) && same(l.size[1], other.size[1])) {
        let [w, h] = other.size.map(units);
        say(&[], format!("The {name} board measures {w} by {h}."));
    }
    // the bar is one thing: a different number of lights is one difference
    let bar = |l: &Layout| l.space_lights().collect::<Vec<_>>();
    let (own_bar, other_bar) = (bar(l), bar(other));
    let bars_differ = own_bar != other_bar;
    // a split bar is another one by design, and so is the bar in a JIS bottom row
    if bars_differ && !(of_variant && varies(l.variant, KeyId::Space, true)) {
        let count = |b: &[KeyId]| if b.is_empty() { 1 } else { b.len() };
        let extra: Vec<KeyId> = own_bar
            .iter()
            .chain(&other_bar)
            .copied()
            .filter(|id| !own_bar.contains(id) || !other_bar.contains(id))
            .collect();
        say(
            &extra,
            format!(
                "The space bar has {} lights. The {name} has {}.",
                count(&own_bar),
                count(&other_bar)
            ),
        );
    }
    let skip = |k: &KeyDef| expected(k) || (bars_differ && k.id.base() == KeyId::Space);

    for k in l.keys.iter().filter(|k| !skip(k)) {
        let (row, col) = k.matrix;
        let Some(o) = other.key(k.id) else {
            // the same place with another key on it, or a key more
            match other.keys.iter().find(|o| o.matrix == k.matrix) {
                Some(o) if l.key(o.id).is_none() => say(
                    &[k.id],
                    format!(
                        "{} is at cell {row},{col}, where the {name} has {}.",
                        k.id, o.id
                    ),
                ),
                _ => say(&[k.id], format!("The {name} has no {}.", k.id)),
            }
            continue;
        };
        if o.matrix != k.matrix {
            let (r, c) = o.matrix;
            say(
                &[k.id],
                format!("{} uses cell {row},{col}, on the {name} {r},{c}.", k.id),
            );
        }
        if !k.rect.iter().zip(o.rect).all(|(a, b)| same(*a, b)) {
            let at = |r: [f32; 4]| {
                let [x, y, w, h] = r.map(units);
                format!("{x},{y} and measures {w} by {h}")
            };
            say(
                &[k.id],
                format!(
                    "{} stands at {}; on the {name} at {}.",
                    k.id,
                    at(k.rect),
                    at(o.rect)
                ),
            );
        }
        if o.label != k.label && !(of_variant && relabels(l.variant, k.id)) {
            say(
                &[k.id],
                format!(
                    "{} says \"{}\", on the {name} \"{}\".",
                    k.id, k.label, o.label
                ),
            );
        }
    }
    for o in other.keys.iter().filter(|o| !skip(o)) {
        let replaced = l
            .keys
            .iter()
            .any(|k| k.matrix == o.matrix && other.key(k.id).is_none());
        if l.key(o.id).is_none() && !replaced {
            say(&[], format!("The {name} has {}, this one does not.", o.id));
        }
    }
}
