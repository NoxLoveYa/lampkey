//! One big comet that wanders over the board, leaves, and comes back, its tail along the way it came.

use led_core::{Direction, Rgb};

use super::super::{
    amb_a_shared::{Light, glow, to_segment},
    noise::noise,
    space::{positions, time},
    tone::gradient,
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Straight pieces of the tail, and the seconds each one covers at speed 1.0.
const PIECES: usize = 16;
const PIECE: f64 = 0.125;
/// Radius of the head in key units; the tail ends at `TIP` of it.
const HEAD: f32 = 1.7;
const TIP: f32 = 0.65;

pub(crate) struct Comet {
    colors: Vec<Rgb>,
    speed: f32,
}

impl Comet {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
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
        let points: Vec<_> = (0..=PIECES)
            .map(|i| path(ctx.size, t - i as f64 * PIECE))
            .collect();
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            for (i, ends) in points.windows(2).enumerate() {
                let (d, along) = to_segment(pos, ends[0], ends[1]);
                // 0 at the head, 1 at the tip.
                let back = (i as f32 + along) / PIECES as f32;
                let radius = HEAD * (1.0 - (1.0 - TIP) * back);
                let near = glow(d, radius);
                let level = near * (1.0 - back) * (1.0 - 0.35 * back);
                light.brighten(level, || {
                    gradient::open(&self.colors, (back * 1.2).max(0.6 * (1.0 - near)))
                });
            }
            // Dust: the tail glitters, the head does not.
            let head = (pos[0] - points[0][0]).hypot(pos[1] - points[0][1]);
            if light.level > 0.0 && head > HEAD {
                let dust = noise(f64::from(pos[0]) * 1.9, f64::from(pos[1]) * 1.9, t * 2.2);
                light.level *= 0.55 + 0.6 * dust;
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}
