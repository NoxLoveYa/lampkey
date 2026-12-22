//! Where the keyboard goes in a picture. Everything is in whole physical pixels, and the case starts on even ones:
//! the light behind it is drawn in blocks of 2 x 2.

/// The part of the keyboard a close-up shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crop {
    TopLeft,
    Letters,
    BottomRight,
}

/// Rim of the case around the keys, in key units.
pub const RIM: f32 = 0.34;
/// The case with its rims and the strip under it is this much larger than the keys, in key units.
const AROUND: [f32; 2] = [0.68, 0.83];
/// The light of a keyboard is drawn this far around the case, in key units.
const LIGHT: f32 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Size of the picture.
    pub width: u32,
    pub height: u32,
    /// Top left corner of the first key, and the size of one key unit.
    pub x: i32,
    pub y: i32,
    pub unit: i32,
}

pub fn even(v: f32) -> i32 {
    (v / 2.0).round() as i32 * 2
}

impl Place {
    fn at(
        (width, height): (u32, u32),
        unit: f32,
        x: impl Fn(f32) -> f32,
        y: impl Fn(f32) -> f32,
    ) -> Self {
        let unit = unit.floor().max(1.0);
        Self {
            width,
            height,
            x: even(x(unit)),
            y: even(y(unit)),
            unit: unit as i32,
        }
    }

    /// The whole keyboard in the middle of the picture, as large as it fits with `margin` pixels around the case,
    /// but no key unit larger than `max_unit` pixels.
    pub fn fit([bw, bh]: [f32; 2], size: (u32, u32), margin: f32, max_unit: f32) -> Self {
        let (w, h) = (size.0 as f32, size.1 as f32);
        let unit = ((w - 2.0 * margin) / (bw + AROUND[0]))
            .min((h - 2.0 * margin) / (bh + AROUND[1]))
            .min(max_unit);
        Self::at(
            size,
            unit,
            |u| (w - bw * u) / 2.0,
            |u| (h - bh * u) / 2.0 - u * 0.05,
        )
    }

    /// The whole keyboard for a `BoardView` of `view` pixels, with its light. The keyboard is as large as it fits
    /// with `margin` pixels around the case, but no key unit larger than `max_unit` pixels. The picture ends where the light
    /// does, so it can be smaller than the view, which shows it in its middle.
    pub fn stage(board: [f32; 2], view: (u32, u32), margin: [f32; 2], max_unit: f32) -> Self {
        let room = |side: u32, margin: f32| (side as f32 - 2.0 * margin).max(1.0);
        let unit = (room(view.0, margin[0]) / (board[0] + AROUND[0]))
            .min(room(view.1, margin[1]) / (board[1] + AROUND[1]))
            .min(max_unit)
            .floor()
            .max(1.0);
        let side = |view: u32, keys: f32, around: f32| {
            let lit = ((keys + around + 2.0 * LIGHT) * unit).ceil() as u32;
            // The same parity as the view, or its middle would lie between two pixels.
            view.min(lit + (lit ^ view) % 2)
        };
        let size = (
            side(view.0, board[0], AROUND[0]),
            side(view.1, board[1], AROUND[1]),
        );
        Self::fit(board, size, 0.0, unit)
    }

    /// A part of the keyboard, larger than the picture.
    pub fn close_up([bw, bh]: [f32; 2], size: (u32, u32), crop: Crop) -> Self {
        let (w, h) = (size.0 as f32, size.1 as f32);
        match crop {
            Crop::TopLeft => Self::at(size, w / 8.6, |u| u * 0.95, |u| u * 0.95),
            Crop::BottomRight => Self::at(
                size,
                w / 8.6,
                |u| w - (bw + 0.95) * u,
                |u| h - (bh + 1.0) * u,
            ),
            // The letters: 4.3 units from the left and in the last 5 rows, where every full layout has them.
            Crop::Letters => Self::at(
                size,
                w / 6.4,
                |u| {
                    if bw > 11.0 {
                        -4.3 * u
                    } else {
                        (w - bw * u) / 2.0
                    }
                },
                |u| h / 2.0 - (bh - 2.5) * u,
            ),
        }
    }

    /// The point of the picture in key units.
    pub fn to_units(&self, x: f32, y: f32) -> (f32, f32) {
        let u = self.unit as f32;
        ((x - self.x as f32) / u, (y - self.y as f32) / u)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fitted_keyboard_is_whole_centred_and_on_even_pixels() {
        for size in [(1100, 420), (1951, 777), (301, 171), (96, 40), (3, 2)] {
            for board in [[15.0, 5.0], [17.0, 6.5], [22.5, 6.5], [7.0, 5.0]] {
                let p = Place::fit(board, size, 0.0, 87.0);
                assert_eq!((p.x % 2, p.y % 2), (0, 0));
                assert!(p.unit >= 1 && p.unit <= 87);
                if size.0 < 90 {
                    continue;
                }
                let right = p.x as f32 + board[0] * p.unit as f32;
                assert!(p.x > 0 && right < size.0 as f32, "{size:?} {board:?} {p:?}");
                assert!(
                    (p.x as f32 - (size.0 as f32 - right)).abs() <= 3.0,
                    "centred"
                );
                assert!(p.y as f32 + (board[1] + RIM) * p.unit as f32 <= size.1 as f32);
            }
        }
    }

    #[test]
    fn a_stage_is_no_larger_than_its_light() {
        // A small window: all of it. A large one: the keyboard with its light, in the middle.
        let small = Place::stage([15.0, 5.0], (1100, 638), [40.0, 100.0], 58.0);
        assert_eq!((small.width, small.height, small.unit), (1100, 638, 58));
        let view = (2881, 1527);
        let large = Place::stage([15.0, 5.0], view, [60.0, 150.0], 87.0);
        assert_eq!(large.unit, 87);
        assert!(large.width < 1900 && large.height < 1040, "{large:?}");
        assert_eq!((large.width % 2, large.height % 2), (1, 1));
        let tiny = Place::stage([15.0, 5.0], (3, 2), [40.0, 40.0], 58.0);
        assert_eq!((tiny.width, tiny.height, tiny.unit), (3, 2, 1));
    }

    #[test]
    fn a_close_up_is_filled_with_keys_where_it_should_be() {
        let size = (326, 178);
        let first = Place::close_up([15.0, 5.0], size, Crop::TopLeft);
        assert!(first.x > 0 && first.y > 0);
        let last = Place::close_up([15.0, 5.0], size, Crop::BottomRight);
        assert!(last.x < 0 && last.y < 0);
        let mid = Place::close_up([22.5, 6.5], size, Crop::Letters);
        let (x0, y0) = mid.to_units(0.0, 0.0);
        let (x1, y1) = mid.to_units(326.0, 178.0);
        assert!(x0 > 0.0 && y0 > 0.0 && x1 < 15.0 && y1 < 6.5, "{mid:?}");
    }
}
