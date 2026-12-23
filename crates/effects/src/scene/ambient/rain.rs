//! Drops that fall down the columns and splash on the bottom row.

use led_core::{Direction, Rgb};

use super::super::{
    laps::mix,
    lights::cycle,
    noise::hash,
    space::{heading, positions, time},
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Key units between two lanes. A lane has one drop at a time, so drops never pile up on a key.
const LANE: f32 = 1.0;
/// Shortest and longest time from drop to drop in a lane, seconds.
const PERIOD: [f32; 2] = [1.3, 2.3];
/// Above this speed the drops fall faster but come no more often, or a key would flicker.
const DENSEST: f32 = 1.2;
/// Key units per second, for the slowest and the fastest drop, and the length of the streak behind it.
const FALL: [f32; 2] = [6.0, 9.5];
const TAIL: f32 = 2.6;
/// Key units a drop is blown sideways per key it falls, when `direction` is left or right.
const WIND: f32 = 0.55;
/// Seconds a splash lasts, and the key units it runs to each side.
const SPLASH: f32 = 0.5;
const SPREAD: f32 = 1.8;
/// Its brightness: under the drops', since the splashes of a few lanes share a key and must not flicker.
const SPRAY: f32 = 0.6;

pub(crate) struct Rain {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    drops: Vec<Drop>,
}

/// A drop this frame.
struct Drop {
    /// Key units from the left where it hits the bottom.
    x: f32,
    /// Key units from the top.
    head: f32,
    light: f32,
    /// Seconds since it hit, while the splash is seen.
    splash: Option<f32>,
}

impl Rain {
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
            drops: Vec::new(),
        }
    }
}

impl Effect for Rain {
    /// The drop is the first colour, its splash runs through the rest. Left and right are wind; up turns the
    /// whole picture over, so the drops rise.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let wind = heading(self.direction)[0] * WIND;
        let lanes = (w / LANE).round().max(1.0) as i64;
        let ground = h - 0.5;
        let apart = (self.speed / DENSEST).max(1.0);
        self.drops.clear();
        for lane in 0..lanes {
            let period = mix(PERIOD, hash(lane, 1, 0)) * apart;
            // Spread out in time, so the rain never pauses.
            let (n, f) = cycle(
                t / f64::from(period) + f64::from(lane as f32 * 0.382 + 0.2 * hash(lane, 2, 0)),
            );
            let pace = hash(lane, n, 3);
            let head = f * period * mix(FALL, pace) - 0.6;
            let since = (head - ground) / mix(FALL, pace);
            self.drops.push(Drop {
                x: (lane as f32 + 0.2 + 0.6 * hash(lane, n, 4)) * w / lanes as f32,
                head,
                // The slow ones are far away.
                light: 0.6 + 0.4 * pace,
                splash: (0.0..SPLASH).contains(&since).then_some(since),
            });
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let y = if self.direction == Direction::Up {
                h - y
            } else {
                y
            };
            let (mut level, mut at) = (0.0, 0.0);
            for drop in &self.drops {
                let dx = (x - (drop.x - wind * (ground - y))).abs();
                let behind = drop.head - y;
                if dx < 0.8 && (-0.7..TAIL).contains(&behind) {
                    let along = if behind < 0.0 {
                        1.0 + behind / 0.7
                    } else {
                        1.0 - behind / TAIL
                    };
                    let streak = drop.light * along * (1.0 - smoothstep(0.4, 0.75, dx));
                    if streak > level {
                        (level, at) = (streak, (behind.abs() / TAIL * 1.6).min(1.0) * 0.5);
                    }
                }
                if let Some(since) = drop.splash.filter(|_| y > h - 1.0) {
                    let age = since / SPLASH;
                    let front = 0.3 + SPREAD * age.sqrt();
                    let ring = 1.0 - smoothstep(0.0, 1.0, ((x - drop.x).abs() - front).abs());
                    let splash = SPRAY * drop.light * ring * (1.0 - age);
                    if splash > level {
                        (level, at) = (splash, 0.4 + 0.6 * age);
                    }
                }
            }
            let a = alpha(level);
            if a > 0 {
                // Faint drops take more of the next colour, or they look grey.
                let faint = 0.4 * (1.0 - level);
                *px = Rgba::new(gradient::open(&self.colors, at + faint), a);
            }
        }
        next_frame(ctx.t)
    }
}
