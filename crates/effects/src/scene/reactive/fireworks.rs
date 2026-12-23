//! Reactive: a shell climbs from the bottom row to the key you press and bursts; its sparks fly out, hang, and
//! fall. Held, the show goes on.

use led_core::{Rgb, dial::fireworks};

use super::super::{
    canvas::Canvas,
    space::mix,
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0: the climb at least and per key unit, the sparks' life, and between shells while held.
const MIN_CLIMB: f32 = 0.09;
const CLIMB: f32 = 0.035;
const BURN: f32 = 1.15;
const AGAIN: f32 = 0.62;
/// Key units per second squared.
const GRAVITY: f32 = 3.4;
/// More than this many presses at once drop the oldest.
const MAX_SHOTS: usize = 10;

pub(crate) struct Fireworks {
    colors: Vec<Rgb>,
    speed: f32,
    /// Sparks of a shell, and how far they fly in key units.
    sparks: i64,
    reach: f32,
    gravity: f32,
    burn: f32,
    shots: Touches,
    canvas: Canvas,
}

impl Fireworks {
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
            sparks: dials.get(&fireworks::SPARKS) as i64,
            reach: dials.get(&fireworks::REACH),
            gravity: GRAVITY * dials.part(&fireworks::FALL),
            burn: BURN * dials.part(&fireworks::STAY),
            shots: Touches::new(MAX_SHOTS),
            canvas: Canvas::new(),
        }
    }
}

impl Effect for Fireworks {
    /// Each shell has the next colour of the list, and its sparks drift toward the one after.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let climb = |y: f32| MIN_CLIMB + CLIMB * (ctx.size[1] - y).max(0.0);
        let longest = climb(0.0) + self.burn;
        self.shots.take(ctx);
        self.shots
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < longest));
        self.canvas.begin(ctx);
        let share = 1.0 / self.colors.len().max(1) as f32;
        for shot in self.shots.iter() {
            let n = shot.times(ctx.t, self.speed);
            // The key glows until its shell arrives, and as long as it is held.
            let wait = (1.0 - n.age / climb(shot.pos[1]).max(0.2)).max(0.0);
            let glow = n.gone.map_or(0.7, |g| (0.7 - g * 4.0).max(0.0));
            let turn =
                |k: i64| ((i64::from(shot.order) + k) % self.colors.len().max(1) as i64) as f32;
            let own = gradient::looped(&self.colors, turn(0) * share);
            self.canvas.dot(shot.pos, 1.0, wait.max(glow), own);
            let last = (n.held / AGAIN) as i64;
            let first = ((n.age - longest) / AGAIN).ceil().max(0.0) as i64;
            for k in first..=last {
                let r = |i: i64| shot.random(k * 100 + i);
                // The first bursts on the key, the others near it.
                let top = match k {
                    0 => shot.pos,
                    _ => [
                        shot.pos[0] + (r(1) - 0.5) * 7.0,
                        (shot.pos[1] + (r(2) - 0.5) * 2.4).clamp(0.5, 3.0),
                    ],
                };
                let palette = turn(k) * share;
                let color = gradient::looped(&self.colors, palette);
                let age = n.age - k as f32 * AGAIN;
                let rise = climb(top[1]);
                if age < rise {
                    let foot = [top[0] + (r(3) - 0.5) * 1.6, ctx.size[1]];
                    let up = |t: f32| {
                        let left = 1.0 - (t / rise).clamp(0.0, 1.0);
                        mix(top, foot, left * left)
                    };
                    self.canvas
                        .streak(up(age - 0.07), up(age), 0.75, [0.1, 0.75], color);
                    continue;
                }
                let t = age - rise;
                let flash = (-t / 0.08).exp();
                self.canvas
                    .dot(top, 1.0 + 0.9 * shot.room, 0.95 * flash, color);
                let burn = (1.0 - t / self.burn / (0.2 + 0.8 * shot.room)).max(0.0);
                let level = 0.95 * burn.powf(0.9) * smoothstep(0.0, 0.05, t);
                let reach = self.reach * (0.2 + 0.8 * shot.room);
                let tint = gradient::looped(&self.colors, palette + 0.7 * share * (1.0 - burn));
                for i in 0..self.sparks {
                    let around =
                        (i as f32 + 0.5 * r(10 + i)) / self.sparks as f32 * std::f32::consts::TAU;
                    let far = reach * (0.7 + 0.3 * r(30 + i));
                    let place = |t: f32| {
                        let t = t.max(0.0);
                        // Air stops the flight, then the spark sinks.
                        let out = far * (1.0 - (-t / 0.17).exp());
                        [
                            top[0] + out * around.cos(),
                            top[1] + 0.75 * out * around.sin() + 0.5 * self.gravity * t * t,
                        ]
                    };
                    self.canvas
                        .streak(place(t - 0.06), place(t), 0.75, [level * 0.4, level], tint);
                }
            }
        }
        self.canvas.show(out);
        self.shots.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
