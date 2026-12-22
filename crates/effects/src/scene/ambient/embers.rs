//! A bed of coals that glows in patches, and sparks that float up from it.

use std::time::Duration;

use led_core::{Direction, Rgb};

use super::super::{
    amb_a_shared::{Light, cycle, glow},
    noise::{fbm, hash, noise},
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Rgba};

/// Seconds between two sparks from one place, and such places per key of width.
const WAIT: f64 = 4.6;
const SPARKS: f32 = 0.55;
/// Height of the coal bed in key units.
const BED: f32 = 1.9;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct Embers {
    colors: Vec<Rgb>,
    speed: f32,
}

impl Embers {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
    }
}

impl Effect for Embers {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let count = (w * SPARKS).clamp(1.0, 14.0) as i64;
        let sparks: Vec<_> = (0..count)
            .map(|i| {
                let (n, age) = cycle(t / WAIT + i as f64 * 0.618_034);
                let x = (i as f32 + 0.1 + 0.8 * hash(i, n, 0)) / count as f32 * w;
                let drift = noise(i as f64 * 9.1, t * 0.5, n as f64) - 0.5;
                // Fast off the coals, then slower and slower.
                let rise = (h + 0.8) * (0.55 + 0.45 * hash(i, n, 1)) * age.powf(0.75);
                let level = smoothstep(0.0, 0.06, age) * (1.0 - age * age);
                ([x + drift * 4.5 * age, h - 1.0 - rise], level, age)
            })
            .collect();
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            let (x, up) = (f64::from(pos[0]), h - pos[1]);
            let edge = BED + 1.2 * (noise(x / 1.9, 7.0, t * 0.1) - 0.5);
            let bed = 1.0 - smoothstep(edge - 0.7, edge + 0.5, up);
            if bed > 0.0 {
                let heat = fbm(x / 2.3, f64::from(up) / 1.6, t * 0.32, 2);
                let heat = smoothstep(0.33, 0.7, heat);
                light.brighten(bed * (0.09 + 0.91 * heat * heat), || {
                    gradient::open(&self.colors, 1.0 - heat * 0.85)
                });
            }
            for &(spark, level, age) in &sparks {
                let d = (pos[0] - spark[0]).hypot(pos[1] - spark[1]);
                light.brighten(level * glow(d, 1.0), || {
                    gradient::open(&self.colors, age * 0.8)
                });
            }
            *px = light.pixel();
        }
        Next::At(ctx.t + FRAME)
    }
}
