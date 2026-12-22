//! An arc of plasma that writhes from one side of the board to the other with a fork off it, thins out, and
//! strikes again elsewhere.

use led_core::{Direction, Rgb};

use super::super::{
    lights::{Light, cycle},
    noise::{hash, noise},
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Seconds an arc holds before the next one strikes at speed 1.0, and key units per second it shoots across.
const HOLD: f64 = 3.4;
const STRIKE: f32 = 32.0;
/// Half the arc's width in key units, and how far its glow reaches.
const CORE: f32 = 0.95;
const HALO: f32 = 2.4;
/// The fork: its length in key units, and how steeply it leaves the arc.
const FORK: f32 = 6.0;
const FORK_SLOPE: f32 = 0.55;

pub(crate) struct PlasmaStorm {
    colors: Vec<Rgb>,
    speed: f32,
}

impl PlasmaStorm {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
    }
}

/// The height of the arc at `x`, in key units from the top: a slow bend and a quicker jag, scaled by `calm`.
fn arc_at(x: f32, height: f32, seed: f64, t: f64, calm: f32) -> f32 {
    let x = f64::from(x);
    let bend = noise(x / 3.8 + seed, seed, t * 0.5) - 0.5;
    let jag = noise(x / 1.5 + seed, seed + 50.0, t * 1.4) - 0.5;
    height * (0.5 + 1.1 * bend) + 1.1 * calm * jag
}

impl Effect for PlasmaStorm {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        // A fast storm would strobe: its quick jags and surges get smaller.
        let calm = 1.0 / self.speed.max(1.0);
        let (n, age) = cycle(t / HOLD);
        let seed = f64::from(hash(n, 0, 0)) * 900.0;
        let from_left = hash(n, 1, 0) < 0.5;
        let fork_start = w * (0.2 + 0.35 * hash(n, 2, 0));
        let fork_side = if hash(n, 3, 0) < 0.5 { -1.0 } else { 1.0 };
        let front = age * HOLD as f32 * STRIKE;
        let hold = 1.0 - smoothstep(0.72, 1.0, age);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let here = arc_at(x, h, seed, t, calm);
            // A steep piece is as thin as a flat one.
            let slope = 2.0 * (arc_at(x + 0.5, h, seed, t, calm) - here);
            let thin = (1.0 + slope * slope).sqrt();
            // Key units from the side it strikes from.
            let run = if from_left { x } else { w - x };
            let surge = noise(f64::from(run) / 2.6 - t * 2.4, seed, 0.0);
            let away = (y - here).abs() / thin;
            let mut level =
                (1.0 - smoothstep(0.2, CORE, away)) * (0.74 + 0.8 * calm * (surge - 0.5));
            let forked = run - fork_start;
            if (0.0..FORK).contains(&forked) {
                let side = (y - here - fork_side * FORK_SLOPE * forked).abs() / thin;
                let fork = (1.0 - smoothstep(0.2, CORE, side)) * (0.65 - 0.5 * forked / FORK);
                level = level.max(fork);
            }
            let halo = (1.0 - away / HALO).max(0.0);
            level = (level + 0.14 * halo * halo).min(1.0) * hold;
            level *= smoothstep(0.0, 3.0, front - run);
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
