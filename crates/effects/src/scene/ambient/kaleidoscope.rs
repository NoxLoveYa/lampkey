//! Mirrored shapes that fold in and out from the middle.

use std::{f32::consts::TAU, time::Duration};

use led_core::{Direction, Rgb};

use super::super::{
    amb_b_shared::turn,
    space::{positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Rgba};

/// Mirrors around the middle.
const MIRRORS: f32 = 6.0;
/// The board is low: a key of height counts this much, so whole shapes fit.
const SQUASH: f32 = 1.6;
const FRAME: Duration = Duration::from_millis(20);

pub(crate) struct Kaleidoscope {
    colors: Vec<Rgb>,
    speed: f32,
}

impl Kaleidoscope {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
    }
}

impl Effect for Kaleidoscope {
    /// Every key is folded into one wedge, and the shapes in that wedge move.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let wedge = TAU / MIRRORS;
        let spin = 0.5 * turn(t, 0.04).sin();
        // Breathes in and out, never evenly.
        let zoom = 1.0 + 0.28 * turn(t, 0.07).sin() + 0.12 * turn(t, 0.113).sin();
        let (a, b, c) = (turn(t, 0.11), turn(t, 0.083), turn(t, 0.057));
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (dx, dy) = (x - w * 0.5, (y - h * 0.5) * SQUASH);
            let r = dx.hypot(dy) * zoom;
            let angle = (dy.atan2(dx) + spin).rem_euclid(wedge);
            let angle = angle.min(wedge - angle);
            let (sin, cos) = angle.sin_cos();
            let (u, v) = (r * cos, r * sin);
            let shape = (u * 1.05 - a).sin() + (v * 1.7 + b).sin() + ((u - v) * 0.7 + c).cos();
            let level = smoothstep(0.05, 1.3, shape.abs());
            // The two sides of a fold get different colours.
            let hue = r * 0.07 - (t * 0.06).rem_euclid(1.0) as f32 + 0.25 * shape.signum();
            *px = Rgba::opaque(dim(gradient::looped(&self.colors, hue), level * level));
        }
        Next::At(ctx.t + FRAME)
    }
}
