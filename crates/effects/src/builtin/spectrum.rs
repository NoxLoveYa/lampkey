//! Every key one hue, cycling.
//! M2: implemented by the effects session. This stub draws black and never asks to run again.

use led_core::Rgb;

use crate::{Effect, FrameCtx, Next, Rgba};

// M2: implemented by the effects session (parameters are kept for it; unread until then).
#[allow(dead_code)]
pub(crate) struct Spectrum {
    speed: f32,
}

impl Spectrum {
    pub(crate) fn new(speed: f32) -> Self {
        Self { speed }
    }
}

impl Effect for Spectrum {
    fn render(&mut self, _ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        // M2: implemented by the effects session
        out.fill(Rgba::opaque(Rgb::BLACK));
        Next::Static
    }
}
