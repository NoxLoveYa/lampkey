//! Listed keys opaque, the others transparent. A segmented space bar reads `Space` for each of its slots,
//! and a one-LED bar shows the average of the painted `Space.n` (`led_core::color::lookup_color`).

use std::collections::BTreeMap;

use led_core::{KeyId, Rgb, color::lookup_color};

use crate::{Effect, FrameCtx, Next, Rgba};

pub(crate) struct Paint {
    keys: BTreeMap<KeyId, Rgb>,
}

impl Paint {
    pub(crate) fn new(keys: BTreeMap<KeyId, Rgb>) -> Self {
        Self { keys }
    }
}

impl Effect for Paint {
    /// Painted keys are opaque, the rest stay [`Rgba::CLEAR`]. Never changes by itself: `Static`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        for (px, key) in out.iter_mut().zip(ctx.keys) {
            *px = lookup_color(&self.keys, *key).map_or(Rgba::CLEAR, Rgba::opaque);
        }
        Next::Static
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{bar_grid, grid, key, ms, render};

    #[test]
    fn painted_keys_are_opaque_and_the_rest_clear() {
        let red = Rgb::new(255, 0, 0);
        let blue = Rgb::new(0, 0, 255);
        // Grid(99) is not on the board: ignored.
        let keys = BTreeMap::from([(key(0), red), (key(2), blue), (key(99), red)]);
        let (out, next) = render(&mut Paint::new(keys), &grid(1, 4), ms(500), &[]);
        assert_eq!(
            out,
            [
                Rgba::opaque(red),
                Rgba::CLEAR,
                Rgba::opaque(blue),
                Rgba::CLEAR
            ]
        );
        assert_eq!(next, Next::Static);
    }

    #[test]
    fn a_space_entry_fills_the_five_slots_and_segments_fill_their_own() {
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        // An old profile: `Space` paints all 5 slots.
        let keys = BTreeMap::from([(KeyId::Space, red)]);
        let (out, _) = render(&mut Paint::new(keys), &bar_grid(true), ms(0), &[]);
        assert_eq!(out[0], Rgba::CLEAR);
        assert!(out[1..].iter().all(|px| *px == Rgba::opaque(red)));
        // Segments: their own slot, `Space` for the others, and the slot wins.
        let keys = BTreeMap::from([(KeyId::Space, red), (KeyId::SpaceLed(2), blue)]);
        let (out, _) = render(&mut Paint::new(keys), &bar_grid(true), ms(0), &[]);
        assert_eq!(out[1..], [red, blue, red, red, red].map(Rgba::opaque));
        // Only segments: the others stay clear.
        let keys = BTreeMap::from([(KeyId::SpaceLed(5), blue)]);
        let (out, _) = render(&mut Paint::new(keys), &bar_grid(true), ms(0), &[]);
        assert_eq!(
            out[1..],
            [
                Rgba::CLEAR,
                Rgba::CLEAR,
                Rgba::CLEAR,
                Rgba::CLEAR,
                Rgba::opaque(blue)
            ]
        );
    }

    #[test]
    fn a_one_led_bar_shows_the_average_of_the_painted_segments() {
        let keys = BTreeMap::from([
            (KeyId::SpaceLed(1), Rgb::new(200, 0, 0)),
            (KeyId::SpaceLed(5), Rgb::new(0, 100, 0)),
        ]);
        let (out, _) = render(&mut Paint::new(keys), &bar_grid(false), ms(0), &[]);
        assert_eq!(out, [Rgba::CLEAR, Rgba::opaque(Rgb::new(100, 50, 0))]);
    }
}
