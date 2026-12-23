//! Ridges of sand: a lit side that rises to a crest, and a hard shadow behind it.

use std::time::Duration;

use led_core::{Direction, Rgb, dial::dunes};

use super::super::{
    laps::mix,
    lights::cycle,
    noise::{hash, noise},
    space::{positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// How far a ridge leans over from one side of the board to the other: keys along per key across.
const LEAN: f32 = 0.6;
/// Keys per second.
const CREEP: f64 = 0.25;
/// Of the way to the next ridge: how far a crest wanders. Below 1, so crests come close and never cross.
const WANDER: f32 = 0.84;
/// Changes of a bend per second.
const BEND: f64 = 0.05;
/// Keys the light takes to rise to the crest, and keys of shadow behind it.
const SLOPE: f32 = 4.0;
const LEE: f32 = 2.2;
/// Seconds from one gust on a ridge to the next on it, for each ridge, and how long one blows.
const GUST: f32 = 10.0;
const BLOW: f32 = 1.5;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct Dunes {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    ridges: f32,
    creep: f64,
    /// 0 a soft shadow, 1 a hard one.
    shadow: f32,
    /// Of the usual: how often a gust comes.
    gusts: f32,
}

impl Dunes {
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
            ridges: dials.get(&dunes::RIDGES),
            creep: CREEP * f64::from(dials.part(&dunes::CREEP)),
            shadow: dials.part(&dunes::SHADOW),
            gusts: dials.part(&dunes::GUSTS),
        }
    }

    /// How much sand blows off ridge `i`, `0.0..=1.0`, at a key `behind` its crest and at `side` of `wide` keys.
    fn gust(&self, t: f64, i: i64, behind: f32, side: f32, wide: f32) -> f32 {
        if self.gusts <= 0.0 {
            return 0.0;
        }
        let period = GUST * self.ridges / self.gusts;
        let blown = cycle(t / f64::from(period) + f64::from(hash(i, 7, 1))).1 * period / BLOW;
        if blown >= 1.0 {
            return 0.0;
        }
        // It runs along the crest, from beyond one side of the board to beyond the other.
        let head = blown * (wide + 4.0) - 2.0;
        let near = 1.0 - smoothstep(1.0, 2.6, (side - head).abs());
        let far = 1.0 - smoothstep(2.0, 4.5, behind);
        let grain = noise(
            f64::from(behind) * 0.9 - t * 2.5,
            f64::from(side) * 1.3,
            5.0,
        );
        near * far * mix([0.35, 1.0], grain)
    }
}

/// Where ridge `i` has its crest, in ridges, at `side` keys across.
fn crest(i: i64, side: f32, t: f64) -> f64 {
    let bend = noise(i as f64 * 5.7 + 0.3, f64::from(side) * 0.2, t * BEND) - 0.5;
    i as f64 + f64::from(WANDER * bend)
}

impl Effect for Dunes {
    /// The ridges creep toward `direction`. The first colour is the crest, the middle ones the slope, the last the
    /// shadow.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let (len, wide) = match self.direction {
            Direction::Left | Direction::Right => (w, h),
            Direction::Up | Direction::Down => (h, w),
        };
        let space = ((len + LEAN * wide) / self.ridges).max(0.5);
        // One colour has only its light to show the shadow with.
        let shade = if self.colors.len() < 2 { 0.75 } else { 0.4 };
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (along, side) = match self.direction {
                Direction::Right => (x, y),
                Direction::Left => (w - x, y),
                Direction::Down => (y, x),
                Direction::Up => (h - y, x),
            };
            let at = (f64::from(along + LEAN * side) - t * self.creep) / f64::from(space);
            // The ridge this key is behind. A crest wanders less than half a ridge, so it is one of two.
            let mut i = at.floor() as i64 - 1;
            let mut here = crest(i, side, t);
            let mut next = crest(i + 1, side, t);
            while next <= at {
                i += 1;
                (here, next) = (next, crest(i + 1, side, t));
            }
            let behind = (at - here) as f32 * space;
            let ahead = (next - at) as f32 * space;
            let gap = behind + ahead;

            let lit = 1.0 - smoothstep(0.0, SLOPE.min(gap * 0.8), ahead);
            let lee = LEE.min(gap * 0.45);
            let dark = smoothstep(0.0, mix([3.0, 0.4], self.shadow), behind)
                * (1.0 - smoothstep(lee * 0.5, lee + 1.0, behind));
            let gust = self.gust(t, i, behind, side, wide);
            let tone = (0.5 - 0.5 * lit + 0.5 * dark) * (1.0 - gust);
            let level = mix([(0.8 + 0.2 * lit) * (1.0 - shade * dark), 1.0], gust);
            *px = Rgba::opaque(dim(gradient::open(&self.colors, tone), level));
        }
        Next::At(ctx.t + FRAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The loop in `render` finds the ridge of a key only while the crests keep their order.
    #[test]
    fn crests_never_cross() {
        for step in 0..4000 {
            let (t, side) = (f64::from(step) * 1.7, (step % 15) as f32);
            for i in -3..6 {
                assert!(crest(i, side, t) < crest(i + 1, side, t), "{i} at {t} s");
                assert!((crest(i, side, t) - i as f64).abs() < 0.5, "{i} at {t} s");
            }
        }
    }
}
