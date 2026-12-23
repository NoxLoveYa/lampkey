//! What every reactive scene gets on top of what it draws: the whole space bar answers, and every press shows.

mod bar;
mod flash;

use led_core::Rgb;

use self::{bar::Bar, flash::Flash};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// How bright a key is over a black layer, `0.0..=1.0`: its brightest channel.
fn value(px: Rgba) -> f32 {
    f32::from(px.rgb.r.max(px.rgb.g).max(px.rgb.b)) * f32::from(px.a) / (255.0 * 255.0)
}

pub(super) struct Guard {
    scene: Box<dyn Effect>,
    speed: f32,
    bar: Bar,
    flash: Flash,
}

impl Guard {
    /// `color` and `second` are the scene's first two colours.
    pub(super) fn new(scene: Box<dyn Effect>, speed: f32, color: Rgb, second: Option<Rgb>) -> Self {
        Self {
            scene,
            speed,
            bar: Bar::default(),
            flash: Flash::new(color, second),
        }
    }
}

impl Effect for Guard {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let next = self.scene.render(ctx, out);
        let fading = self.bar.answer(ctx, self.speed, out);
        let flashing = self.flash.answer(ctx, self.speed, out);
        if fading || flashing {
            next.merge(next_frame(ctx.t))
        } else {
            next
        }
    }

    fn needs_input(&self) -> bool {
        self.scene.needs_input()
    }
}
