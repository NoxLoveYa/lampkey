//! A palette sweeping across the board.
//! M2: implemented by the effects session. This stub draws black and never asks to run again.

use led_core::{Direction, Rgb};

use crate::{Effect, FrameCtx, Next, Rgba};

// M2: implemented by the effects session (parameters are kept for it; unread until then).
#[allow(dead_code)]
pub(crate) struct Wave {
    speed: f32,
    direction: Direction,
    palette: Vec<Rgb>,
}

impl Wave {
    pub(crate) fn new(speed: f32, direction: Direction, palette: Vec<Rgb>) -> Self {
        Self {
            speed,
            direction,
            palette,
        }
    }
}

impl Effect for Wave {
    fn render(&mut self, _ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        // M2: implemented by the effects session
        out.fill(Rgba::opaque(Rgb::BLACK));
        Next::Static
    }
}
