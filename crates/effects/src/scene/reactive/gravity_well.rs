//! Reactive: a pressed key falls in and becomes a black hole. Bright arms wind into it, and the light of the
//! layers below goes dark around it. Held, it grows.

use led_core::{Direction, Rgb};

use super::super::{
    canvas::Canvas,
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Rgba};

/// Seconds at speed 1.0: the shortest a well stays open, and how long it takes to close.
const OPEN: f32 = 0.55;
const CLOSE: f32 = 0.45;
/// Wider than high, like a disc seen from the side: a board has room to the left and right only.
const TILT: f32 = 1.5;
/// Radians per second the arms turn, and how tightly they wind.
const SPIN: f32 = 7.0;
const WIND: f32 = 3.0;
/// More than this many wells at once drop the oldest.
const MAX_WELLS: usize = 10;

pub(crate) struct GravityWell {
    colors: Vec<Rgb>,
    speed: f32,
    wells: Touches,
    canvas: Canvas,
}

impl GravityWell {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            wells: Touches::new(MAX_WELLS),
            canvas: Canvas::new(),
        }
    }
}

impl Effect for GravityWell {
    /// Hot in the first colour at the rim of the hole, the last where the arms begin.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.wells.take(ctx);
        self.wells
            .retain(ctx.t, self.speed, |n| n.age < n.held.max(OPEN) + CLOSE);
        self.canvas.begin(ctx);
        for well in self.wells.iter() {
            let n = well.times(ctx.t, self.speed);
            let mass = 1.0 - (-n.held / 1.1).exp();
            let shut = match n.gone {
                Some(_) => smoothstep(0.0, CLOSE, n.age - n.held.max(OPEN)),
                None => 0.0,
            };
            let open = (1.0 - (-n.age / 0.07).exp()) * (1.0 - shut);
            let reach = (2.5 + 3.0 * mass) * (0.25 + 0.75 * well.room) * (0.35 + 0.65 * open);
            let hole = 0.4 + 0.75 * mass * open;
            let place = |[x, y]: [f32; 2]| {
                let (dx, dy) = ((x - well.pos[0]) / TILT, y - well.pos[1]);
                (dx.hypot(dy), dy.atan2(dx))
            };
            self.canvas
                .veil(|p| open * smoothstep(reach, reach * 0.45, place(p).0));
            // It turns no faster above speed 1.
            let turn = well.random(0) * 6.3 + SPIN * n.age / self.speed.max(1.0);
            self.canvas.paint(|p| {
                let (r, angle) = place(p);
                if r >= reach {
                    return None;
                }
                // A crest moves inward as it turns: that is the pull.
                let arm = 0.5 + 0.5 * (2.0 * angle - WIND * r.max(0.2).ln() - turn).cos();
                let rim = smoothstep(hole - 0.1, hole + 0.35, r);
                let out = (r - hole) / (reach - hole).max(0.1);
                let glow = smoothstep(1.0, 0.1, out);
                // Near the rim the arms run into one ring.
                let ring = smoothstep(0.3, 0.0, out) * 0.35;
                let level = rim * glow * arm.powi(4).max(ring) * open;
                // What is dim is also cooler: a pale colour at a low level is grey.
                let hue = out.max(0.0) * 0.9 + 0.45 * (1.0 - level);
                Some((level, gradient::open(&self.colors, hue)))
            });
            // The key flares as it falls in, and once more when the well shuts.
            let flare = (1.0 - n.age / 0.16).max(0.0);
            let last = 0.6 * (std::f32::consts::PI * shut).sin();
            let hot = flare.max(last);
            let color = gradient::open(&self.colors, 0.5 * (1.0 - hot));
            self.canvas.dot(well.pos, 1.0, hot, color);
        }
        self.canvas.show(out);
        self.wells.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
