//! The ready-made colours of Customise: a few blends that change the colours of a layer and nothing else.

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

/// The first six stand on the screen, all of them in the menu "More". Each has a hue or a contrast no other has.
pub(super) const BLENDS: [(&str, &[Rgb]); 8] = [
    (
        "Star Yume",
        &[rgb(0x1fe0ff), rgb(0x0a28ff), rgb(0x6a18ff), rgb(0xff1f62)],
    ),
    ("Lacquer", &[rgb(0xffb08a), rgb(0xff1226), rgb(0x7a0018)]),
    ("Kingfisher", &[rgb(0x0090ff), rgb(0xe8fff4), rgb(0xff6a1a)]),
    ("Absinthe", &[rgb(0xd8ff1a), rgb(0x3ddc3a), rgb(0x008f6a)]),
    ("Magnolia", &[rgb(0xffe9f2), rgb(0xff6fae), rgb(0xc4007a)]),
    (
        "Stained glass",
        &[rgb(0xff2a3c), rgb(0xffb300), rgb(0x00c86e), rgb(0x1460ff)],
    ),
    (
        "Candlelight",
        &[rgb(0xfff3d0), rgb(0xffc21a), rgb(0xa86400)],
    ),
    ("Tidepool", &[rgb(0x00ffd0), rgb(0x00b4c8), rgb(0x005a96)]),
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
