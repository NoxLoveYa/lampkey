//! Tall folds of light that hang over the board and sway.

use std::time::Duration;

use led_core::{Rgb, dial::aurora_curtains};

use super::super::{
    laps::turn,
    noise::noise,
    space::{positions, time},
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct AuroraCurtains {
    colors: Vec<Rgb>,
    speed: f32,
    shape: Shape,
    /// Light of the second curtain.
    far: f32,
}

/// How the curtains hang.
struct Shape {
    /// How tall, of the usual.
    height: f32,
    /// Where the hem is, as a part of the board from the top.
    hem: f32,
    /// How wide a fold is, and how far all of it sways, of the usual.
    folds: f32,
    sway: f32,
}

impl AuroraCurtains {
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
            shape: Shape {
                height: dials.part(&aurora_curtains::HEIGHT),
                hem: dials.part(&aurora_curtains::HEM),
                folds: dials.part(&aurora_curtains::FOLDS),
                sway: dials.part(&aurora_curtains::SWAY),
            },
            far: dials.part(&aurora_curtains::FAR),
        }
    }
}

/// One curtain at a key: its light, and how far up the curtain the key is, `0.0..=1.0`.
fn curtain(shape: &Shape, seed: f64, t: f64, [x, y]: [f32; 2], h: f32) -> (f32, f32) {
    let wave = |rate: f64, freq: f32| (x * freq + turn(t, rate) + seed as f32 * 2.1).sin();
    // The hem: sharp and wavy.
    let sway = shape.sway;
    let hem = h * (shape.hem + 0.2 * sway * wave(0.045, 0.42) + 0.08 * sway * wave(-0.08, 0.9));
    let up = hem - y;
    // The folds slide sideways, the tops trail behind the hem.
    let slide = 1.8 * sway * wave(0.06, 0.3) + up * 0.55 * sway * wave(-0.05, 0.2);
    let fold = noise(
        f64::from(x + slide) * (0.62 / f64::from(shape.folds)),
        seed,
        t * 0.22,
    );
    let ray = smoothstep(0.32, 0.78, fold);
    let there = noise(
        f64::from(x) * 0.17 - t * 0.07 * seed.signum(),
        seed + 0.5,
        t * 0.08,
    );
    let light = if up < 0.0 {
        (1.0 + up / 0.9).max(0.0)
    } else {
        (-up / (h * (0.22 + 0.5 * ray) * shape.height)).exp()
    };
    let light = light * (0.15 + 0.85 * ray) * (0.2 + 0.8 * smoothstep(0.2, 0.45, there));
    (light, (up / (h * 0.75 * shape.height)).clamp(0.0, 1.0))
}

impl Effect for AuroraCurtains {
    /// The first colour is the hem, the last the tops.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let h = ctx.size[1];
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let near = curtain(&self.shape, 1.0, t, pos, h);
            let mut far = curtain(&self.shape, -4.0, t, pos, h * 0.8);
            far.0 *= self.far;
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
