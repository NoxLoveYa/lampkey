//! A stroke icon drawn once into an image. Slint's software renderer rasterises a `Path` at every repaint but only
//! copies an image, and the marks of the roles lie over moving pictures.

use std::{cell::RefCell, collections::HashMap};

use slint::{Image, Rgba8Pixel, SharedPixelBuffer, SharedString};
use swash::zeno::{Cap, Fill, Join, Mask, Stroke, Style, Transform};

/// The line on the 24 grid of the icons (`ui/parts/icon.slint`).
const WEIGHT: f32 = 2.0;

/// `glyph` (path data on a 24 grid) as large as `size` physical pixels: white, its coverage in the alpha, so that
/// `colorize` gives it any colour. Fitted as Slint fits an `Icon`: the line stays inside the square.
pub fn icon_mask(glyph: &str, size: f32, filled: bool) -> SharedPixelBuffer<Rgba8Pixel> {
    let side = size.ceil().max(1.0) as u32;
    let line = WEIGHT * size / 24.0;
    let scale = ((size - line) / 24.0).max(f32::EPSILON);
    let fit = Transform::scale(scale, scale).then_translate(line / 2.0, line / 2.0);
    let coverage = |style: Style| {
        let mut alpha = vec![0u8; (side * side) as usize];
        Mask::new(glyph)
            .size(side, side)
            .style(style)
            .transform(Some(fit))
            .render_into(&mut alpha, None);
        alpha
    };
    // The transform scales the line too, so its width is given on the grid.
    let mut stroke = Stroke::new(line / scale);
    stroke.cap(Cap::Round).join(Join::Round);
    let mut alpha = coverage(stroke.into());
    if filled {
        for (a, inside) in alpha.iter_mut().zip(coverage(Fill::NonZero.into())) {
            *a += (u16::from(inside) * u16::from(255 - *a) / 255) as u8;
        }
    }
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    for (pixel, a) in pixels.make_mut_slice().iter_mut().zip(alpha) {
        *pixel = Rgba8Pixel::new(255, 255, 255, a);
    }
    pixels
}

/// [`icon_mask`] with the pictures already drawn kept: every card asks for the same few.
pub fn icon_masks() -> impl Fn(SharedString, f32, bool) -> Image {
    let drawn = RefCell::new(HashMap::new());
    move |glyph, size, filled| {
        drawn
            .borrow_mut()
            .entry((glyph.clone(), size.to_bits(), filled))
            .or_insert_with(|| Image::from_rgba8(icon_mask(&glyph, size, filled)))
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_drawn_inside_its_square_and_a_filled_one_covers_more() {
        const DIAMOND: &str = "M12 6l9 6-9 6-9-6 9-6z";
        let inked =
            |p: &SharedPixelBuffer<Rgba8Pixel>| p.as_slice().iter().filter(|p| p.a > 0).count();
        let lines = icon_mask(DIAMOND, 17.5, false);
        assert_eq!((lines.width(), lines.height()), (18, 18));
        let solid = icon_mask(DIAMOND, 17.5, true);
        assert!(inked(&lines) > 0 && inked(&solid) > inked(&lines));
        let centre = 9 * 18 + 8;
        assert_eq!(
            (lines.as_slice()[centre].a, solid.as_slice()[centre].a),
            (0, 255)
        );
        assert_eq!(solid.as_slice()[0].a, 0);
    }
}
