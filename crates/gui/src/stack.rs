//! Rules of the layer stack that the Layers screen shows, as plain functions: where a new layer goes and
//! where a dragged card lands.
//! `layers[0]` is the top layer, as in the profile.

use led_core::{EffectKind, Layer, Role};

use crate::roles;

/// Where a new layer of `kind` goes: under every layer whose role lies further up, so nothing it lights covers what
/// moves over the base, reacts to typing or was painted. The first base goes to the bottom.
pub fn insert_index(layers: &[Layer], kind: EffectKind) -> usize {
    let role = kind.role();
    if role == Role::Base && !roles::has_base(layers) {
        return layers.len();
    }
    layers
        .iter()
        .position(|l| l.effect.kind().role() <= role)
        .unwrap_or(layers.len())
}

/// `look` with the layers of `preset` that it lacks, each where its role belongs (`layers[0]` on top), and the place
/// of the one laid last. "Use" of a preset without a base does this, and the preview of one shows it.
pub fn lay_over(look: &[Layer], preset: &[Layer]) -> (Vec<Layer>, Option<usize>) {
    let mut merged = look.to_vec();
    let mut last = None;
    // From the lowest up: a new layer goes on top of its role.
    for layer in preset.iter().rev().filter(|l| !look.contains(l)) {
        let at = insert_index(&merged, layer.effect.kind());
        merged.insert(at, layer.clone());
        last = Some(at);
    }
    (merged, last)
}

/// The layer whose place a card held at `(x, y)` takes: `x` and `y` count cards from the first one, `columns` are side
/// by side. Past an end of a row it is the last one there. `None`: it is held away from the pile.
pub fn pile_index((x, y): (f32, f32), columns: usize, len: usize) -> Option<usize> {
    let rows = len.div_ceil(columns.max(1));
    if len == 0 || y < -1.0 || y > rows as f32 {
        return None;
    }
    let near = |v: f32, n: usize| v.round().clamp(0.0, n.saturating_sub(1) as f32) as usize;
    Some((near(y, rows) * columns + near(x, columns)).min(len - 1))
}

/// How far, in rows, row `row` shifts while row `from` is dragged over `target`: the rows between them make room.
pub fn make_room(row: usize, from: usize, target: usize) -> i32 {
    if row == from {
        0
    } else if from < target && row > from && row <= target {
        -1
    } else if target < from && row >= target && row < from {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use led_core::{EffectSpec, Scene};

    use super::*;

    fn layer(kind: EffectKind) -> Layer {
        Layer::new(EffectSpec::default_for(kind))
    }

    fn stack(kinds: &[EffectKind]) -> Vec<Layer> {
        kinds.iter().map(|&k| layer(k)).collect()
    }

    const DRIFT: EffectKind = EffectKind::Scene(Scene::Fireflies);
    const PRESS: EffectKind = EffectKind::Ripple;

    #[test]
    fn a_new_layer_goes_over_its_own_role_and_under_the_ones_further_up() {
        use EffectKind::*;
        let layers = stack(&[Paint, PRESS, DRIFT, Static]);
        assert_eq!(insert_index(&layers, Wave), 3, "directly above the base");
        assert_eq!(insert_index(&layers, DRIFT), 2);
        assert_eq!(insert_index(&layers, Fade), 1);
        assert_eq!(insert_index(&layers, Paint), 0);
        // The newest of two bases is the one that shows.
        assert_eq!(insert_index(&stack(&[PRESS, Wave, Static]), Breathing), 1);
        for kind in [Static, DRIFT, PRESS, Paint] {
            assert_eq!(insert_index(&[], kind), 0, "{kind:?}");
        }
    }

    #[test]
    fn the_first_base_goes_to_the_bottom() {
        use EffectKind::*;
        assert_eq!(insert_index(&stack(&[Paint, DRIFT]), Wave), 2);
        // A base that was dragged over a reactive layer is not what the look stands on.
        assert_eq!(insert_index(&stack(&[Static, PRESS]), Wave), 2);
        assert_eq!(insert_index(&stack(&[PRESS]), DRIFT), 1);
    }

    #[test]
    fn a_preset_is_laid_with_only_the_layers_the_look_lacks() {
        use EffectKind::*;
        let look = stack(&[PRESS, Static]);
        let (merged, last) = lay_over(&look, &stack(&[Paint, PRESS, Wave]));
        assert_eq!(merged, stack(&[Paint, PRESS, Wave, Static]));
        assert_eq!(last, Some(0));
        // All there already: nothing changes.
        assert_eq!(lay_over(&merged, &look), (merged.clone(), None));
    }

    #[test]
    fn a_held_card_takes_the_nearest_place_of_the_pile() {
        assert_eq!(pile_index((1.0, 0.0), 6, 3), Some(1));
        assert_eq!(pile_index((1.49, 0.3), 6, 3), Some(1));
        assert_eq!(pile_index((0.51, -0.4), 6, 3), Some(1));
        assert_eq!(pile_index((-4.0, 0.0), 6, 3), Some(0), "over the left edge");
        assert_eq!(pile_index((9.0, 0.0), 6, 3), Some(2), "past the last card");
        // Two rows of 8: the second one begins with layer 9.
        assert_eq!(pile_index((0.2, 0.8), 8, 11), Some(8));
        assert_eq!(pile_index((7.0, 1.0), 8, 11), Some(10));
        assert_eq!(pile_index((9.0, 0.0), 8, 11), Some(7), "not the next row");
        // Up over the keyboard, or below the window.
        assert_eq!(pile_index((1.0, -1.1), 6, 3), None);
        assert_eq!(pile_index((1.0, 1.1), 6, 3), None);
        assert_eq!(pile_index((0.0, 0.0), 6, 0), None);
    }

    #[test]
    fn the_rows_between_the_drag_and_its_target_make_room() {
        // Dragging row 1 down to 3: rows 2 and 3 move up, the rest stay.
        let shifts: Vec<i32> = (0..5).map(|r| make_room(r, 1, 3)).collect();
        assert_eq!(shifts, [0, 0, -1, -1, 0]);
        // Dragging row 3 up to 1: rows 1 and 2 move down.
        let shifts: Vec<i32> = (0..5).map(|r| make_room(r, 3, 1)).collect();
        assert_eq!(shifts, [0, 1, 1, 0, 0]);
        assert_eq!((0..4).map(|r| make_room(r, 2, 2)).sum::<i32>(), 0);
    }
}
