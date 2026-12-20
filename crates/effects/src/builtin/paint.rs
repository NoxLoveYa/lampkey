//! Listed keys opaque, the others transparent.

use std::collections::BTreeMap;

use led_core::{KeyId, Rgb};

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
            *px = self.keys.get(key).map_or(Rgba::CLEAR, |c| Rgba::opaque(*c));
        }
        Next::Static
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{grid, key, ms, render};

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
}
