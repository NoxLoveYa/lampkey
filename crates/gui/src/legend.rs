//! Legend colour of a key cap, from the colour drawn (mockup README, "Key legends").

use led_core::Rgb;

/// Soft near-black and near-white first, pure black and white when the soft pair can't reach this ratio.
const MIN_CONTRAST: f32 = 4.6;
const SOFT: [Rgb; 2] = [Rgb::new(12, 12, 14), Rgb::new(246, 246, 248)];
const PURE: [Rgb; 2] = [Rgb::BLACK, Rgb::WHITE];

/// WCAG 2.x relative luminance.
fn luminance(c: Rgb) -> f32 {
    let lin = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The legend colour for a cap of colour `cap`. The better of black and white always reaches 4.58:1.
pub fn ink_for(cap: Rgb) -> Rgb {
    for [dark, light] in [SOFT, PURE] {
        let (on_dark, on_light) = (contrast(cap, dark), contrast(cap, light));
        if on_dark.max(on_light) >= MIN_CONTRAST || [dark, light] == PURE {
            return if on_dark >= on_light { dark } else { light };
        }
    }
    unreachable!("the pure pair answers in the loop")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_caps_get_light_ink_and_light_caps_dark_ink() {
        assert_eq!(ink_for(Rgb::new(26, 29, 36)), SOFT[1]);
        assert_eq!(ink_for(Rgb::WHITE), SOFT[0]);
        assert_eq!(ink_for(Rgb::new(255, 255, 0)), SOFT[0]);
    }

    #[test]
    fn mid_tones_fall_back_to_pure_black_or_white() {
        // A cap where the soft pair stays under 4.6 but pure black does not.
        let cap = Rgb::new(118, 118, 118);
        let ink = ink_for(cap);
        assert!(ink == Rgb::BLACK || ink == Rgb::WHITE, "{ink}");
        assert!(contrast(cap, ink) >= MIN_CONTRAST);
    }

    #[test]
    fn every_grey_reaches_the_floor() {
        for v in 0..=255u8 {
            let cap = Rgb::new(v, v, v);
            assert!(contrast(cap, ink_for(cap)) >= 4.58, "grey {v}");
        }
    }

    #[test]
    fn any_color_gets_an_ink_it_can_be_read_with() {
        // Pressed caps are darkened colors, so the legend must cope with every one.
        for r in (0..=255u8).step_by(15) {
            for g in (0..=255u8).step_by(15) {
                for b in (0..=255u8).step_by(15) {
                    let cap = Rgb::new(r, g, b);
                    assert!(contrast(cap, ink_for(cap)) >= 4.5, "{cap}");
                }
            }
        }
    }

    #[test]
    fn saturated_colors_reach_the_floor() {
        for cap in [
            Rgb::new(255, 0, 0),
            Rgb::new(0, 255, 0),
            Rgb::new(0, 0, 255),
            Rgb::new(255, 0, 255),
            Rgb::new(0, 255, 255),
        ] {
            assert!(contrast(cap, ink_for(cap)) >= 4.58, "{cap}");
        }
    }
}
