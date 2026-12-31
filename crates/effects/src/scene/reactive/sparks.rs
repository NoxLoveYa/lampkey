//! Reactive: the key is held to a grinding wheel. Hot sparks spray off to one side, fall, bounce on the edge of
//! the board and cool.

use led_core::{Rgb, dial::sparks};

use super::super::{canvas::Canvas, space::heading, tone::gradient, touches::Touches};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// The seconds the sparks of one tap take to leave, and sparks per second while held for each of a tap.
const BURST: f32 = 0.09;
const RATE: f32 = 3.25;
/// Seconds from one strike on the wheel to the next while held, once that gives fewer sparks than the full stream.
const STRIKE: f32 = 1.2;
/// Seconds a spark glows at speed 1.0, and the key after its release.
const LIFE: f32 = 0.85;
const COOL: f32 = 0.5;
/// Key units per second squared.
const GRAVITY: f32 = 20.0;
/// Seconds of flight a spark's streak covers.
const TAIL: f32 = 0.05;
/// More than this many presses at once drop the oldest.
const MAX_KEYS: usize = 10;

/// How a spark flies, from the settings.
#[derive(Clone, Copy)]
struct Metal {
    gravity: f32,
    /// What a bounce keeps of the fall.
    bounce: f32,
}

/// The sparks that follow the tap while the key is held: one stream, or strikes with a pause before each.
#[derive(Clone, Copy)]
struct Stream {
    /// Sparks per second while they fly.
    rate: f32,
    /// Sparks of one strike, and the seconds before it.
    strike: i64,
    pause: f32,
}

impl Stream {
    /// `share` of the full stream of `rate`, `0.0..=1.0`: a few sparks one by one would look like a fault, a short
    /// strike now and then does not.
    fn new(rate: f32, share: f32) -> Self {
        let strike = match share {
            s if s >= 1.0 => i64::MAX,
            s if s <= 0.0 => 0,
            s => (rate * STRIKE * s).round().max(1.0) as i64,
        };
        Self {
            rate,
            strike,
            pause: STRIKE * (1.0 - share),
        }
    }

    /// When spark `i` leaves.
    fn leaves(&self, i: i64) -> f32 {
        i as f32 / self.rate + (i / self.strike + 1) as f32 * self.pause
    }

    /// How many have left after `age` seconds.
    fn left(&self, age: f32) -> i64 {
        let turn = self.strike as f32 / self.rate + self.pause;
        let turns = (age / turn).floor().max(0.0);
        let flying = ((age - turns * turn - self.pause) * self.rate).floor() as i64 + 1;
        turns as i64 * self.strike + flying.clamp(0, self.strike)
    }
}

pub(crate) struct Sparks {
    colors: Vec<Rgb>,
    speed: f32,
    /// Where the wheel throws them.
    side: [f32; 2],
    /// Sparks of one tap.
    tap: f32,
    held: Stream,
    metal: Metal,
    tail: f32,
    keys: Touches,
    canvas: Canvas,
}

impl Sparks {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        let tap = dials.get(&sparks::SPARKS);
        Self {
            colors,
            speed,
            side: heading(direction),
            tap,
            held: Stream::new(RATE * tap, dials.part(&sparks::HELD)),
            metal: Metal {
                gravity: GRAVITY * dials.part(&sparks::FALL),
                bounce: dials.part(&sparks::BOUNCE),
            },
            tail: TAIL * dials.part(&sparks::TAIL),
            keys: Touches::new(MAX_KEYS),
            canvas: Canvas::new(),
        }
    }
}

/// Where a spark from `from` with velocity `v` is after `t` seconds, on a board of `size`: it bounces on the
/// lower edge once, and on the sides.
fn flight(metal: Metal, from: [f32; 2], v: [f32; 2], t: f32, size: [f32; 2]) -> [f32; 2] {
    let Metal { gravity, bounce } = metal;
    let t = t.max(0.0);
    let floor = (size[1] - 0.4).max(from[1]);
    let fall = |y: f32, v: f32, t: f32| y + v * t + 0.5 * gravity * t * t;
    let hit = (-v[1] + (v[1] * v[1] + 2.0 * gravity * (floor - from[1])).sqrt()) / gravity;
    let y = if t < hit {
        fall(from[1], v[1], t)
    } else {
        fall(floor, -(v[1] + gravity * hit) * bounce, t - hit)
    };
    let mut x = from[0] + v[0] * t;
    if x < 0.0 {
        x = -x * bounce;
    } else if x > size[0] {
        x = size[0] - (x - size[0]) * bounce;
    }
    [x, y]
}

impl Effect for Sparks {
    /// A spark leaves in the first colour and cools to the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        /// When the stream begins.
        const STREAM: f32 = BURST + 0.06;
        self.keys.take(ctx);
        self.keys.retain(ctx.t, self.speed, |n| {
            n.gone.is_none_or(|g| g < BURST + LIFE)
        });
        self.canvas.begin(ctx);
        let hue = |p: f32| gradient::open(&self.colors, p);
        for key in self.keys.iter() {
            let n = key.times(ctx.t, self.speed);
            // In fast typing fewer and dimmer ones, or sparks of many keys would flicker on one.
            let tap = (self.tap * (0.2 + 0.8 * key.room)) as i64;
            let power = 0.3 + 0.7 * key.room;
            // Spark `i` leaves at this age: a burst, then the stream while held.
            let leaves = |i: i64| {
                if i < tap {
                    BURST * i as f32 / tap as f32
                } else {
                    STREAM + self.held.leaves(i - tap)
                }
            };
            // The last spark that has left the wheel at an age.
            let left_by = |age: f32| tap - 1 + self.held.left(age - STREAM);
            let first = if n.age > BURST + LIFE {
                left_by(n.age - LIFE)
            } else {
                0
            };
            for i in first..=left_by(n.held) {
                let age = n.age - leaves(i);
                if !(0.0..LIFE).contains(&age) {
                    continue;
                }
                let r = |k: i64| key.random(i * 4 + k);
                let throw = 4.0 + 9.0 * r(0);
                let lift = -2.5 - 6.5 * r(1);
                let v = [
                    self.side[0] * throw + self.side[1].abs() * (r(2) - 0.5) * 10.0,
                    // Thrown up it goes higher, thrown down it just falls.
                    lift * (1.0 - self.side[1] * 0.5),
                ];
                let left = 1.0 - age / LIFE;
                self.canvas.streak(
                    flight(self.metal, key.pos, v, age - self.tail, ctx.size),
                    flight(self.metal, key.pos, v, age, ctx.size),
                    0.78,
                    [0.35 * left * power, (1.5 * left).min(1.0) * power],
                    hue(1.15 * age / LIFE),
                );
            }
            let hot = n.gone.map_or(1.0, |g| (1.0 - g / COOL).max(0.0));
            self.canvas
                .dot(key.pos, 1.0, hot * hot, hue(0.6 * (1.0 - hot)));
        }
        self.canvas.show(out);
        self.keys.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The full stream is the one from before there was a setting, to the bit.
    #[test]
    fn a_full_stream_has_no_pause_and_none_has_no_spark() {
        let (full, none) = (Stream::new(26.0, 1.0), Stream::new(26.0, 0.0));
        for frame in -20..36_000 {
            let age = frame as f32 / 60.0;
            assert_eq!(full.left(age), (age * 26.0).floor().max(-1.0) as i64 + 1);
            assert_eq!(none.left(age), 0);
        }
        for i in 0..10_000 {
            assert_eq!(full.leaves(i), i as f32 / 26.0);
        }
    }

    #[test]
    fn a_thin_stream_comes_in_strikes_with_a_pause_before_each() {
        let thin = Stream::new(26.0, 0.1);
        assert_eq!(thin.strike, 3);
        let gaps: Vec<f32> = (0..12)
            .map(|i| thin.leaves(i + 1) - thin.leaves(i))
            .collect();
        for (i, gap) in gaps.iter().enumerate() {
            assert_eq!(*gap > 1.0, i % 3 == 2, "{gaps:?}");
        }
        assert!(thin.leaves(0) > 1.0, "the tap has its own sparks");
        // What has left is what leaves by then, at any age.
        for frame in -20..3_600 {
            let age = frame as f32 / 60.0 + 0.004;
            let by_then = (0..200).filter(|&i| thin.leaves(i) <= age).count();
            assert_eq!(thin.left(age), by_then as i64, "{age}");
        }
        // Little of a small stream is still one spark at a time.
        assert_eq!(Stream::new(9.75, 0.01).strike, 1);
    }

    #[test]
    fn a_spark_bounces_once_and_stays_between_the_sides() {
        let size = [15.0, 5.0];
        let metal = Metal {
            gravity: GRAVITY,
            bounce: 0.5,
        };
        let at = |t: f32| flight(metal, [14.0, 2.5], [8.0, -4.0], t, size);
        assert_eq!(at(0.0), [14.0, 2.5]);
        let path: Vec<_> = (0..80).map(|i| at(i as f32 * 0.01)).collect();
        let hit = path.iter().position(|p| p[1] > 4.4).unwrap();
        assert!(path[..=hit].iter().all(|p| p[1] <= 4.61));
        assert!(path.iter().all(|p| (0.0..=15.0).contains(&p[0])));
        // Up, down, and up again after the floor.
        let turns = path
            .windows(3)
            .filter(|w| (w[1][1] - w[0][1]) * (w[2][1] - w[1][1]) < 0.0)
            .count();
        assert!(turns >= 2, "{turns}");
    }
}
