//! Rain that comes in gusts: slanted drops with a long tail, that splash on the bottom row.

use led_core::{Direction, Rgb, dial::rain};

use super::super::{
    laps::{mix, turn},
    lights::cycle,
    noise::hash,
    space::{heading, positions, time},
    tone::{alpha, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Key units between two lanes: wide enough that a drop is seen by itself.
const LANE: f32 = 1.25;
/// Shortest and longest time from drop to drop in a lane, seconds.
const PERIOD: [f32; 2] = [1.15, 1.8];
/// Above this speed the drops fall faster but come no more often, or a key would flicker.
const DENSEST: f32 = 1.2;
/// Gusts a second, and the share of the drops that fall between two of them.
const GUSTS: f64 = 1.0 / 6.0;
const THIN: f32 = 0.55;
/// Key units per second, for the slowest and the fastest drop.
const FALL: [f32; 2] = [7.0, 10.0];
/// Key units a drop is blown sideways per key it falls, when `direction` is left or right: one key over the board,
/// as the rows of a keyboard are shifted, so a drop to the right runs down one line of keys.
const WIND: f32 = 0.25;
/// Seconds a splash lasts, and its brightness.
const SPLASH: f32 = 0.5;
const SPRAY: f32 = 0.85;

pub(crate) struct Rain {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    /// How many drops, how strong the wind and how large the splashes are, of the usual.
    drops: f32,
    wind: f32,
    splash: f32,
    /// Key units behind a drop until it is dark.
    tail: f32,
    falling: Vec<Drop>,
}

/// A drop this frame.
struct Drop {
    /// Key units from the left where it hits the bottom.
    x: f32,
    /// Key units from the top.
    head: f32,
    light: f32,
    /// How far through its splash it is, `0.0..1.0`, while there is one.
    splash: Option<f32>,
}

impl Rain {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            direction,
            drops: dials.part(&rain::DROPS),
            wind: dials.part(&rain::WIND),
            splash: dials.part(&rain::SPLASH),
            tail: dials.get(&rain::TAIL),
            falling: Vec::new(),
        }
    }
}

impl Effect for Rain {
    /// The drop is the first colour, its tail and its splash run through the rest. Left and right are wind; up turns
    /// the whole picture over, so the drops rise.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let lean = heading(self.direction)[0] * WIND * self.wind;
        let lanes = (w / LANE).round().max(1.0) as i64;
        let ground = h - 0.5;
        let apart = (self.speed / DENSEST).max(1.0) / self.drops;
        self.falling.clear();
        for lane in 0..lanes {
            let period = mix(PERIOD, hash(lane, 1, 0)) * apart;
            // Spread out in time, so the lanes never fall in step.
            let offset = lane as f32 * 0.382 + 0.2 * hash(lane, 2, 0);
            let (newest, f) = cycle(t / f64::from(period) + f64::from(offset));
            // The one before may still trail its tail over the board.
            for back in 0..2 {
                let (n, age) = (newest - back, (f + back as f32) * period);
                let gust = smoothstep(-0.35, 0.35, turn(t - f64::from(age), GUSTS).sin());
                if hash(lane, n, 5) > mix([THIN, 1.0], gust) {
                    continue;
                }
                let pace = hash(lane, n, 3);
                let head = age * mix(FALL, pace) - 0.6;
                let since = (head - ground) / mix(FALL, pace) / SPLASH;
                self.falling.push(Drop {
                    x: (lane as f32 + 0.25 + 0.5 * hash(lane, n, 4)) * w / lanes as f32,
                    head,
                    // The slow ones are far away.
                    light: 0.7 + 0.3 * pace,
                    splash: (0.0..1.0).contains(&since).then_some(since),
                });
            }
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let y = if self.direction == Direction::Up {
                h - y
            } else {
                y
            };
            let (mut level, mut at) = (0.0, 0.0);
            for drop in &self.falling {
                let dx = (x - (drop.x - lean * (ground - y))).abs();
                let behind = drop.head - y;
                if dx < 0.8 && (-0.6..self.tail + 0.5).contains(&behind) {
                    // The head is a key long, then the tail fades.
                    let along = if behind < 0.0 {
                        1.0 + behind / 0.6
                    } else {
                        1.0 - (behind - 0.5).max(0.0) / self.tail
                    };
                    let streak = drop.light * along * (1.0 - smoothstep(0.45, 0.8, dx));
                    if streak > level {
                        level = streak;
                        at = 0.6 * behind.max(0.0) / (self.tail + 0.5);
                    }
                }
                if let Some(age) = drop.splash.filter(|_| y > h - 1.0) {
                    // Three keys wide once it has run apart.
                    let reach = (0.6 + 1.1 * age.sqrt()) * self.splash;
                    let near = 1.0 - smoothstep(reach - 0.5, reach + 0.4, (x - drop.x).abs());
                    let spray = (SPRAY * self.splash).min(1.0) * (1.0 - age).powf(0.7);
                    let splash = drop.light * near * spray;
                    if splash > level {
                        (level, at) = (splash, 0.25 + 0.6 * age);
                    }
                }
            }
            let a = alpha(level);
            if a > 0 {
                // Faint drops take more of the next colour, or they look grey.
                let faint = 0.45 * (1.0 - level);
                *px = Rgba::new(gradient::open(&self.colors, at + faint), a);
            }
        }
        next_frame(ctx.t)
    }
}
