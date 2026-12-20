//! The wave's palette presets of the inspector (mockup: Rainbow, Ocean, Sunset, Accent).

use led_core::{Rgb, effect::rainbow_palette};

use crate::picker::Hsv;

pub const NAMES: [&str; 4] = ["Rainbow", "Ocean", "Sunset", "Accent"];

/// The Azure accent of the Dark theme, the base of the Accent preset.
const ACCENT: Rgb = Rgb::new(0x60, 0xb6, 0xfa);

fn hsv(h: f32, s: f32, v: f32) -> Rgb {
    Hsv { h, s, v }.to_rgb()
}

/// The colors of preset `i`. The wave blends its last stop back into the first, so each preset is a loop.
pub fn colors(i: usize) -> Vec<Rgb> {
    match i {
        0 => rainbow_palette(),
        1 => [175.0, 200.0, 225.0, 200.0]
            .map(|h| hsv(h, 0.9, 1.0))
            .to_vec(),
        2 => [330.0, 355.0, 35.0, 355.0]
            .map(|h| hsv(h, 0.85, 1.0))
            .to_vec(),
        _ => {
            let base = Hsv::from_rgb(ACCENT, 0.0);
            [0.25, 0.62, 1.0, 0.62]
                .map(|v| hsv(base.h, base.s, v))
                .to_vec()
        }
    }
}

/// The preset a palette equals, if any.
pub fn preset_of(palette: &[Rgb]) -> Option<usize> {
    (0..NAMES.len()).find(|&i| colors(i) == palette)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec, Layer};

    use super::*;

    #[test]
    fn presets_are_valid_wave_palettes_and_distinct() {
        for (i, name) in NAMES.iter().enumerate() {
            let mut layer = Layer::new(EffectSpec::default_for(EffectKind::Wave));
            if let EffectSpec::Wave { palette, .. } = &mut layer.effect {
                *palette = colors(i);
            }
            assert_eq!(layer.validate(), Ok(()), "{name}");
            assert_eq!(preset_of(&colors(i)), Some(i));
        }
        assert_eq!(preset_of(&[Rgb::WHITE, Rgb::BLACK]), None);
    }

    #[test]
    fn the_default_wave_is_the_rainbow_preset() {
        let EffectSpec::Wave { palette, .. } = EffectSpec::default_for(EffectKind::Wave) else {
            panic!("wave")
        };
        assert_eq!(preset_of(&palette), Some(0));
    }
}
