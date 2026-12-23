//! A round weight on a rod swings from edge to edge: fast and low in the middle, slow and high at the ends.

use std::f32::consts::TAU;

use led_core::{Rgb, dial::pendulum};

use super::super::{
    lights::{Light, cycle, pair},
    space::{distance, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds there and back, and the least it takes in real time: every key it passes lights up twice.
const SWING: f32 = 3.2;
const FASTEST: f32 = 1.0;
/// Seconds the arc behind the weight stays.
const TRAIL: f32 = 0.7;
/// The part of a swing the weight glows before and after it turns.
const TICK: f32 = 0.05;

pub(crate) struct Pendulum {
    colors: Vec<Rgb>,
    speed: f32,
    /// Scene seconds there and back, and that the trail stays.
    swing: f32,
    trail: f32,
    /// Half the width of the weight.
    radius: f32,
    /// The light of the rod.
    rod: f32,
}

/// The arc the weight hangs on: it touches the bottom row in the middle and the top row at both edges.
struct Arc {
    pivot: [f32; 2],
    reach: f32,
    /// The widest angle from straight down.
    most: f32,
}

impl Arc {
    fn new([w, h]: [f32; 2], radius: f32) -> Self {
        let low = h - 0.85 * radius - 0.1;
        let high = (0.75 * radius + 0.1).min(low - 0.6);
        let (side, rise) = ((w / 2.0 - 0.8 * radius).max(0.3), low - high);
        // The circle through the lowest point and both ends.
        let reach = (side * side + rise * rise) / (2.0 * rise);
        Self {
            pivot: [w / 2.0, low - reach],
            reach,
            most: side.atan2(reach - rise),
        }
    }

    fn at(&self, angle: f32) -> [f32; 2] {
        let [x, y] = self.pivot;
        [x + self.reach * angle.sin(), y + self.reach * angle.cos()]
    }

    /// The parts of a swing since the weight at `phase` was last at `angle`.
    fn since(&self, phase: f32, angle: f32) -> f32 {
        let there = (angle / self.most).clamp(-1.0, 1.0).acos() / TAU;
        let ago = |at: f32| (phase - at).rem_euclid(1.0);
        ago(there).min(ago(1.0 - there))
    }
}

impl Pendulum {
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
            swing: (SWING * dials.part(&pendulum::SWING)).max(FASTEST * speed),
            trail: TRAIL * dials.part(&pendulum::TRAIL),
            radius: dials.get(&pendulum::SIZE) / 2.0,
            rod: dials.part(&pendulum::ROD),
        }
    }
}

impl Effect for Pendulum {
    /// The weight in the first colour, the rod in the second, the arc behind it in the second to the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let r = self.radius;
        let arc = Arc::new(ctx.size, r);
        let (_, phase) = cycle(time(ctx, self.speed) / f64::from(self.swing));
        let angle = arc.most * (phase * TAU).cos();
        let weight = arc.at(angle);
        // It turns at 0 and at 0.5.
        let to_turn = 0.25 - ((phase % 0.5) - 0.25).abs();
        let tick = 1.0 - smoothstep(0.0, TICK, to_turn);
        let after = self.colors.get(1..).filter(|c| !c.is_empty());
        let after = after.unwrap_or(&self.colors);
        let first = pair(&self.colors, 0)[0];
        for (px, at) in out.iter_mut().zip(positions(ctx)) {
            let mut light = Light::DARK;
            let (dx, dy) = (at[0] - arc.pivot[0], at[1] - arc.pivot[1]);
            let (here, away) = (dx.atan2(dy), dx.hypot(dy));
            if self.trail > 0.0 {
                let left = 1.0 - arc.since(phase, here) * self.swing / self.trail;
                let beyond = (here.abs() - arc.most).max(0.0) * arc.reach;
                let off = (away - arc.reach).hypot(beyond);
                let band = 1.0 - smoothstep(0.45 * r, 0.95 * r + 0.25, off);
                light.brighten(0.8 * band * left.max(0.0).powf(1.3), || {
                    gradient::open(after, 1.0 - left)
                });
            }
            let aside = here - angle;
            if away < arc.reach && aside.cos() > 0.0 {
                let line = 1.0 - smoothstep(0.35, 0.75, (away * aside.sin()).abs());
                light.brighten(self.rod * line, || gradient::open(after, 0.0));
            }
            let far = distance(at, weight);
            let cover = 1.0 - smoothstep(r - 0.15, r + 0.5, far);
            // It lies in front, also where the fresh trail is as bright.
            if cover > light.level * 0.6 {
                let level = cover.max(light.level);
                light = Light::DARK;
                light.brighten(level, || {
                    // A ball: a shine at the upper left, a rim in the second colour.
                    let spot = [weight[0] - 0.35 * r, weight[1] - 0.4 * r];
                    let shine = 1.0 - smoothstep(0.1, 1.3, distance(at, spot) / r);
                    let rim = 0.6 * smoothstep(0.35, 1.05, far / r) * (1.0 - 0.5 * tick);
                    let color = gradient::open(&[first, gradient::open(after, 0.0)], rim);
                    dim(color, (0.8 + 0.12 * shine + 0.2 * tick).min(1.0))
                });
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weight_goes_from_edge_to_edge_and_touches_the_bottom() {
        for size in [[15.0, 5.0], [21.0, 6.0], [4.0, 5.0], [1.0, 1.0], [0.0, 0.0]] {
            for radius in [0.75, 1.25, 2.0] {
                let arc = Arc::new(size, radius);
                let (left, low, right) = (arc.at(-arc.most), arc.at(0.0), arc.at(arc.most));
                let what = format!("{size:?}, {radius}");
                assert!(
                    (low[1] - (size[1] - 0.85 * radius - 0.1)).abs() < 1e-3,
                    "{what}"
                );
                assert!((left[1] - right[1]).abs() < 1e-3, "{what}");
                assert!(left[1] < low[1] - 0.5, "{what}");
                let side = (size[0] / 2.0 - 0.8 * radius).max(0.3);
                assert!((right[0] - size[0] / 2.0 - side).abs() < 1e-3, "{what}");
            }
        }
    }

    #[test]
    fn the_trail_is_as_old_as_the_time_since_the_weight_was_there() {
        let arc = Arc::new([15.0, 5.0], 1.25);
        for i in 0..100 {
            let phase = i as f32 / 100.0;
            for ago in [0.1, 0.2] {
                let then = arc.most * ((phase - ago) * TAU).cos();
                // It may have passed there again since.
                assert!(arc.since(phase, then) <= ago + 1e-3, "{phase}, {ago}");
            }
        }
        // In the middle on its way back: a quarter ago at the end, half a swing ago here.
        assert!((arc.since(0.25, arc.most) - 0.25).abs() < 1e-3);
        assert!((arc.since(0.2499, 0.0) - 0.4999).abs() < 1e-3);
    }
}
