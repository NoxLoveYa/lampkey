//! Rules of the layer stack that the Layers screen shows, as plain functions: where a new layer goes, which
//! layers an upper one hides, and where a dragged card lands.
//! `layers[0]` is the top layer, as in the profile.

use led_core::{BlendMode, EffectKind, EffectSpec, Layer, Rgb, Role};

use crate::roles;

/// The effects that draw on every key: Static, Breathing, Wave, Spectrum and the scenes that cover. Paint draws
/// only its keys and the reactive effects only what is pressed.
pub fn fills_every_key(kind: EffectKind) -> bool {
    match kind {
        EffectKind::Scene(scene) => scene.covers(),
        kind => matches!(
            kind,
            EffectKind::Static | EffectKind::Breathing | EffectKind::Wave | EffectKind::Spectrum
        ),
    }
}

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

/// True when `layer` hides everything below it: visible, fully opaque, every key, no mask, and a mode that lets
/// nothing through. Under Blend what is below shows wherever the layer is not fully lit, so only a still colour
/// at full light hides it: an effect that moves or dims has keys that do not.
fn hides_below(layer: &Layer) -> bool {
    layer.enabled
        && layer.opacity >= 1.0
        && layer.mask.is_none()
        && fills_every_key(layer.effect.kind())
        && match (layer.blend, &layer.effect) {
            (BlendMode::Cover, _) => true,
            (BlendMode::Blend, EffectSpec::Static { colors, .. }) => {
                layer.brightness >= 1.0 && stays_full(colors)
            }
            _ => false,
        }
}

/// True when every colour of the gradient through `colors` has a channel at 255. Between two stops that is sure
/// only for a channel both have full: halfway from red to green no channel is.
fn stays_full(colors: &[Rgb]) -> bool {
    let share = |a: &Rgb, b: &Rgb| [(a.r, b.r), (a.g, b.g), (a.b, b.b)].contains(&(255, 255));
    match colors {
        [] => false,
        [only] => share(only, only),
        _ => colors.windows(2).all(|pair| share(&pair[0], &pair[1])),
    }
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
    fn cover(kind: EffectKind) -> Layer {
        Layer {
            blend: BlendMode::Cover,
            ..layer(kind)
        }
    }

    fn still(colors: &[Rgb]) -> Layer {
        Layer::new(EffectSpec::Static {
            colors: colors.to_vec(),
            direction: led_core::Direction::Right,
        })
    }

    #[test]
    fn a_visible_opaque_full_key_cover_layer_covers_everything_below() {
        use EffectKind::*;
        let layers = [layer(Paint), cover(Wave), cover(Static), layer(Paint)];
        assert_eq!(covered_by(&layers), [None, None, Some(1), Some(1)]);
    }

    #[test]
    fn under_blend_only_a_still_colour_at_full_light_hides() {
        let hides = |top: Layer| covered_by(&[top, layer(EffectKind::Wave)])[1].is_some();
        let (red, green, pink) = (
            Rgb::new(255, 0, 0),
            Rgb::new(0, 255, 0),
            Rgb::new(255, 0, 128),
        );
        assert!(hides(still(&[red])));
        assert!(hides(still(&[red, pink])), "red stays full between them");
        assert!(!hides(still(&[red, green])), "halfway is half lit");
        assert!(!hides(still(&[Rgb::new(254, 254, 254)])));
        assert!(!hides(still(&[red, Rgb::BLACK])));
        let dimmed = Layer {
            brightness: 0.9,
            ..still(&[red])
        };
        assert!(!hides(dimmed));
        assert!(!hides(layer(EffectKind::Wave)), "a moving effect");
        for mode in BlendMode::ALL {
            let top = Layer {
                blend: mode,
                ..still(&[red])
            };
            let full = matches!(mode, BlendMode::Blend | BlendMode::Cover);
            assert_eq!(hides(top), full, "{mode:?}");
        }
        // Cover hides with any effect that fills every key, but not with one that leaves keys out.
        assert!(hides(cover(EffectKind::Wave)));
        assert!(!hides(cover(EffectKind::Ripple)));
    }

    #[test]
    fn hidden_translucent_masked_and_partial_layers_cover_nothing() {
        use EffectKind::*;
        let mut layers: Vec<Layer> = [Wave, Static, Breathing, Ripple, Paint].map(cover).into();
        layers[0].enabled = false;
        layers[1].opacity = 0.99;
        layers[2].mask = Some(Default::default());
        assert_eq!(covered_by(&layers), [None; 5]);
        // The first cover found from the top is the one named, even when a lower one covers too.
        let layers = [cover(Static), cover(Spectrum), layer(Paint)];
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
