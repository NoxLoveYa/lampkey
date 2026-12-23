//! Butterflies: two wings and a gap for the body. They beat, glide in small hops across the board, and sit down.

use std::f32::consts::TAU;

use led_core::{Rgb, dial::butterflies};

use super::super::{
    lights::{Light, pair},
    noise::hash,
    space::{distance, positions},
    stepper::Stepper,
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

const STEP: f32 = 1.0 / 60.0;
const MAX_STEPS: u32 = 12;
/// Seconds to cross the board.
const CROSS: f32 = 10.0;
/// The most beats a second in real time.
const FASTEST: f32 = 2.5;
/// Seconds of a glide, of a rest, and from one rest to the next.
const GLIDE: f32 = 1.5;
const SIT: f32 = 3.0;
const FLY: f32 = 14.0;
/// Half the gap for the body, and the width of a closed wing, in keys.
const BODY: f32 = 0.42;
const CLOSED: f32 = 0.6;

#[derive(Clone, Copy, PartialEq)]
enum Flight {
    Beat,
    Glide,
    /// On this place.
    Sit([f32; 2]),
}

struct Butterfly {
    at: [f32; 2],
    pace: [f32; 2],
    flight: Flight,
    /// Seconds until the next one, and how many there were: the seed of the next choice.
    left: f32,
    flights: i64,
    /// The height it beats up to.
    height: f32,
    /// The place in a beat, `0.0..1.0`: open at 0.
    beat: f32,
    /// The part of the time to the next rest that is left.
    fresh: f32,
}

pub(crate) struct Butterflies {
    colors: Vec<Rgb>,
    speed: f32,
    count: usize,
    /// Keys a wing is wide and high.
    wing: f32,
    /// Beats in a scene second.
    beats: f32,
    sits: f32,
    stepper: Stepper,
    /// The board they fly over.
    size: Option<[f32; 2]>,
    flock: Vec<Butterfly>,
}

impl Butterflies {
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
            count: dials.get(&butterflies::COUNT) as usize,
            wing: dials.get(&butterflies::SIZE),
            beats: (dials.get(&butterflies::BEATS) / 60.0).min(FASTEST / speed),
            sits: dials.part(&butterflies::SITS),
            stepper: Stepper::new(STEP, MAX_STEPS),
            size: None,
            flock: Vec::new(),
        }
    }

    /// Keys beyond an edge where nothing of one can be seen.
    fn beyond(&self) -> f32 {
        self.wing + BODY
    }

    fn fit(&mut self, size: [f32; 2]) {
        if self.size == Some(size) {
            return;
        }
        self.size = Some(size);
        let [w, h] = size;
        let beyond = self.beyond();
        self.flock.clear();
        self.flock.extend((0..self.count).map(|i| {
            let seed = i as i64;
            Butterfly {
                at: [
                    (0.25 + i as f32 / self.count as f32).fract() * (w + 2.0 * beyond) - beyond,
                    h * (0.35 + 0.3 * (i % 2) as f32),
                ],
                pace: [w / CROSS, 0.0],
                flight: Flight::Beat,
                left: 1.0 + 2.0 * hash(seed, 2, 1),
                flights: 0,
                height: h * 0.4,
                beat: hash(seed, 1, 1),
                fresh: 0.35 + hash(seed, 3, 1),
            }
        }));
    }

    fn step(&mut self, ctx: &FrameCtx) {
        let [w, h] = ctx.size;
        let beyond = self.beyond();
        let path = w + 2.0 * beyond;
        for i in 0..self.flock.len() {
            // Keys to the next one ahead, against its even share of the way: they keep apart.
            let ahead = (self.flock.iter().enumerate())
                .filter(|&(j, _)| j != i)
                .map(|(_, o)| (o.at[0] - self.flock[i].at[0]).rem_euclid(path))
                .fold(path, f32::min);
            let room = ahead / (path / self.count as f32);
            // Beyond an edge it hurries: one alone is soon back.
            let hurry = if (0.0..w).contains(&self.flock[i].at[0]) {
                1.0
            } else {
                1.8
            };
            let pace = w / CROSS * hurry * (0.2 + 0.8 * room).clamp(0.35, 1.5);
            let fly = &mut self.flock[i];
            fly.left -= STEP;
            fly.fresh -= STEP * self.sits / FLY;
            if fly.left < 0.0 {
                fly.next(i, ctx, self.wing);
            }
            let [x, y] = fly.at;
            // It rises on its beats and sinks when it glides.
            let aim = match fly.flight {
                Flight::Beat => [pace, (fly.height - y) * 1.5],
                Flight::Glide => [pace * 1.15, 0.8],
                Flight::Sit(place) => [(place[0] - x) * 3.0, (place[1] - y) * 3.0],
            };
            for (pace, aim) in fly.pace.iter_mut().zip(aim) {
                *pace += (aim - *pace) * STEP * 3.0;
            }
            let x = x + fly.pace[0] * STEP;
            let y = (y + fly.pace[1] * STEP).min(h - self.wing / 2.0 - 0.1);
            fly.at = [
                if x > w + beyond { x - path } else { x },
                y.max(0.8_f32.min(h / 2.0)),
            ];
            let beats = match fly.flight {
                // The wings open first, then they are held.
                Flight::Glide if !(0.03..0.97).contains(&fly.beat) => 0.0,
                Flight::Sit(_) => self.beats * 0.4,
                _ => self.beats,
            };
            fly.beat = (fly.beat + beats * STEP).fract();
        }
    }
}

impl Butterfly {
    /// Beat and glide take turns. After a glide a tired one sits down on a key near by.
    fn next(&mut self, i: usize, ctx: &FrameCtx, wing: f32) {
        self.flights += 1;
        let seed = self.flights;
        let chance = |what: i64| hash(i as i64, seed, what);
        let [w, h] = ctx.size;
        if self.flight == Flight::Beat {
            (self.flight, self.left) = (Flight::Glide, GLIDE);
            return;
        }
        let tired = self.flight == Flight::Glide && self.fresh < 0.0;
        if tired && (1.5..w - 2.0).contains(&self.at[0]) {
            let ahead = [self.at[0] + 0.6, self.at[1]];
            let key = positions(ctx)
                .filter(|&[_, y]| y > 0.9 && y < h - 0.9)
                .min_by(|&a, &b| distance(a, ahead).total_cmp(&distance(b, ahead)));
            if let Some([x, y]) = key {
                self.fresh = 0.6 + 0.8 * chance(2);
                // It stands on the key, its wings above it.
                (self.flight, self.left) = (Flight::Sit([x, y - (wing - 1.0) / 2.0]), SIT);
                return;
            }
        }
        (self.flight, self.left) = (Flight::Beat, 1.8 + 1.4 * chance(3));
        // Every other one flies lower, so two that pass are seen apart.
        let lane = if i.is_multiple_of(2) { 0.2 } else { 0.42 };
        self.height = h * (lane + 0.16 * chance(4));
    }

    /// How far the wings are open, `0.0..=1.0`: they stay a moment at both ends.
    fn open(&self) -> f32 {
        smoothstep(0.0, 1.0, 0.5 + 0.5 * (self.beat * TAU).cos())
    }
}

/// How much of a butterfly is at `[dx, dy]` from its middle, and how far out on the wing that is.
fn wings([dx, dy]: [f32; 2], wing: f32, open: f32) -> (f32, f32) {
    let gap = BODY * open;
    let wide = CLOSED + (wing - CLOSED) * open;
    let out = (dx.abs() - gap) / wide;
    // The upper corner reaches out, the lower one is round.
    let top = -wing / 2.0 * (0.8 + 0.3 * out);
    let low = wing / 2.0 * (1.05 - 0.65 * out * out);
    let outside = (top - dy).max(dy - low).max((out - 1.0) * wide);
    let body = 1.0 - open * (1.0 - smoothstep(gap - 0.3, gap + 0.1, dx.abs()));
    ((1.0 - smoothstep(-0.2, 0.4, outside)) * body, out)
}

impl Effect for Butterflies {
    /// Each has one of the colours inside and the next at the tips of its wings.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.fit(ctx.size);
        for _ in 0..self.stepper.steps(ctx.dt, self.speed) {
            self.step(ctx);
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            for (i, fly) in self.flock.iter().enumerate() {
                if (x - fly.at[0]).abs() > self.beyond() + 0.5 {
                    continue;
                }
                // Drawn a little nearer to where its wings fill whole rows.
                let row = (fly.at[1] - self.wing / 2.0) * TAU;
                let middle = fly.at[1] - 0.12 * row.sin();
                let open = fly.open();
                let (cover, reach) = wings([x - fly.at[0], y - middle], self.wing, open);
                light.brighten(cover, || {
                    let colors = pair(&self.colors, i);
                    let color = gradient::open(&colors, smoothstep(0.48, 0.7, reach));
                    dim(color, 0.85 + 0.15 * open)
                });
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::Direction;

    use super::*;
    use crate::testing::grid;

    #[test]
    fn they_fly_glide_sit_and_come_back() {
        let g = grid(5, 15);
        let ctx = g.ctx(Duration::ZERO, Duration::ZERO, &[]);
        let mut flies = Butterflies::new(Params::new(vec![Rgb::WHITE], 1.0, Direction::Right));
        flies.fit(ctx.size);
        let (mut sat, mut laps) = ([false; 3], [0; 3]);
        for _ in 0..60 * 90 {
            let before: Vec<f32> = flies.flock.iter().map(|f| f.at[0]).collect();
            flies.step(&ctx);
            for (i, fly) in flies.flock.iter().enumerate() {
                assert!((0.8..=3.9).contains(&fly.at[1]), "{}", fly.at[1]);
                sat[i] |= matches!(fly.flight, Flight::Sit(_)) && fly.pace[0].abs() < 0.05;
                if fly.at[0] < before[i] - 1.0 {
                    laps[i] += 1;
                    // Out of sight on both sides of the jump.
                    assert!(before[i] > 17.0 && fly.at[0] < -2.0);
                }
            }
        }
        assert_eq!(sat, [true; 3]);
        assert!(laps.iter().all(|&n| n >= 3), "{laps:?}");
    }

    #[test]
    fn wings_are_two_when_open_and_one_when_closed() {
        let at = |dx: f32, open: f32| wings([dx, 0.0], 2.0, open).0;
        assert!(at(0.0, 1.0) < 0.1, "the body is a gap");
        assert_eq!((at(1.2, 1.0), at(-1.2, 1.0)), (1.0, 1.0));
        assert_eq!(at(0.0, 0.0), 1.0);
        assert!(at(1.2, 0.0) < 0.1);
        assert!(at(3.0, 1.0) == 0.0);
    }
}
