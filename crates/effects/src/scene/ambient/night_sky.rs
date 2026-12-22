//! A clear night: single keys come and go like stars, and now and then one falls.

use std::time::Duration;

use led_core::{Direction, Rgb};

use super::super::{
    amb_a_shared::{Light, cycle, glow, pick, to_segment},
    noise::{hash, noise},
    space::{positions, time},
    tone::smoothstep,
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Seconds between two shooting stars, and seconds one takes, at speed 1.0.
const WAIT: f64 = 7.0;
const FALL: f32 = 0.9;
/// Twinkling is slow: 30 frames a second are enough.
const FRAME: Duration = Duration::from_millis(33);

pub(crate) struct NightSky {
    colors: Vec<Rgb>,
    speed: f32,
}

impl NightSky {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
    }
}

impl Effect for NightSky {
    /// Each key has its own clock of 4 to 9 seconds: every turn it may be a star, bright or faint.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let (n, wait) = cycle(t / WAIT);
        // Somewhere in its turn, so the falls are not regular.
        let fall = (wait * WAIT as f32 - 1.0 - 4.0 * hash(n, 0, 9)) / FALL;
        let falling = (0.0..1.0).contains(&fall);
        let side = if hash(n, 1, 9) < 0.5 { -1.0 } else { 1.0 };
        let path = |p: f32| {
            let start = 0.5 - side * (0.45 - 0.15 * hash(n, 2, 9));
            [
                w * (start + side * p * 0.75),
                h * (0.02 + 0.2 * hash(n, 3, 9) + p * 0.75),
            ]
        };
        let (tail, head) = (path(fall - 0.4), path(fall));
        let fading = 1.0 - fall.clamp(0.0, 1.0).powi(3);

        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            // The key's own number: fine enough that no two share it.
            let (kx, ky) = ((pos[0] * 4.0) as i64, (pos[1] * 4.0) as i64);
            let turn = 4.0 + 5.0 * f64::from(hash(kx, ky, 0));
            let (n, age) = cycle(t / turn + f64::from(hash(kx, ky, 1)));
            let seed = n.wrapping_mul(8);
            if hash(kx, ky, seed + 2) < 0.3 {
                // A faint star takes a later color: the first one, dimmed, would look grey.
                let size = hash(kx, ky, seed + 3);
                let shimmer = noise(kx as f64 * 3.7, ky as f64 * 5.1, t * 1.5);
                let shimmer = 1.0 - 0.75 * smoothstep(0.45, 0.85, shimmer);
                let shown = smoothstep(0.0, 0.3, age) * (1.0 - smoothstep(0.7, 1.0, age));
                let level = (0.3 + 0.75 * size) * shimmer * shown;
                light.brighten(level, || {
                    pick(&self.colors, (1.15 * (1.0 - size)).min(0.999))
                });
            }
            if falling {
                let (d, along) = to_segment(pos, tail, head);
                let level = fading * glow(d, 0.95) * (1.15 * along * along).min(1.0);
                light.brighten(level, || pick(&self.colors, 0.0));
            }
            *px = light.pixel();
        }
        if falling {
            next_frame(ctx.t)
        } else {
            Next::At(ctx.t + FRAME)
        }
    }
}
