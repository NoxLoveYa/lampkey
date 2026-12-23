//! One big comet that wanders over the board, leaves, and comes back, its tail along the way it came.

use led_core::{Rgb, dial::comet};

use super::super::{
    lights::{Light, glow, to_segment},
    noise::noise,
    space::{positions, time},
    tone::gradient,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Straight pieces of the tail, and the seconds each one covers at speed 1.0.
const PIECES: usize = 16;
const PIECE: f64 = 0.125;
/// The tail ends at this part of the head's radius.
const TIP: f32 = 0.65;

pub(crate) struct Comet {
    colors: Vec<Rgb>,
    speed: f32,
    /// Radius of the head in key units.
    head: f32,
    /// Seconds of a piece of the tail.
    piece: f64,
    /// How much the tail glitters, of the usual.
    dust: f32,
}

impl Comet {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            head: dials.get(&comet::SIZE),
            piece: PIECE * f64::from(dials.part(&comet::TAIL)),
            dust: dials.part(&comet::DUST),
        }
    }
}

/// Where the comet is at time `t`: a loop that never closes and swings just past the left and right edges.
fn path(size: [f32; 2], t: f64) -> [f32; 2] {
    let x = (t * 0.62).sin() + 0.18 * (t * 0.23 + 1.0).sin();
    let y = (t * 0.97 + 0.8).sin();
    [
        size[0] * (0.5 + 0.47 * x as f32),
        size[1] * (0.5 + 0.4 * y as f32),
    ]
}

impl Effect for Comet {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let points: [_; PIECES + 1] =
            std::array::from_fn(|i| path(ctx.size, t - i as f64 * self.piece));
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            for (i, ends) in points.windows(2).enumerate() {
                let (d, along) = to_segment(pos, ends[0], ends[1]);
                // 0 at the head, 1 at the tip.
                let back = (i as f32 + along) / PIECES as f32;
                let radius = self.head * (1.0 - (1.0 - TIP) * back);
                let near = glow(d, radius);
                let level = near * (1.0 - back) * (1.0 - 0.35 * back);
                light.brighten(level, || {
                    gradient::open(&self.colors, (back * 1.2).max(0.6 * (1.0 - near)))
                });
            }
            // Dust: the tail glitters, the head does not.
            let head = (pos[0] - points[0][0]).hypot(pos[1] - points[0][1]);
            if light.level > 0.0 && head > self.head {
                let dust = noise(f64::from(pos[0]) * 1.9, f64::from(pos[1]) * 1.9, t * 2.2);
                light.level *= ((1.0 - self.dust) + self.dust * (0.55 + 0.6 * dust)).max(0.0);
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}
