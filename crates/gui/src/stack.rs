//! Rules of the layer stack that the Lighting screen shows, as plain functions: where a new layer goes, which
//! layers an upper one hides, and where a dragged card lands.
//! `layers[0]` is the top layer, as in the profile.

use led_core::{
    EffectKind, Layer,
};

/// The effects that draw on every key: Static, Breathing, Wave, Spectrum and the scenes that cover. Paint draws
/// only its keys and the reactive effects only what is pressed, so layers below show through them.
pub fn fills_every_key(kind: EffectKind) -> bool {
    match kind {
        EffectKind::Scene(scene) => scene.covers(),
        kind => matches!(
            kind,
            EffectKind::Static | EffectKind::Breathing | EffectKind::Wave | EffectKind::Spectrum
        ),
    }
}

/// Where a new layer of `kind` goes. Paint and the reactive effects go on top. A full-key effect goes just
/// above the highest full-key layer (or at the bottom when there is none), so it never covers what the user
/// painted or what reacts to typing.
pub fn insert_index(layers: &[Layer], kind: EffectKind) -> usize {
    if !fills_every_key(kind) {
        return 0;
    }
    layers
        .iter()
        .position(|l| fills_every_key(l.effect.kind()))
        .unwrap_or(layers.len())
}

/// True when `layer` hides everything below it: visible, fully opaque, every key, no mask.
fn hides_below(layer: &Layer) -> bool {
    layer.enabled
        && layer.opacity >= 1.0
        && layer.mask.is_none()
        && fills_every_key(layer.effect.kind())
}

/// For each layer, the index of the topmost layer above it that hides it.
pub fn covered_by(layers: &[Layer]) -> Vec<Option<usize>> {
    let mut cover = None;
    layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let here = cover;
            if cover.is_none() && hides_below(layer) {
                cover = Some(i);
            }
            here
        })
        .collect()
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
    use led_core::EffectSpec;

    use super::*;

    fn layer(kind: EffectKind) -> Layer {
        Layer::new(EffectSpec::default_for(kind))
    }

    fn stack(kinds: &[EffectKind]) -> Vec<Layer> {
        kinds.iter().map(|&k| layer(k)).collect()
    }

    #[test]
    fn full_key_effects_go_above_the_highest_full_key_layer() {
        use EffectKind::*;
        let layers = stack(&[Paint, Ripple, Wave, Static]);
        assert_eq!(insert_index(&layers, Breathing), 2, "just above the Wave");
        assert_eq!(insert_index(&layers, Static), 2);
        assert_eq!(insert_index(&layers, Spectrum), 2);
        assert_eq!(insert_index(&layers, Wave), 2);
    }

    #[test]
    fn a_full_key_effect_with_none_below_goes_to_the_bottom() {
        use EffectKind::*;
        assert_eq!(insert_index(&[], Static), 0);
        let layers = stack(&[Paint, Fade]);
        assert_eq!(insert_index(&layers, Wave), 2, "under paint and reactive");
    }

    #[test]
    fn paint_and_reactive_effects_always_go_on_top() {
        use EffectKind::*;
        let layers = stack(&[Static, Wave]);
        for kind in [Paint, Ripple, Fade] {
            assert_eq!(insert_index(&layers, kind), 0, "{kind:?}");
        }
        assert_eq!(insert_index(&[], Paint), 0);
    }

    #[test]
    fn a_visible_opaque_full_key_layer_covers_everything_below() {
        use EffectKind::*;
        let layers = stack(&[Paint, Wave, Static, Paint]);
        assert_eq!(covered_by(&layers), [None, None, Some(1), Some(1)]);
    }

    #[test]
    fn hidden_translucent_masked_and_partial_layers_cover_nothing() {
        use EffectKind::*;
        let mut layers = stack(&[Wave, Static, Breathing, Ripple, Paint]);
        layers[0].enabled = false;
        layers[1].opacity = 0.99;
        layers[2].mask = Some(Default::default());
        assert_eq!(covered_by(&layers), [None; 5]);
        // The first cover found from the top is the one named, even when a lower one covers too.
        let layers = stack(&[Static, Spectrum, Paint]);
        assert_eq!(covered_by(&layers), [None, Some(0), Some(0)]);
        assert!(covered_by(&[]).is_empty());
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
