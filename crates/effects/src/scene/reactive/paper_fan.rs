//! Reactive: a paper fan unfolds from the key, rib by rib from left to right, light and dark in turn with a rim. It
//! sways while the key is held and folds back from right to left. The later of two lies in front.

use std::f32::consts::TAU;

use led_core::{Rgb, dial::paper_fan as set};

use super::super::{
    paint::over,
    space::positions,
    tone::{dim, smoothstep},
    touches::{Times, Touches},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0 it takes to open, and a tap keeps it open after that.
const OPEN: f32 = 0.25;
const SHOWN: f32 = 0.12;
/// Real seconds it takes at least, at any speed: a wide one lights half the board, and that must not be a flash.
const SOFT: f32 = 0.25;
/// Seconds of one sway, and how far, in radians.
const SWAY: f32 = 2.0;
const SWING: f32 = 0.13;
/// The dark ribs, of the light ones; more where both have one colour.
const DARK: f32 = 0.7;
const DARKER: f32 = 0.42;
/// How much a fan darkens what it lies on, one key around it.
const SHADOW: f32 = 0.35;
/// With less room than this a fan has one paper and no rim: small ones are told apart by their colour.
const CROWDED: f32 = 0.6;
/// More than this many presses at once drop the oldest.
const MAX_FANS: usize = 24;

pub(crate) struct PaperFan {
    colors: Vec<Rgb>,
    speed: f32,
    /// Key units.
    size: f32,
    /// Radians.
    opening: f32,
    ribs: f32,
    /// Seconds of scene time.
    fold: f32,
    fans: Touches,
}

impl PaperFan {
    pub(crate) fn new(p: Params) -> Self {
        Self {
            size: p.dials.get(&set::SIZE),
            opening: p.dials.get(&set::OPENING).to_radians(),
            ribs: p.dials.get(&set::RIBS),
            fold: p.dials.get(&set::FOLD) * p.speed,
            colors: p.colors,
            speed: p.speed,
            fans: Touches::new(MAX_FANS),
        }
    }

    /// How far a fan is open, `0.0..=1.0`, and whether it is folding. `None` when it is gone.
    fn unfolded(&self, n: Times, room: f32) -> Option<(f32, bool)> {
        let opens = OPEN.max(SOFT * self.speed);
        let shown = n.held.max(opens + SHOWN * room);
        if n.age <= shown {
            return Some(((n.age / opens).min(1.0), false));
        }
        // Among many it folds sooner, to make room for the next.
        let left = 1.0 - (n.age - shown) / (self.fold * room * room);
        (left > 0.0).then_some((left, true))
    }

    /// The colour of the rib `i`, on a fan of `one` paper or of all.
    fn rib(&self, i: usize, one: Option<u32>) -> Rgb {
        let paper = match self.colors.len() {
            1 => &self.colors[..],
            _ => &self.colors[1..],
        };
        let dark = if paper.len() < 2 || one.is_some() {
            DARKER
        } else {
            DARK
        };
        let color = paper[one.map_or(i, |n| n as usize) % paper.len()];
        dim(color, if i.is_multiple_of(2) { 1.0 } else { dark })
    }
}

/// The part of the opening that shows: the ribs open one after another, each with a snap.
fn snapped(open: f32, ribs: f32) -> f32 {
    let at = open * ribs;
    (at.floor() + smoothstep(0.1, 0.9, at.fract())) / ribs
}

impl Effect for PaperFan {
    /// The first colour is the rim and the key, the others are the paper.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.fans.take(ctx);
        // Longer than any fan lives: which one is gone depends on its room.
        let life = OPEN.max(SOFT * self.speed) + SHOWN + self.fold;
        self.fans
            .retain(ctx.t, self.speed, |n| n.age < n.held + life);
        let rim = self.colors[0];
        for fan in self.fans.iter() {
            let n = fan.times(ctx.t, self.speed);
            let Some((open, folding)) = self.unfolded(n, fan.room) else {
                continue;
            };
            // On the upper rows it opens downwards, so all of it is on the board.
            let up = if fan.pos[1] >= ctx.size[1] / 2.0 - 0.1 {
                1.0
            } else {
                -1.0
            };
            let small = self.size * (0.35 + 0.65 * fan.room);
            let size = small + (self.size - small) * smoothstep(0.25, 0.6, n.held);
            let one = (fan.room < CROWDED).then_some(fan.order);
            let swing = SWING * smoothstep(0.3, 1.0, n.held) * open;
            let sway = swing * (n.age * TAU / SWAY).sin();
            let shown = snapped(open, self.ribs) * self.opening;
            for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
                let (dx, dy) = (x - fan.pos[0], (fan.pos[1] - y) * up);
                let r = dx.hypot(dy);
                if r < 0.1 {
                    // The rivet.
                    let light = if folding { (open * 3.0).min(1.0) } else { 1.0 };
                    over(px, rim, light);
                    continue;
                }
                let from_left = dx.atan2(dy) - sway + self.opening / 2.0;
                // Key units inside the edge.
                let sides = (from_left * r).min((shown - from_left) * r);
                let inside = sides.min(size + 0.15 - r);
                if inside > -0.2 {
                    let rib = (from_left / self.opening * self.ribs).max(0.0) as usize;
                    let edge = match one {
                        Some(_) => 0.0,
                        None => smoothstep(size - 0.95, size - 0.6, r),
                    };
                    let there = (inside / 0.4 + 0.5).min(1.0) * (open * self.ribs).min(1.0);
                    let mut paint = Rgba::opaque(self.rib(rib.min(self.ribs as usize - 1), one));
                    over(&mut paint, rim, edge);
                    over(px, paint.rgb, there);
                } else if px.a > 0 {
                    let near = (1.3 + inside).clamp(0.0, 1.0);
                    px.rgb = dim(px.rgb, 1.0 - SHADOW * near * open);
                }
            }
        }
        self.fans.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::params;

    #[test]
    fn a_fan_opens_stays_and_folds() {
        let fan = PaperFan::new(params(vec![Rgb::WHITE], 1.0));
        let at = |age: f32, held: f32| {
            let gone = (age > held).then_some(age - held);
            fan.unfolded(Times { age, held, gone }, 1.0)
        };
        assert_eq!(at(0.0, 0.0), Some((0.0, false)));
        assert_eq!(at(0.3, 0.05), Some((1.0, false)), "a tap opens it in full");
        assert_eq!(at(3.0, 3.0), Some((1.0, false)));
        let (open, folding) = at(3.25, 3.0).unwrap();
        assert!(folding && (open - 0.5).abs() < 0.01);
        assert_eq!(at(3.6, 3.0), None);
    }

    #[test]
    fn ribs_open_one_after_another() {
        assert_eq!((snapped(0.0, 5.0), snapped(1.0, 5.0)), (0.0, 1.0));
        assert!((snapped(0.2, 5.0) - 0.2).abs() < 0.01);
        // Rests on a rib, then snaps to the next.
        assert!(snapped(0.21, 5.0) - snapped(0.2, 5.0) < 0.004);
        assert!(snapped(0.31, 5.0) - snapped(0.3, 5.0) > 0.01);
    }
}
