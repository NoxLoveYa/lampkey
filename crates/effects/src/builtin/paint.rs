//! Listed keys opaque, the others transparent.
//! M2: implemented by the effects session. This stub draws black and never asks to run again.

use std::collections::BTreeMap;

use led_core::{KeyId, Rgb};

use crate::{Effect, FrameCtx, Next, Rgba};

// M2: implemented by the effects session (parameters are kept for it; unread until then).
#[allow(dead_code)]
pub(crate) struct Paint {
    keys: BTreeMap<KeyId, Rgb>,
}

impl Paint {
    pub(crate) fn new(keys: BTreeMap<KeyId, Rgb>) -> Self {
        Self { keys }
    }
}

impl Effect for Paint {
    fn render(&mut self, _ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        // M2: implemented by the effects session
        out.fill(Rgba::opaque(Rgb::BLACK));
        Next::Static
    }
}
