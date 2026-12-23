//! A few soft lights that wander and blink, each in its own time, and now and then all together.

use led_core::{Rgb, dial::fireflies};

use super::super::{
    lights::cycle,
    noise::{hash, noise},
    space::{positions, time},
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Keys per firefly, and the most of them.
const AREA: f32 = 11.0;
const MAX_FLIES: usize = 32;
/// New places per second a firefly drifts to.
const WANDER: f64 = 0.13;
/// Seconds from blink to blink, and how many of them a firefly is lit.
const BLINK: f32 = 3.6;
const LIT: f32 = 1.9;
/// Real seconds between two blinks at least: at high speeds they come no faster, or two that meet would flicker.
const CALMEST: f32 = 1.0;
/// Real seconds a blink takes to come at least, or all of them together would be a flash.
const RISE: f32 = 0.25;
/// Seconds from one time that they blink together to the next.
const CHORUS: f32 = 34.0;
/// Light of the halo around the core.
const HALO: f32 = 0.42;

pub(crate) struct Fireflies {
    colors: Vec<Rgb>,
    speed: f32,
    /// How many, of the usual.
    count: f32,
    /// Radius of the halo in key units.
    glow: f32,
    /// Scene seconds from blink to blink.
    blink: f32,
    chorus: Chorus,
    flies: Vec<Fly>,
}

/// When they blink together.
#[derive(Clone, Copy)]
enum Chorus {
    AtTimes,
    Never,
    Always,
}

struct Fly {
    pos: [f32; 2],
    light: f32,
    hue: f32,
}

impl Fireflies {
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
            count: dials.part(&fireflies::COUNT),
            glow: dials.get(&fireflies::SIZE),
            blink: (BLINK * dials.part(&fireflies::BLINK)).max(CALMEST * speed),
            chorus: match dials.get(&fireflies::CHORUS) as usize {
                0 => Chorus::AtTimes,
                1 => Chorus::Never,
                _ => Chorus::Always,
            },
            flies: Vec::new(),
        }
    }
}

/// How far apart the blinks are at `t`: 1 each on its own, 0 all together.
fn apart(chorus: Chorus, t: f64) -> f32 {
    match chorus {
        Chorus::AtTimes => {
            let (_, f) = cycle(t / f64::from(CHORUS) + 0.2);
            1.0 - smoothstep(0.35, 0.6, f) * (1.0 - smoothstep(0.82, 1.0, f))
        }
        Chorus::Never => 1.0,
        Chorus::Always => 0.0,
    }
}

impl Effect for Fireflies {
    /// Every firefly has its own colour from the list. A blink comes quickly, stays a moment and goes slowly.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let count = ((w * h / AREA * self.count).round() as usize).clamp(1, MAX_FLIES);
        let apart = apart(self.chorus, t);
        let lit = LIT.max(0.7 * self.speed).min(self.blink * 0.75);
        let rise = (RISE * self.speed / lit).max(0.22);
        self.flies.clear();
        for i in 0..count {
            let id = i as i64;
            let place = |axis: i64| {
                let v = noise(f64::from(hash(id, axis, 0)) * 900.0, 0.0, t * WANDER);
                (v - 0.5) * 1.5
            };
            // Spread out along the board, each around its own home.
            let home = (i as f32 + 0.5) / count as f32;
            // Evenly through a blink, so on their own there is always one lit.
            let turn = (i as f32 * 0.618).fract() - 0.5;
            let (_, f) = cycle(t / f64::from(self.blink) + f64::from(turn * apart));
            let on = f * self.blink / lit;
            self.flies.push(Fly {
                pos: [
                    (home + place(0) * 0.22).clamp(0.02, 0.98) * w,
                    // Neighbours keep to different heights.
                    (0.33 + 0.34 * (i % 2) as f32 + place(1) * 0.75).clamp(0.08, 0.92) * h,
                ],
                light: smoothstep(0.0, rise, on) * (1.0 - smoothstep(0.45, 1.0, on)),
                hue: i as f32 / count as f32,
            });
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (mut level, mut hue) = (0.0, 0.0);
            for fly in &self.flies {
                let d = (x - fly.pos[0]).hypot(y - fly.pos[1]) / self.glow;
                if d < 1.0 {
                    let core = 1.0 - smoothstep(0.3, 0.5, d);
                    let halo = HALO * (1.0 - smoothstep(0.4, 1.0, d));
                    let light = fly.light * core.max(halo);
                    if light > level {
                        (level, hue) = (light, fly.hue);
                    }
                }
            }
            let a = alpha(level);
            if a > 0 {
                *px = Rgba::new(gradient::looped(&self.colors, hue), a);
            }
        }
        next_frame(ctx.t)
    }
}
