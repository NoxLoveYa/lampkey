//! Drops of colour that bloom, curl and thin out.

use led_core::{Rgb, dial::ink_in_water};

use super::super::{
    lights::cycle,
    noise::{hash, noise},
    space::{positions, time},
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds from drop to drop at one place, and board width per place in key units.
const PERIOD: f32 = 8.5;
const LANE: f32 = 4.4;
/// Radius of a cloud just after the drop and at its end, in key units.
const START: f32 = 0.7;
const END: f32 = 4.2;
/// How far the water carries the edges, in key units, and turns that a cloud winds up.
const CARRY: f32 = 2.6;
const CURL: f32 = 0.45;

pub(crate) struct InkInWater {
    colors: Vec<Rgb>,
    speed: f32,
    /// How many drops, of the usual.
    drops: f32,
    /// Radius of a cloud at its end, in key units, and turns that it winds up.
    end: f32,
    curl: f32,
    clouds: Vec<Cloud>,
}

struct Cloud {
    pos: [f32; 2],
    /// From 0, the drop, to 1, gone.
    age: f32,
    radius: f32,
    /// Its place in the colour list, and its place in the noise.
    hue: f32,
    seed: f64,
    spin: f32,
}

impl InkInWater {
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
            drops: dials.part(&ink_in_water::DROPS),
            end: END * dials.part(&ink_in_water::SIZE),
            curl: CURL * dials.part(&ink_in_water::CURL),
            clouds: Vec::new(),
        }
    }
}

impl Cloud {
    /// How much ink is at a key.
    fn ink(&self, [x, y]: [f32; 2]) -> f32 {
        let (dx, dy) = (x - self.pos[0], y - self.pos[1]);
        let d = dx.hypot(dy);
        if d > self.radius + CARRY {
            return 0.0;
        }
        // Wound up: the middle turns further than the edge.
        let angle = self.spin * self.age.sqrt() * (-d / self.radius).exp();
        let (sin, cos) = angle.sin_cos();
        let (u, v) = (dx * cos - dy * sin, dx * sin + dy * cos);
        let field = |salt: f64| {
            let (u, v) = (f64::from(u) * 0.55, f64::from(v) * 0.55);
            noise(u, v, self.seed + salt + f64::from(self.age) * 0.8) - 0.5
        };
        let carry = CARRY * self.age.sqrt();
        let (fu, fv) = (field(0.0), field(40.0));
        let r = (u + fu * 2.0 * carry).hypot(v + fv * 2.0 * carry) / self.radius;
        let cloud = 1.0 - smoothstep(0.6, 1.0, r);
        // It thins from the middle, then water eats into it and leaves threads that stay bright.
        let hollow = 1.0 - self.age * 0.6 * (1.0 - smoothstep(0.1, 0.8, r));
        let (u, v) = (f64::from(u + fu * carry), f64::from(v + fv * carry));
        let grain = noise(u * 0.8, v * 0.8, self.seed + 80.0);
        let eaten = self.age * 0.85;
        let left = smoothstep(eaten - 0.12, eaten + 0.2, cloud * hollow * (0.3 + grain));
        // Nothing where the cloud has not come yet.
        let there = (cloud * 4.0).min(1.0);
        there * left * (1.0 - 0.45 * self.age) * (1.0 - smoothstep(0.8, 1.0, self.age))
    }
}

impl Effect for InkInWater {
    /// Every drop is the next colour of the list.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let lanes = (w / LANE * self.drops).round().clamp(1.0, 8.0) as i64;
        self.clouds.clear();
        for lane in 0..lanes {
            // 0.618: drops come one by one, and far from the last.
            let (n, age) = cycle(t / f64::from(PERIOD) + f64::from(lane as f32 * 0.618));
            let r = |salt| hash(lane, n, salt);
            self.clouds.push(Cloud {
                pos: [
                    (lane as f32 + 0.2 + 0.6 * r(0)) * w / lanes as f32,
                    // It sinks a little.
                    h * (0.2 + 0.45 * r(1)) + age * h * 0.2,
                ],
                age,
                radius: START + (self.end - START) * age.powf(0.6),
                hue: (lane + n * lanes).rem_euclid(self.colors.len().max(1) as i64) as f32
                    / self.colors.len().max(1) as f32,
                seed: f64::from(r(2)) * 900.0,
                spin: self.curl * std::f32::consts::TAU * if r(3) < 0.5 { 2.0 } else { -2.0 },
            });
        }
        // The youngest on top.
        self.clouds.sort_by(|a, b| b.age.total_cmp(&a.age));
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let (mut rgb, mut cover) = ([0.0_f32; 3], 0.0_f32);
            for cloud in &self.clouds {
                let ink = cloud.ink(pos);
                if ink > 0.0 {
                    let c = gradient::looped(&self.colors, cloud.hue);
                    for (sum, c) in rgb.iter_mut().zip([c.r, c.g, c.b]) {
                        *sum = *sum * (1.0 - ink) + f32::from(c) * ink;
                    }
                    cover += (1.0 - cover) * ink;
                }
            }
            let a = alpha(cover);
            if a > 0 {
                let [r, g, b] = rgb.map(|c| (c / cover).round() as u8);
                *px = Rgba::new(Rgb::new(r, g, b), a);
            }
        }
        next_frame(ctx.t)
    }
}
