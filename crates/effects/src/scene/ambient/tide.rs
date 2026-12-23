//! A water level that swells and falls behind a line of foam, and leaves foam where it was.

use std::f32::consts::{PI, TAU};

use led_core::{Direction, Rgb};

use super::super::{
    laps::turn,
    lights::cycle,
    noise::{hash, noise},
    space::{positions, time},
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds from one high water to the next.
const SWELL: f32 = 7.0;
/// Low and high water, as a part of the board.
const LOW: f32 = 0.12;
const HIGH: f32 = 0.88;
/// The foam left behind: how many moments of the past are looked at, and seconds between them.
const TRACES: usize = 7;
const TRACE: f32 = 0.22;

pub(crate) struct Tide {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
}

impl Tide {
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
        }
    }
}

/// How far the water has come at `t`, in key units, on a board `len` deep. `side` is the place along the shore.
fn reach(t: f64, side: f32, len: f32) -> f32 {
    let (n, f) = cycle(t / f64::from(SWELL));
    // Comes in fast, runs out slowly.
    let f = if f < 0.4 {
        f / 0.8
    } else {
        0.5 + (f - 0.4) / 1.2
    };
    let swell = 0.5 - 0.5 * (f * TAU).cos();
    // Every wave gets another height, changed at low water.
    let high = HIGH - 0.22 * hash(n, 5, 0);
    let ragged = noise(f64::from(side) * 0.38, 3.0, t * 0.35) - 0.5;
    let chop = (side * 0.8 + turn(t, 0.35)).sin() * 0.16;
    (LOW + (high - LOW) * swell) * len + ragged * (0.6 + len * 0.17) + chop
}

impl Effect for Tide {
    /// The water runs toward `direction` and back. The first colour is the foam, the rest the water from
    /// the surface down.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let len = match self.direction {
            Direction::Left | Direction::Right => w,
            Direction::Up | Direction::Down => h,
        };
        // As wide as the board allows: one key of foam in 5 rows, more along 15 columns.
        let foam = (len * 0.13).clamp(0.75, 1.5);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            // Distance from the edge the water comes from, and the place along that edge.
            let (depth, side) = match self.direction {
                Direction::Right => (x, y),
                Direction::Left => (w - x, y),
                Direction::Down => (y, x),
                Direction::Up => (h - y, x),
            };
            let below = reach(t, side, len) - depth;
            let line = 1.0 - smoothstep(0.0, foam, (below - foam * 0.2).abs());
            let water = smoothstep(-0.3, 0.5, below);
            let mut trace = 0.0_f32;
            if below < 0.0 {
                for i in 1..=TRACES {
                    let then = reach(t - f64::from(i as f32 * TRACE), side, len) - depth;
                    let left = 1.0 - i as f32 / (TRACES + 1) as f32;
                    trace = trace.max(smoothstep(-0.2, 0.4, then) * left);
                }
                // Lace, not a sheet.
                let lace = noise(f64::from(x) * 0.9, f64::from(y) * 0.9, 40.0);
                trace *= 0.45 * smoothstep(0.35, 0.7, lace);
            }
            let deep = (below / len).clamp(0.0, 1.0);
            // Slow bands of light in the water.
            let glint = 0.5 + 0.5 * (deep * 3.0 * PI + side * 0.3).cos();
            let body = water * (0.3 + 0.45 * glint * (1.0 - deep));
            let foamy = line.max(trace);
            // Thin foam lets the water shine through.
            let at = (1.0 - line) * (0.4 + 0.8 * deep);
            let a = alpha(water.max(foamy));
            if a > 0 {
                let color = gradient::open(&self.colors, at);
                *px = Rgba::new(dim(color, foamy.max(body)), a);
            }
        }
        next_frame(ctx.t)
    }
}
