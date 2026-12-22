//! "Mix": how a layer meets the ones below it, as the rows of a menu with a picture each.

use led_core::{BlendMode, Layer, Layout};

use crate::{
    MenuRow,
    draw::{Board, Place, Style},
    thumbs,
};

/// The radius of a picture in the menu, as in `ui/parts/menu.slint`.
const RADIUS: f32 = 6.0;

pub(super) fn name(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Blend => "Blend",
        BlendMode::Cover => "Cover",
        BlendMode::Add => "Add",
        BlendMode::Brightest => "Brightest",
        BlendMode::Tint => "Tint",
        BlendMode::Reveal => "Reveal",
        BlendMode::CutOut => "Cut out",
        BlendMode::Contrast => "Contrast",
    }
}

fn help(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Blend => "Dark keys show the layer below, dim keys mix with it",
        BlendMode::Cover => "Hides the layers below, dark keys too",
        BlendMode::Add => "Adds its light to the layers below",
        BlendMode::Brightest => "The brighter light wins",
        BlendMode::Tint => "Colours the layers below, their motion stays",
        BlendMode::Reveal => "Shows the layers below only where this one is lit",
        BlendMode::CutOut => "Turns the layers below off where this one is lit",
        BlendMode::Contrast => "Stands out against any colour below",
    }
}

/// The mode of a row; none for -1.
pub(super) fn at(row: i32) -> Option<BlendMode> {
    BlendMode::ALL.get(usize::try_from(row).ok()?).copied()
}

pub(super) fn row_of(mode: BlendMode) -> i32 {
    BlendMode::ALL
        .iter()
        .position(|&m| m == mode)
        .map_or(-1, |i| i as i32)
}

/// A layer below layer `i` is lit, so there is something to mix with.
pub(super) fn can(layers: &[Layer], i: usize) -> bool {
    layers.iter().skip(i + 1).any(Layer::is_active)
}

/// The rows, in the order of [`BlendMode::ALL`]. `layers` begins with the chosen one; like its card, a picture shows it
/// at full strength, also while it is hidden: at 10 % all modes would look the same.
pub(super) fn rows(
    layout: &Layout,
    layers: &[Layer],
    size: (u32, u32),
    dark: bool,
    scale: f32,
) -> Vec<MenuRow> {
    let mut layers = layers.to_vec();
    let now = layers.first().map(|l| l.blend);
    BlendMode::ALL
        .into_iter()
        .map(|mode| {
            if let Some(chosen) = layers.first_mut() {
                chosen.enabled = true;
                chosen.opacity = 1.0;
                chosen.blend = mode;
            }
            // Without the margin of a cover: every pixel of a key counts here.
            let place = Place::fit(layout.size, size, 0.0, f32::MAX);
            let mut board = Board::new(layout, place, Style::card(dark, scale, RADIUS));
            MenuRow {
                text: name(mode).into(),
                sub: help(mode).into(),
                picture: board.draw(&thumbs::still(layout, &layers)),
                checked: now == Some(mode),
                ..MenuRow::default()
            }
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec, Rgb};

    use super::*;
    use crate::sample;

    #[test]
    fn every_mode_has_a_row_and_words_of_its_own() {
        for (i, mode) in BlendMode::ALL.into_iter().enumerate() {
            assert_eq!(at(row_of(mode)), Some(mode));
            assert!(name(mode).len() <= 9, "it has to fit on a card");
            let same = |m: &BlendMode| name(*m) == name(mode) || help(*m) == help(mode);
            assert_eq!(BlendMode::ALL.iter().position(same), Some(i));
        }
        assert_eq!((at(-1), at(8)), (None, None));
    }

    #[test]
    fn only_a_lit_layer_below_can_be_mixed_with() {
        let layer = Layer::new(EffectSpec::solid(Rgb::WHITE));
        let mut layers = vec![layer.clone(), layer.clone(), layer];
        let all = |layers: &[Layer]| [0, 1, 2].map(|i| can(layers, i));
        assert_eq!(all(&layers), [true, true, false]);
        layers[2].enabled = false;
        assert_eq!(all(&layers), [true, false, false]);
        layers[1].opacity = 0.0;
        assert_eq!(all(&layers), [false, false, false]);
        assert!(!can(&[], 0));
    }

    #[test]
    fn a_picture_shows_the_layer_in_its_mode_also_when_it_is_hidden() {
        // Half-lit red over blue: no two modes give the same colour.
        let mut top = Layer::new(EffectSpec::solid(Rgb::new(200, 90, 0)));
        top.brightness = 0.6;
        (top.enabled, top.opacity, top.blend) = (false, 0.1, BlendMode::Tint);
        let mut below = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        below.brightness = 0.7;
        let layout = sample::ansi_60(false);
        let rows = rows(&layout, &[top, below], (80, 30), true, 1.0);
        let pictures: Vec<_> = rows
            .iter()
            .map(|r| r.picture.to_rgb8().unwrap().as_bytes().to_vec())
            .collect();
        for (i, a) in pictures.iter().enumerate() {
            assert!(!pictures[..i].contains(a), "{}", rows[i].text);
        }
        let checked: Vec<_> = rows.iter().filter(|r| r.checked).collect();
        assert_eq!(checked.len(), 1);
        assert_eq!(checked[0].text, "Tint");
    }
}
