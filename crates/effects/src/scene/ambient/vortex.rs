//! A whirlpool that winds colours into a spiral, down a dark hole.

use std::f32::consts::TAU;

use led_core::{Direction, Rgb, dial::vortex};

use super::super::{
    laps::turn,
    noise::noise,
    space::{positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// How tightly the arms are wound: turns per e-fold of the radius.
const WIND: f32 = 0.42;
/// Turns per second.
const SPIN: f64 = 0.2;
/// The pool is seen at a slant: a key of height counts this much.
const SLANT: f32 = 1.75;

pub(crate) struct Vortex {
    colors: Vec<Rgb>,
    speed: f32,
    /// 1.0 or -1.0: which way it turns.
    way: f32,
    /// 1.0 or -1.0: whether the colours run into the hole or out of it.
    flow: f32,
    /// Arms of the spiral, and turns they are wound per e-fold of the radius.
    arms: f32,
    wind: f32,
    /// Radius of the hole in key units.
    hole: f32,
}

impl Vortex {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        let way = match direction {
            Direction::Right | Direction::Down => 1.0,
            Direction::Left | Direction::Up => -1.0,
        };
        let flow = match direction {
            Direction::Right | Direction::Left => 1.0,
            Direction::Up | Direction::Down => -1.0,
        };
        Self {
            colors,
            speed,
            way,
            flow,
            arms: dials.get(&vortex::ARMS),
            // More arms take less winding: beyond this the spiral is noise.
            wind: WIND
                * dials
                    .part(&vortex::WIND)
                    .min(3.0 / dials.get(&vortex::ARMS)),
            hole: dials.get(&vortex::HOLE),
        }
    }
}

impl Effect for Vortex {
    /// The arms are lit, the water between them is dark. The colours run along the arms into the hole, out of
    /// it for `Up` and `Down`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        // The hole wanders a little.
        let cx = w * (0.5 + 0.1 * turn(t, 0.031).sin());
        let cy = h * (0.5 + 0.1 * turn(t, 0.047).sin());
        let spin = turn(t, SPIN);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (dx, dy) = ((x - cx) * self.way, (y - cy) * SLANT);
            let r = dx.hypot(dy).max(0.05);
            let depth = (r / self.hole).ln();
            // The same number all along an arm, whatever the radius.
            let wound = dy.atan2(dx) + depth * self.wind * TAU - spin;
            let rough = noise(f64::from(depth) * 1.6 + t * 0.4, 0.0, t * 0.2) - 0.5;
            let arm = 0.5 + 0.5 * (wound * self.arms + rough * 1.2).cos();
            let level = smoothstep(0.25, 0.95, arm)
                * smoothstep(self.hole * 0.35, self.hole * 1.5, r)
                * (1.0 - 0.45 * smoothstep(4.0, 10.0, r));
            let hue = depth * 0.33 + self.flow * (t * 0.12).rem_euclid(1.0) as f32;
            *px = Rgba::opaque(dim(gradient::looped(&self.colors, hue), level));
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use led_core::{Dials, Scene};

    use super::*;
    use crate::testing::{board_60, ms, params, render};

    #[test]
    fn the_winding_is_capped_by_the_arms() {
        let grid = crate::KeyGrid::from_layout(&board_60());
        let frame = |arms: f32, wind: f32| {
            let mut dials = Dials::default();
            dials.set(vortex::ALL, "arms", arms);
            dials.set(vortex::ALL, "wind", wind);
            let mut p = params(Scene::Vortex.default_colors(), 1.0);
            p.dials = dials;
            render(&mut Vortex::new(p), &grid, ms(3000), &[]).0
        };
        for (arms, most) in [(1.0, 220.0), (2.0, 150.0), (3.0, 100.0)] {
            assert_eq!(frame(arms, 220.0), frame(arms, most), "{arms} arms");
            assert_ne!(frame(arms, most), frame(arms, most - 30.0), "{arms} arms");
        }
    }
}
