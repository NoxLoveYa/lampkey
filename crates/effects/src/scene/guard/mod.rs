//! What every reactive scene gets on top of what it draws: the whole space bar answers, and no key strobes.

mod bar;
mod limiter;

pub(crate) use self::limiter::Limiters;

use self::bar::Bar;
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

pub(super) struct Guard {
    scene: Box<dyn Effect>,
    speed: f32,
    bar: Bar,
    limiters: Limiters,
}

impl Guard {
    pub(super) fn new(scene: Box<dyn Effect>, speed: f32) -> Self {
        Self {
            scene,
            speed,
            bar: Bar::default(),
            limiters: Limiters::default(),
        }
    }
}

impl Effect for Guard {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let next = self.scene.render(ctx, out);
        let fading = self.bar.answer(ctx, self.speed, out);
        self.limiters.limit(ctx, out);
        if fading {
            next.merge(next_frame(ctx.t))
        } else {
            next
        }
    }

    fn needs_input(&self) -> bool {
        self.scene.needs_input()
    }
}
