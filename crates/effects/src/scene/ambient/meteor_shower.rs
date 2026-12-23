//! Meteors falling across the board on a slant, with long tails that burn out behind them.

use led_core::{Direction, Rgb};

use super::super::{
    lights::{Light, cycle, glow, to_segment},
    noise::hash,
    space::{heading, positions, time},
    tone::gradient,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds between two meteors of one lane, and lanes per key of width.
const WAIT: f64 = 3.8;
const LANES: f32 = 0.42;
/// Key units per second along the path, and the tail's length in key units.
const PACE: f32 = 8.0;
const TAIL: f32 = 8.0;
/// The slant: keys sideways per key down, and the same for a fall straight up or down.
const SLANT: f32 = 1.35;
const STEEP: f32 = 0.3;

pub(crate) struct MeteorShower {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    /// This frame's: the tail's end, the head, and how bright.
    meteors: Vec<([f32; 2], [f32; 2], f32)>,
}

impl MeteorShower {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            direction,
            meteors: Vec::new(),
        }
    }
}

impl Effect for MeteorShower {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let [hx, hy] = heading(self.direction);
        let slant = if hx == 0.0 { STEEP } else { hx * SLANT };
        let down = if hy < 0.0 { -1.0 } else { 1.0 };
        let length = slant.hypot(1.0);
        let (ux, uy) = (slant / length, down / length);
        let reach = h * slant.abs();
        let lanes = ((w + reach) * LANES).clamp(2.0, 16.0) as i64;
        self.meteors.clear();
        self.meteors.extend((0..lanes).map(|i| {
            let (n, age) = cycle(t / WAIT + i as f64 * 0.618_034);
            // Where the lane crosses the edge the meteors come from.
            let lane = (i as f32 + 0.25 + 0.5 * hash(i, n, 0)) / lanes as f32 * (w + reach);
            let x = if slant > 0.0 { lane - reach } else { lane };
            let y = if down > 0.0 { 0.0 } else { h };
            let gone = age * WAIT as f32 * PACE * (0.75 + 0.5 * hash(i, n, 1)) - 1.0;
            let at = |s: f32| [x + ux * s, y + uy * s];
            (at(gone - TAIL), at(gone), 0.8 + 0.4 * hash(i, n, 2))
        }));
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            for &(tail, head, level) in &self.meteors {
                let (d, along) = to_segment(pos, tail, head);
                let bright = level * glow(d, 1.1) * along.powf(1.4);
                // The last colour is reached while the tail can still be seen.
                light.brighten(bright, || {
                    gradient::open(&self.colors, 1.0 - (bright - 0.3).max(0.0) / 0.7)
                });
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}
