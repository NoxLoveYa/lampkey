//! A few soft lights that wander and blink, each in its own time, and now and then all together.

use led_core::{Direction, Rgb};

use super::super::{
    lights::cycle,
    noise::{hash, noise},
    space::{positions, time},
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Keys per firefly, and the most of them.
const AREA: f32 = 11.0;
const MAX_FLIES: usize = 16;
/// New places per second a firefly drifts to.
const WANDER: f64 = 0.13;
/// Seconds from blink to blink.
const BLINK: f32 = 2.8;
/// Seconds from one time that they blink together to the next.
const CHORUS: f32 = 34.0;
/// Radius of the glow in key units.
const GLOW: f32 = 1.6;

pub(crate) struct Fireflies {
    colors: Vec<Rgb>,
    speed: f32,
    flies: Vec<Fly>,
}

struct Fly {
    pos: [f32; 2],
    light: f32,
    hue: f32,
}

impl Fireflies {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            flies: Vec::new(),
        }
    }
}

/// How far apart the blinks are at `t`: 1 each on its own, 0 all together.
fn apart(t: f64) -> f32 {
    let (_, f) = cycle(t / f64::from(CHORUS) + 0.2);
    1.0 - smoothstep(0.35, 0.6, f) * (1.0 - smoothstep(0.82, 1.0, f))
}

impl Effect for Fireflies {
    /// Every firefly has its own colour from the list. A blink comes quickly and goes slowly.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let count = ((w * h / AREA).round() as usize).clamp(1, MAX_FLIES);
        let apart = apart(t);
        self.flies.clear();
        for i in 0..count {
            let id = i as i64;
            let place = |axis: i64| {
                let v = noise(f64::from(hash(id, axis, 0)) * 900.0, 0.0, t * WANDER);
                (v - 0.5) * 1.5
            };
            // Spread out along the board, each around its own home.
            let home = (i as f32 + 0.5) / count as f32;
            let (_, f) = cycle(t / f64::from(BLINK) + f64::from((hash(id, 2, 0) - 0.5) * apart));
            let light = smoothstep(0.0, 0.14, f) * (1.0 - smoothstep(0.14, 0.85, f)).powf(1.3);
            self.flies.push(Fly {
                pos: [
                    (home + place(0) * 0.22).clamp(0.02, 0.98) * w,
                    // Neighbours keep to different heights.
                    (0.33 + 0.34 * (i % 2) as f32 + place(1) * 0.75).clamp(0.08, 0.92) * h,
                ],
                light,
                hue: i as f32 / count as f32,
            });
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (mut level, mut hue) = (0.0, 0.0);
            for fly in &self.flies {
                let d = (x - fly.pos[0]).hypot(y - fly.pos[1]) / GLOW;
                if d < 1.0 {
                    let light = fly.light * (1.0 - d * d).powi(3);
                    if light > level {
                        (level, hue) = (light, fly.hue);
                    }
                }
            }
            let a = alpha((level * 1.5).min(1.0));
            if a > 0 {
                *px = Rgba::new(gradient::looped(&self.colors, hue), a);
            }
        }
        next_frame(ctx.t)
    }
}
