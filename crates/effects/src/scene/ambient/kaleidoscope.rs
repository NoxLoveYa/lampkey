//! Mirrored shapes that fold in and out from the middle.

use std::{f32::consts::TAU, time::Duration};

use led_core::{Rgb, dial::kaleidoscope};

use super::super::{
    laps::turn,
    space::{positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// The board is low: a key of height counts this much, so whole shapes fit.
const SQUASH: f32 = 1.6;
const FRAME: Duration = Duration::from_millis(20);

pub(crate) struct Kaleidoscope {
    colors: Vec<Rgb>,
    speed: f32,
    /// Mirrors around the middle.
    mirrors: f32,
    /// How large the shapes are, how far they breathe and how much dark is between them, of the usual.
    size: f32,
    breathe: f32,
    dark: f32,
}

impl Kaleidoscope {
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
            mirrors: dials.get(&kaleidoscope::MIRRORS),
            size: dials.part(&kaleidoscope::SIZE),
            breathe: dials.part(&kaleidoscope::BREATHE),
            dark: dials.part(&kaleidoscope::DARK),
        }
    }
}

/// The colour at `lap` of the way through the list. It rests on each colour and crosses quickly to the next, so a
/// shape has one colour and not a blend.
fn settled(colors: &[Rgb], lap: f32) -> Rgb {
    let n = colors.len().max(1) as f32;
    let place = lap * n;
    let from = place.floor();
    gradient::looped(colors, (from + smoothstep(0.3, 0.7, place - from)) / n)
}

impl Effect for Kaleidoscope {
    /// Every key is folded into one wedge, and the shapes in that wedge move.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let wedge = TAU / self.mirrors;
        let spin = 0.5 * turn(t, 0.04).sin();
        // Breathes in and out, never evenly.
        let breath = 0.2 * turn(t, 0.07).sin() + 0.08 * turn(t, 0.113).sin();
        let zoom = (1.0 + breath * self.breathe) / self.size;
        let (a, b, c) = (turn(t, 0.11), turn(t, 0.083), turn(t, 0.057));
        let lap = (t * 0.035).rem_euclid(1.0) as f32;
        let next = 1.0 / self.colors.len().max(1) as f32;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (dx, dy) = (x - w * 0.5, (y - h * 0.5) * SQUASH);
            let r = dx.hypot(dy) * zoom;
            let angle = (dy.atan2(dx) + spin).rem_euclid(wedge);
            let angle = angle.min(wedge - angle);
            let (sin, cos) = angle.sin_cos();
            let (u, v) = (r * cos, r * sin);
            // The first wave leads, so on the way out there is always a dark line between two shapes.
            let shape =
                (u * 0.9 - a).sin() + 0.6 * (v * 1.2 + b).sin() + 0.25 * ((u - v) * 0.55 + c).cos();
            let level = smoothstep(0.15 * self.dark, 0.7 * self.dark, shape.abs());
            // The two sides of a fold get neighbouring colours.
            let side = if shape > 0.0 { 0.0 } else { next };
            let color = settled(&self.colors, side - lap + r * 0.03);
            *px = Rgba::opaque(dim(color, level));
        }
        Next::At(ctx.t + FRAME)
    }
}
