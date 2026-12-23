//! Fish with a body that bends: they cross the pond, turn before the edge, rest, and pass below each other.

use std::f32::consts::{PI, TAU};

use led_core::{Rgb, dial::koi};

use super::super::{
    lights::{Light, pair, to_segment},
    noise::hash,
    space::{distance, positions},
    stepper::Stepper,
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

const STEP: f32 = 1.0 / 60.0;
const MAX_STEPS: u32 = 12;
/// Pieces of a body.
const BONES: usize = 8;
/// Half the width at the shoulders of a fish 4 keys long.
const WIDE: f32 = 0.92;
/// Seconds to cross the board, for one beat of the tail, and the most beats a second in real time.
const CROSS: f32 = 8.0;
const BEAT: f32 = 1.2;
const FASTEST: f32 = 2.2;
/// Radians a second it turns.
const TURN: f32 = 1.15;
/// Seconds between two rests, and that one lasts with the slowing down.
const AWAKE: f32 = 12.0;
const REST: f32 = 2.4;
/// Keys between two backs that are too close, and the light of the one below.
const NEAR: f32 = 1.7;
const BELOW: f32 = 0.32;

type Spine = [[f32; 2]; BONES + 1];

struct Fish {
    /// Head first, without the swing of the tail.
    spine: Spine,
    heading: f32,
    /// Of its usual speed.
    pace: f32,
    /// The place in the beat of the tail, `0.0..1.0`.
    beat: f32,
    goal: [f32; 2],
    /// Goals so far: the seed of the next choice.
    goals: i64,
    /// The side it turns to while the goal is behind it: 1, -1, or 0.
    turning: f32,
    /// The part of the time to the next rest that is left, and the seconds of this rest.
    awake: f32,
    rest: f32,
    /// How far it has dived below another, `0.0..=1.0`.
    deep: f32,
}

pub(crate) struct Koi {
    colors: Vec<Rgb>,
    speed: f32,
    count: usize,
    length: f32,
    rests: f32,
    patches: usize,
    stepper: Stepper,
    /// The board the fish are in.
    size: Option<[f32; 2]>,
    fish: Vec<Fish>,
}

impl Koi {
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
            count: dials.get(&koi::FISH) as usize,
            length: dials.get(&koi::LENGTH),
            rests: dials.part(&koi::RESTS),
            patches: dials.get(&koi::PATCHES) as usize,
            stepper: Stepper::new(STEP, MAX_STEPS),
            size: None,
            fish: Vec::new(),
        }
    }

    fn fit(&mut self, size: [f32; 2]) {
        if self.size == Some(size) {
            return;
        }
        self.size = Some(size);
        let [w, h] = size;
        let bone = self.length / BONES as f32;
        self.fish.clear();
        for i in 0..self.count {
            let x = w * (0.3 + 0.4 * (i as f32 * 0.62).fract());
            let y = h * (i as f32 + 1.0) / (self.count + 1) as f32;
            let (side, heading) = if i.is_multiple_of(2) {
                (1.0, 0.0)
            } else {
                (-1.0, PI)
            };
            let mut fish = Fish {
                spine: std::array::from_fn(|k| [x - side * k as f32 * bone, y]),
                heading,
                pace: 1.0,
                beat: hash(i as i64, 1, 0),
                goal: [x, y],
                goals: 0,
                turning: 0.0,
                awake: 0.5 + hash(i as i64, 2, 0),
                rest: 0.0,
                deep: 0.0,
            };
            fish.choose(i as i64, size);
            self.fish.push(fish);
        }
    }

    fn step(&mut self, size: [f32; 2]) {
        let bone = self.length / BONES as f32;
        for i in 0..self.fish.len() {
            let (above, rest) = self.fish.split_at_mut(i);
            let fish = &mut rest[0];
            fish.awake -= STEP * self.rests / AWAKE;
            if fish.awake < 0.0 {
                fish.awake = 0.6 + 0.8 * hash(i as i64, fish.goals, 5);
                fish.rest = REST;
            }
            fish.swim(i as i64, size, bone);
            let beats = ((0.45 + 0.55 * fish.pace) / BEAT).min(FASTEST / self.speed);
            fish.beat = (fish.beat + STEP * beats).fract();
            // The later one makes room.
            let met = above.iter().any(|o| fish.meets(o));
            fish.deep += (f32::from(u8::from(met)) - fish.deep) * STEP * 3.5;
        }
    }

    /// How much of the second colour there is at `along` the body, head 0, tail 1.
    fn patch(&self, along: f32) -> f32 {
        // One lies on the back, more share the way from the head to the tail.
        let (first, gap, half) = match self.patches {
            0 => return 0.0,
            1 => (0.42, 0.0, 0.17),
            n => (0.2, 0.5 / (n - 1) as f32, 0.34 / n as f32),
        };
        (0..self.patches)
            .map(|k| (along - first - k as f32 * gap).abs())
            .map(|off| 1.0 - smoothstep(half * 0.75, half * 1.15, off))
            .fold(0.0, f32::max)
    }
}

impl Fish {
    /// The next goal lies at the other side of the board.
    fn choose(&mut self, seed: i64, [w, h]: [f32; 2]) {
        self.goals += 1;
        let from = if self.spine[0][0] < w / 2.0 {
            0.74
        } else {
            0.06
        };
        self.goal = [
            w * (from + 0.2 * hash(seed, self.goals, 3)),
            1.1 + (h - 2.2).max(0.0) * hash(seed, self.goals, 4),
        ];
    }

    fn swim(&mut self, seed: i64, size: [f32; 2], bone: f32) {
        let [w, h] = size;
        if distance(self.goal, self.spine[0]) < 1.6 {
            self.choose(seed, size);
        }
        self.rest = (self.rest - STEP).max(0.0);
        let pace = if self.rest > 0.0 {
            0.04
        } else if self.deep > 0.5 {
            0.6
        } else if self.turning != 0.0 {
            0.75
        } else {
            1.0
        };
        self.pace += (pace - self.pace) * STEP * 2.2;
        let [x, y] = self.spine[0];
        let mut off = wrap((self.goal[1] - y).atan2(self.goal[0] - x) - self.heading);
        // A goal behind it: it turns to the side with more room, and does not change its mind.
        if off.abs() > 1.7 && self.turning == 0.0 {
            let down = if y > h / 2.0 { -1.0 } else { 1.0 };
            self.turning = down * self.heading.cos().signum();
        }
        if self.turning != 0.0 {
            if off.abs() < 0.9 {
                self.turning = 0.0;
            } else {
                off = self.turning * TURN;
            }
        }
        let turn = (off * 1.6).clamp(-TURN, TURN);
        self.heading = wrap(self.heading + turn * self.pace * STEP);
        let way = w / CROSS * self.pace * STEP;
        let inside = |v: f32, edge: f32, len: f32| {
            let edge = edge.min(len / 2.0);
            v.max(edge).min(len - edge)
        };
        self.spine[0] = [
            inside(x + self.heading.cos() * way, 0.3, w),
            inside(y + self.heading.sin() * way, 0.7, h),
        ];
        // The body follows the head like a rope.
        for k in 1..=BONES {
            let ([ax, ay], [bx, by]) = (self.spine[k - 1], self.spine[k]);
            let (dx, dy) = (bx - ax, by - ay);
            let pull = bone / dx.hypot(dy).max(1e-4);
            self.spine[k] = [ax + dx * pull, ay + dy * pull];
        }
    }

    fn meets(&self, other: &Fish) -> bool {
        let backs = |fish: &Fish| [1, 4, 7].map(|k| fish.spine[k]);
        let others = backs(other);
        backs(self)
            .iter()
            .any(|&a| others.iter().any(|&b| distance(a, b) < NEAR))
    }

    /// The spine with the swing of the tail, half a key to each side.
    fn body(&self) -> Spine {
        std::array::from_fn(|k| {
            let along = k as f32 / BONES as f32;
            let (a, b) = (
                self.spine[k.saturating_sub(1)],
                self.spine[(k + 1).min(BONES)],
            );
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let swing =
                0.69 * (along - 0.15).max(0.0).powf(1.4) * ((self.beat - along * 0.55) * TAU).sin()
                    / dx.hypot(dy).max(1e-4);
            let [x, y] = self.spine[k];
            [x - dy * swing, y + dx * swing]
        })
    }
}

/// Half the width at `along` the body, of that at the shoulders: a round head, a thin root of the tail, a fin.
fn girth(along: f32) -> f32 {
    if along < 0.3 {
        0.55 + 0.45 * smoothstep(0.0, 0.3, along)
    } else if along < 0.8 {
        1.0 - 0.5 * smoothstep(0.4, 0.8, along)
    } else {
        0.5 + 0.38 * smoothstep(0.8, 1.0, along)
    }
}

/// An angle as the same one between -PI and PI.
fn wrap(angle: f32) -> f32 {
    angle - TAU * (angle / TAU).round()
}

impl Effect for Koi {
    /// Each fish has one of the colours and patches of the next.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.fit(ctx.size);
        for _ in 0..self.stepper.steps(ctx.dt, self.speed) {
            self.step(ctx.size);
        }
        let wide = WIDE * (self.length / 4.0).sqrt();
        // The first fish swims on top, so it is drawn last.
        for (i, fish) in self.fish.iter().enumerate().rev() {
            let body = fish.body();
            let middle = body[BONES / 2];
            let far = self.length / 2.0 + wide + 1.0;
            let [skin, spot] = pair(&self.colors, i);
            let light = 1.0 - (1.0 - BELOW) * fish.deep;
            for (px, at) in out.iter_mut().zip(positions(ctx)) {
                if distance(at, middle) > far {
                    continue;
                }
                // How far outside the body, and where along it.
                let (mut off, mut along) = (f32::MAX, 0.0);
                for k in 0..BONES {
                    let (away, part) = to_segment(at, body[k], body[k + 1]);
                    let here = (k as f32 + part) / BONES as f32;
                    let outside = away - wide * girth(here);
                    if outside < off {
                        (off, along) = (outside, here);
                    }
                }
                let cover = light * (1.0 - smoothstep(-0.2, 0.3, off));
                if cover * 255.0 < f32::from(px.a) {
                    continue;
                }
                let color = gradient::open(&[skin, spot], self.patch(along));
                let mut key = Light::DARK;
                key.brighten(cover, || {
                    dim(color, 1.0 - 0.18 * smoothstep(0.6, 1.0, along))
                });
                *px = key.pixel();
            }
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use led_core::Direction;

    use super::*;

    fn pond(size: [f32; 2]) -> Koi {
        let mut koi = Koi::new(Params::new(vec![Rgb::WHITE], 1.0, Direction::Right));
        koi.count = 4;
        koi.fit(size);
        koi
    }

    #[test]
    fn the_fish_stay_in_and_keep_their_length() {
        for size in [[15.0, 5.0], [21.0, 6.0], [4.0, 5.0], [1.0, 1.0], [0.0, 0.0]] {
            let mut koi = pond(size);
            for _ in 0..60 * 60 {
                koi.step(size);
                for fish in &koi.fish {
                    let [x, y] = fish.spine[0];
                    assert!((0.0..=size[0]).contains(&x) && (0.0..=size[1]).contains(&y));
                    let long: f32 = fish.spine.windows(2).map(|p| distance(p[0], p[1])).sum();
                    assert!((long - 4.0).abs() < 0.01, "{size:?}: {long}");
                }
            }
        }
    }

    /// Each crosses the board again and again, rests now and then, and one of two that meet dives.
    #[test]
    fn they_cross_rest_and_dive() {
        let size = [15.0, 5.0];
        let mut koi = pond(size);
        let mut sides = [[false; 2]; 4];
        let (mut rested, mut dived) = (false, false);
        for _ in 0..60 * 40 {
            koi.step(size);
            for (fish, sides) in koi.fish.iter().zip(&mut sides) {
                sides[0] |= fish.spine[0][0] < 4.0;
                sides[1] |= fish.spine[0][0] > 11.0;
                rested |= fish.pace < 0.1;
                dived |= fish.deep > 0.9;
            }
            assert_eq!(koi.fish[0].deep, 0.0, "the first is always on top");
        }
        assert_eq!(sides, [[true; 2]; 4]);
        assert!(rested && dived);
    }
}
