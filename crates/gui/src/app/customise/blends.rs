//! The ready-made colours of Customise: well-known blends that change the colours of a layer and nothing else.

use led_core::Rgb;
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

use super::super::stage::to_color;
use crate::CustomiseBlend;

/// Stops of a blend on screen: 13 show two, three, four, five and seven colours exactly.
const STOPS: usize = 13;
/// The picture in the menu, twice the 44 x 20 it has there.
const PICTURE: (u32, u32) = (88, 40);

const fn rgb(code: u32) -> Rgb {
    Rgb::new((code >> 16) as u8, (code >> 8) as u8, code as u8)
}

/// The first six stand on the screen, all of them in the menu "More".
pub(super) const BLENDS: [(&str, &[Rgb]); 12] = [
    ("Sunset", &[rgb(0xc2185b), rgb(0xff7043), rgb(0xffca28)]),
    ("Glacier", &[rgb(0xffffff), rgb(0x7fdbff), rgb(0x1e6bff)]),
    ("Aurora", &[rgb(0x00ffa3), rgb(0x00b3ff), rgb(0x7a5cff)]),
    ("Synthwave", &[rgb(0xff2fb3), rgb(0x7a2cff), rgb(0x00e5ff)]),
    ("Wildfire", &[rgb(0xff2a00), rgb(0xff7a00), rgb(0xffd000)]),
    (
        "Rainbow",
        &[
            rgb(0xff0000),
            rgb(0xffff00),
            rgb(0x00ff00),
            rgb(0x00ffff),
            rgb(0x0000ff),
            rgb(0xff00ff),
        ],
    ),
    ("Candy", &[rgb(0xff6fb5), rgb(0xffd1f0), rgb(0x8fd3ff)]),
    ("Lagoon", &[rgb(0x00c9a7), rgb(0xc4fcef)]),
    ("Forest", &[rgb(0x0b6623), rgb(0x3cb043), rgb(0xb2ff59)]),
    ("Ocean", &[rgb(0x0b3d91), rgb(0x1e88e5), rgb(0x4dd0e1)]),
    (
        "Pastel",
        &[
            rgb(0xffb3ba),
            rgb(0xffdfba),
            rgb(0xffffba),
            rgb(0xbaffc9),
            rgb(0xbae1ff),
        ],
    ),
    ("Cyber", &[rgb(0x00e5ff), rgb(0xff2fb3)]),
];

/// The colour `at` (0 to 1) of the way through `colors`.
fn blend_at(colors: &[Rgb], at: f32) -> Rgb {
    let last = colors.len() - 1;
    let place = at.clamp(0.0, 1.0) * last as f32;
    let i = (place as usize).min(last);
    super::mix(colors[i], colors[(i + 1).min(last)], place - i as f32)
}

/// The blend for its button.
pub(super) fn row(&(name, colors): &(&str, &[Rgb])) -> CustomiseBlend {
    let stops: Vec<slint::Color> = (0..STOPS)
        .map(|i| to_color(blend_at(colors, i as f32 / (STOPS - 1) as f32)))
        .collect();
    CustomiseBlend {
        name: name.into(),
        stops: stops.as_slice().into(),
    }
}

/// The blend for its row in the menu.
pub(super) fn picture(colors: &[Rgb]) -> Image {
    let (width, height) = PICTURE;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
    for (i, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = i as u32 % width;
        let c = blend_at(colors, x as f32 / (width - 1) as f32);
        *pixel = Rgb8Pixel::new(c.r, c.g, c.b);
    }
    Image::from_rgb8(buffer)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use led_core::effect::{MAX_COLORS, MIN_COLORS};

    use super::*;

    #[test]
    fn a_blend_fits_every_effect_and_has_a_name_of_its_own() {
        let names: BTreeSet<&str> = BLENDS.iter().map(|(name, _)| *name).collect();
        assert_eq!(names.len(), BLENDS.len());
        for (name, colors) in BLENDS {
            assert!(
                (MIN_COLORS.max(2)..=MAX_COLORS).contains(&colors.len()),
                "{name}"
            );
            // Bright enough for the lights of a keyboard, at every place.
            for i in 0..=20 {
                let c = blend_at(colors, i as f32 / 20.0);
                assert!(c.r.max(c.g).max(c.b) >= 96, "{name} is dark at {i}: {c}");
            }
        }
    }

    #[test]
    fn a_blend_goes_through_its_colours() {
        let (a, b, c) = (Rgb::new(200, 0, 0), Rgb::new(0, 100, 0), Rgb::new(0, 0, 50));
        assert_eq!(blend_at(&[a, b, c], 0.0), a);
        assert_eq!(blend_at(&[a, b, c], 0.25), Rgb::new(100, 50, 0));
        assert_eq!(blend_at(&[a, b, c], 0.5), b);
        assert_eq!(blend_at(&[a, b, c], 1.0), c);
        assert_eq!(blend_at(&[a], 0.7), a);
    }
}
