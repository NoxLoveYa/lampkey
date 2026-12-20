//! Reactive: a ring leaves each pressed key.
//! M2: implemented by the effects session. This stub draws black and returns `Next::Static`; the
//! real effect returns `At` while rings are in flight and `OnInput` when idle.

use led_core::Rgb;

use crate::{Effect, FrameCtx, Next, Rgba};

// M2: implemented by the effects session (parameters are kept for it; unread until then).
#[allow(dead_code)]
pub(crate) struct Ripple {
    color: Rgb,
    speed: f32,
}

impl Ripple {
    pub(crate) fn new(color: Rgb, speed: f32) -> Self {
        Self { color, speed }
    }
}

impl Effect for Ripple {
    fn render(&mut self, _ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        // M2: implemented by the effects session
        out.fill(Rgba::opaque(Rgb::BLACK));
        Next::Static
    }

    fn needs_input(&self) -> bool {
        true
    }
}
