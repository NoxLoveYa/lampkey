//! A color fading in and out.
//! M2: implemented by the effects session. This stub draws black and never asks to run again.

use led_core::Rgb;

use crate::{Effect, FrameCtx, Next, Rgba};

// M2: implemented by the effects session (parameters are kept for it; unread until then).
#[allow(dead_code)]
pub(crate) struct Breathing {
    color: Rgb,
    speed: f32,
}

impl Breathing {
    pub(crate) fn new(color: Rgb, speed: f32) -> Self {
        Self { color, speed }
    }
}

impl Effect for Breathing {
    fn render(&mut self, _ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        // M2: implemented by the effects session
        out.fill(Rgba::opaque(Rgb::BLACK));
        Next::Static
    }
}
