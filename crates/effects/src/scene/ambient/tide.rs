//! A water level that swells and falls behind a line of foam, and leaves foam where it was.

use std::f32::consts::{PI, TAU};

use led_core::{Direction, Rgb, dial::tide};

use super::super::{
    laps::turn,
    lights::cycle,
    noise::{hash, noise},
    space::{positions, time},
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds from one high water to the next.
const SWELL: f32 = 7.0;
/// The part of a swell the water takes to come in.
const RISE: f32 = 0.4;
/// The foam left behind: how many moments of the past are looked at, and seconds between them.
const TRACES: usize = 7;
const TRACE: f32 = 0.22;

pub(crate) struct Tide {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    /// Scene seconds the water stands still, low then high.
    rest: [f32; 2],
    /// Low and high water, as a part of the board.
    low: f32,
    high: f32,
    /// Of the usual: how much one wave differs from the next, and how much foam there is.
    uneven: f32,
    foam: f32,
}

impl Tide {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        let rest = [tide::REST_LOW, tide::REST_HIGH].map(|d| dials.get(&d) * speed);
        Self {
            colors,
            speed,
            direction,
            rest,
            low: dials.part(&tide::LOW),
            high: dials.part(&tide::HIGH),
            uneven: dials.part(&tide::UNEVEN),
            foam: dials.part(&tide::FOAM),
        }
    }

    /// How far the water has come at `t`, in key units, on a board `len` deep. `side` is the place along the shore.
    fn reach(&self, t: f64, side: f32, len: f32) -> f32 {
        let (n, f) = wave(t, self.rest);
        // Comes in fast, runs out slowly, and stops and starts gently at both ends.
        let f = if f < RISE {
            f / (2.0 * RISE)
        } else {
            0.5 + (f - RISE) / (2.0 * (1.0 - RISE))
        };
        let swell = 0.5 - 0.5 * (f * TAU).cos();
        // Every wave gets another height, changed at low water. It loses a share of the way from low to high, so the
        // two dials hold on a narrow range too, and none falls back to the low water itself.
        let usual = (tide::HIGH.default - tide::LOW.default) / 100.0;
        let lost = 0.22 * self.uneven * hash(n, 5, 0) * ((self.high - self.low) / usual);
        let high = (self.high - lost).max(self.low + 0.1);
        let ragged = noise(f64::from(side) * 0.38, 3.0, t * 0.35) - 0.5;
        // The chop goes on while the water rests.
        let chop = (side * 0.8 + turn(t, 0.35)).sin() * 0.16;
        (self.low + (high - self.low) * swell) * len
            + ragged * (0.6 + len * 0.17) * self.uneven
            + chop
    }
}

/// The number of the wave at `t` and how far it is through its swell, `0.0..=1.0`. The water comes in, rests high,
/// runs out and rests low.
fn wave(t: f64, [rest_low, rest_high]: [f32; 2]) -> (i64, f32) {
    let period = SWELL + rest_high + rest_low;
    let (n, f) = cycle(t / f64::from(period));
    let at = f * period;
    let rise = RISE * SWELL;
    let at = if at < rise {
        at
    } else {
        (at - rest_high).clamp(rise, SWELL)
    };
    (n, at / SWELL)
}

impl Effect for Tide {
    /// The water runs toward `direction` and back. The first colour is the foam, the rest the water from
    /// the surface down.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let len = match self.direction {
            Direction::Left | Direction::Right => w,
            Direction::Up | Direction::Down => h,
        };
        // As wide as the board allows: one key of foam in 5 rows, more along 15 columns.
        let foam = (len * 0.13).clamp(0.75, 1.5) * self.foam;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            // Distance from the edge the water comes from, and the place along that edge.
            let (depth, side) = match self.direction {
                Direction::Right => (x, y),
                Direction::Left => (w - x, y),
                Direction::Down => (y, x),
                Direction::Up => (h - y, x),
            };
            let below = self.reach(t, side, len) - depth;
            let line = if foam > 0.0 {
                1.0 - smoothstep(0.0, foam, (below - foam * 0.2).abs())
            } else {
                0.0
            };
            let water = smoothstep(-0.3, 0.5, below);
            let mut trace = 0.0_f32;
            if below < 0.0 {
                for i in 1..=TRACES {
                    let then = self.reach(t - f64::from(i as f32 * TRACE), side, len) - depth;
                    let left = 1.0 - i as f32 / (TRACES + 1) as f32;
                    trace = trace.max(smoothstep(-0.2, 0.4, then) * left);
                }
                // Lace, not a sheet.
                let lace = noise(f64::from(x) * 0.9, f64::from(y) * 0.9, 40.0);
                trace *= 0.45 * self.foam * smoothstep(0.35, 0.7, lace);
            }
            let deep = (below / len).clamp(0.0, 1.0);
            // Slow bands of light in the water.
            let glint = 0.5 + 0.5 * (deep * 3.0 * PI + side * 0.3).cos();
            let body = water * (0.3 + 0.45 * glint * (1.0 - deep));
            let foamy = line.max(trace);
            // Thin foam lets the water shine through.
            let at = (1.0 - line) * (0.4 + 0.8 * deep);
            let a = alpha(water.max(foamy));
            if a > 0 {
                let color = gradient::open(&self.colors, at);
                *px = Rgba::new(dim(color, foamy.max(body)), a);
            }
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rest is as long in real time at any speed, and the water eases into it and out of it.
    #[test]
    fn a_rest_is_real_seconds_and_the_water_stops_gently() {
        const DT: f64 = 1.0 / 600.0;
        for speed in [0.1, 1.0, 4.0] {
            let rest = [3.0 * speed, 2.0 * speed];
            let cycle = f64::from((SWELL + rest[0] + rest[1]) / speed);
            let phase = |i: usize| wave(i as f64 * DT * f64::from(speed), rest).1;
            let steps = (cycle / DT).round() as usize;
            let resting = |at: f32| (0..steps).filter(|&i| phase(i) == at).count() as f64 * DT;
            assert!((resting(1.0) - 3.0).abs() < 0.02, "low at {speed}");
            let high = RISE * SWELL / SWELL;
            assert!((resting(high) - 2.0).abs() < 0.02, "high at {speed}");
            // No jump anywhere: a frame moves the swell no faster than it runs without rests.
            let fastest = (DT * f64::from(speed / SWELL)) as f32;
            for i in 1..steps {
                let step = (phase(i) - phase(i - 1)).rem_euclid(1.0);
                assert!(step <= fastest * 1.01, "{step} at {i}, speed {speed}");
            }
        }
    }

    #[test]
    fn without_rests_a_wave_is_one_swell() {
        for (t, n, f) in [(0.0, 0, 0.0), (3.5, 0, 0.5), (8.75, 1, 0.25)] {
            let (number, place) = wave(t, [0.0, 0.0]);
            assert!(number == n && (place - f).abs() < 1e-6, "{t}");
        }
    }
}
