//! Every key one color.

use led_core::Rgb;

use crate::{Effect, FrameCtx, Next, Rgba};

pub(crate) struct Static {
    color: Rgb,
}

impl Static {
    pub(crate) fn new(color: Rgb) -> Self {
        Self { color }
    }
}

impl Effect for Static {
    fn render(&mut self, _ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        out.fill(Rgba::opaque(self.color));
        Next::Static
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::Layout;

    use super::*;
    use crate::KeyGrid;

    #[test]
    fn fills_every_key_and_never_asks_to_run_again() {
        let grid = KeyGrid::from_layout(&Layout::generic_grid(2, 3));
        let ctx = grid.ctx(Duration::from_secs(3), Duration::from_millis(33), &[]);
        let mut out = vec![Rgba::CLEAR; grid.len()];
        let color = Rgb::new(1, 2, 3);
        assert_eq!(Static::new(color).render(&ctx, &mut out), Next::Static);
        assert!(out.iter().all(|px| *px == Rgba::opaque(color)));
    }
}
