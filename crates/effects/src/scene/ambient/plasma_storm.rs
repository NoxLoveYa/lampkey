//! An arc of plasma that writhes from one side of the board to the other with a fork off it, until the next one
//! strikes elsewhere and leaves the path of the last glowing.

use led_core::{Rgb, dial::plasma_storm};

use super::super::{
    lights::{Light, cycle},
    noise::{hash, noise},
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds an arc holds before the next one strikes at speed 1.0, and key units per second it shoots across.
const HOLD: f64 = 3.4;
const STRIKE: f32 = 32.0;
/// Key units a new arc fades in over at its front, and seconds the path of the last one can still be seen.
const FRONT: f32 = 2.5;
const PATH: f32 = 1.0;
/// How far from the arc's middle its glow ends, in key units.
const HALO: f32 = 0.85;
/// The fork: its length in key units, and how steeply it leaves the arc.
const FORK: f32 = 4.0;
const FORK_SLOPE: f32 = 0.6;

pub(crate) struct PlasmaStorm {
    colors: Vec<Rgb>,
    speed: f32,
    /// Scene seconds an arc holds.
    hold: f64,
    /// Of the usual.
    jag: f32,
    halo: f32,
    /// Key units.
    fork: f32,
}

impl PlasmaStorm {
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
            hold: HOLD * f64::from(dials.part(&plasma_storm::HOLD)),
            jag: dials.part(&plasma_storm::JAG),
            halo: HALO * dials.part(&plasma_storm::HALO),
            fork: FORK * dials.part(&plasma_storm::FORK),
        }
    }
}

/// One arc, and what all keys share this frame.
struct Arc {
    seed: f64,
    from_left: bool,
    fork_start: f32,
    fork_side: f32,
    size: [f32; 2],
    /// Seconds. A fast storm strikes more often, but its arcs writhe no faster: that would strobe.
    slow: f64,
    calm: f32,
}

impl Arc {
    fn new(n: i64, size: [f32; 2], t: f64, speed: f32) -> Self {
        let calm = 1.0 / speed.max(1.0);
        Self {
            seed: f64::from(hash(n, 0, 0)) * 900.0,
            from_left: hash(n, 1, 0) < 0.5,
            fork_start: size[0] * (0.2 + 0.35 * hash(n, 2, 0)),
            fork_side: if hash(n, 3, 0) < 0.5 { -1.0 } else { 1.0 },
            size,
            slow: t * f64::from(calm),
            calm,
        }
    }

    /// The height of the arc at `x`, in key units from the top: a slow bend and a quicker jag.
    fn height(&self, x: f32, jag: f32) -> f32 {
        let (x, h, seed) = (f64::from(x), self.size[1], self.seed);
        let bend = noise(x / 3.8 + seed, seed, self.slow * 0.5) - 0.5;
        let quick = noise(x / 1.5 + seed, seed + 50.0, self.slow * 1.4) - 0.5;
        let y = h * (0.5 + 1.1 * jag * bend) + 1.1 * jag * self.calm * quick;
        // It never leaves the board.
        y.min(h - 0.5).max(0.5)
    }

    /// How bright the arc is at a key, once it has shot `front` key units across.
    fn level(&self, [x, y]: [f32; 2], front: f32, of: &PlasmaStorm) -> f32 {
        // Key units from the side it strikes from.
        let run = if self.from_left { x } else { self.size[0] - x };
        if run >= front {
            return 0.0;
        }
        let here = self.height(x, of.jag);
        // A steep piece is as thin as a flat one.
        let slope = 2.0 * (self.height(x + 0.5, of.jag) - here);
        let thin = (1.0 + slope * slope).sqrt();
        let away = (y - here).abs() / thin;
        let surge = noise(f64::from(run) / 2.6 - self.slow * 2.4, self.seed, 0.0);
        // One key wide at full light, and a little less where a surge has just passed.
        let bright = (0.96 + 0.5 * self.calm * (surge - 0.5)).min(1.0);
        let mut level = (1.0 - smoothstep(0.4, 0.65, away)) * bright;
        let forked = run - self.fork_start;
        if (0.0..of.fork).contains(&forked) {
            let side = (y - here - self.fork_side * FORK_SLOPE * forked).abs() / thin;
            let fork = (1.0 - smoothstep(0.3, 0.7, side)) * (0.85 - 0.6 * forked / of.fork);
            level = level.max(fork);
        }
        let halo = 0.75 * (1.0 - away / of.halo.max(0.01));
        level.max(halo) * smoothstep(0.0, FRONT, front - run)
    }
}

impl Effect for PlasmaStorm {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let (n, age) = cycle(t / self.hold);
        let since = age * self.hold as f32;
        let [now, last] = [n, n - 1].map(|n| Arc::new(n, ctx.size, t, self.speed));
        // The last arc burns until the new one is across, so one is always alive. Then its path glows out.
        let across = since - (ctx.size[0] + FRONT) / STRIKE;
        let left = (1.0 - smoothstep(0.0, 0.3, across)).max(0.38 * (1.0 - across / PATH));
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut level = now.level(pos, since * STRIKE, self);
            if left > 0.0 {
                level = level.max(left * last.level(pos, f32::INFINITY, self));
            }
            let mut light = Light::DARK;
            // The last colour is reached while the glow can still be seen.
            light.brighten(level, || {
                gradient::open(&self.colors, 1.0 - (level - 0.3).max(0.0) / 0.7)
            });
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{grid, params, render, secs};

    /// Also in the moment the next one strikes, and it reaches from side to side.
    #[test]
    fn one_arc_is_always_alive() {
        let grid = grid(5, 15);
        let mut storm = PlasmaStorm::new(params(vec![Rgb::WHITE], 1.0));
        for i in 0..600 {
            let (out, _) = render(&mut storm, &grid, secs(i as f32 * 0.05), &[]);
            let lit = |x: usize| (0..5).any(|y| out[y * 15 + x].a > 100);
            let columns = (0..15).filter(|&x| lit(x)).count();
            assert!(columns >= 14, "{columns} of 15 columns at step {i}");
        }
    }
}
