//! Tall folds of light that hang over the board and sway.

use std::time::Duration;

use led_core::{Direction, Rgb};

use super::super::{
    amb_b_shared::turn,
    noise::noise,
    space::{positions, time},
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Rgba};

const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct AuroraCurtains {
    colors: Vec<Rgb>,
    speed: f32,
}

impl AuroraCurtains {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
    }
}

/// One curtain at a key: its light, and how far up the curtain the key is, `0.0..=1.0`.
fn curtain(seed: f64, t: f64, [x, y]: [f32; 2], h: f32) -> (f32, f32) {
    let wave = |rate: f64, freq: f32| (x * freq + turn(t, rate) + seed as f32 * 2.1).sin();
    // The hem: sharp, wavy, in the lower half.
    let hem = h * (0.72 + 0.2 * wave(0.045, 0.42) + 0.08 * wave(-0.08, 0.9));
    let up = hem - y;
    // The folds slide sideways, the tops trail behind the hem.
    let slide = 1.8 * wave(0.06, 0.3) + up * 0.55 * wave(-0.05, 0.2);
    let fold = noise(f64::from(x + slide) * 0.62, seed, t * 0.22);
    let ray = smoothstep(0.32, 0.78, fold);
    let there = noise(
        f64::from(x) * 0.17 - t * 0.07 * seed.signum(),
        seed + 0.5,
        t * 0.08,
    );
    let light = if up < 0.0 {
        (1.0 + up / 0.9).max(0.0)
    } else {
        (-up / (h * (0.22 + 0.5 * ray))).exp()
    };
    let light = light * (0.15 + 0.85 * ray) * (0.2 + 0.8 * smoothstep(0.2, 0.45, there));
    (light, (up / (h * 0.75)).clamp(0.0, 1.0))
}

impl Effect for AuroraCurtains {
    /// The first colour is the hem, the last the tops.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let h = ctx.size[1];
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let near = curtain(1.0, t, pos, h);
            let mut far = curtain(-4.0, t, pos, h * 0.8);
            far.0 *= 0.6;
            let (light, up) = if near.0 > far.0 { near } else { far };
            let a = alpha(smoothstep(0.02, 0.2, light));
            if a > 0 {
                let level = light * 1.35 + 0.4 * near.0.min(far.0);
                let color = gradient::open(&self.colors, up);
                *px = Rgba::new(dim(color, level.min(1.0)), a);
            }
        }
        Next::At(ctx.t + FRAME)
    }
}
