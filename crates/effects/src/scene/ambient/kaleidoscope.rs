//! Mirrored star shapes that fold in and out from the middle.

use std::time::Duration;

use led_core::{Rgb, dial::kaleidoscope};

use super::super::{
    laps::turn,
    space::{positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// The board is low: a key of height counts this much, so whole shapes fit.
const SQUASH: f32 = 1.6;
/// Key units from one shape to the next one around it.
const WIDTH: f32 = 3.4;
/// Shapes a second that grow out of the middle.
const GROW: f64 = 0.14;
/// How far the points of a star fold out, and how far all of it breathes, in shapes.
const FOLD: f32 = 0.48;
const BREATH: f32 = 0.5;
/// Above this speed both reach less far, or a key would flicker.
const FASTEST: f32 = 2.0;
const FRAME: Duration = Duration::from_millis(20);

pub(crate) struct Kaleidoscope {
    colors: Vec<Rgb>,
    speed: f32,
    /// Mirrors around the middle.
    mirrors: f32,
    /// Key units from shape to shape.
    width: f32,
    /// How far the shapes breathe and fold, in shapes.
    breath: f32,
    fold: f32,
    /// How much dark is between them, of the usual.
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
        let calm = (FASTEST / speed).min(1.0);
        Self {
            colors,
            speed,
            mirrors: dials.get(&kaleidoscope::MIRRORS),
            width: WIDTH * dials.part(&kaleidoscope::SIZE),
            breath: BREATH * calm * dials.part(&kaleidoscope::BREATHE),
            fold: FOLD * calm,
            dark: dials.part(&kaleidoscope::DARK),
        }
    }
}

impl Effect for Kaleidoscope {
    /// Every shape is the next colour of the list, with a dark line around it.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let n = self.colors.len().max(1) as f32;
        let spin = 0.5 * turn(t, 0.04).sin();
        // Neither ever repeats evenly.
        let fold = self.fold * (turn(t, 0.071).sin() + 0.35 * turn(t, 0.113).sin());
        let breath = self.breath * (turn(t, 0.06).sin() + 0.4 * turn(t, 0.096).sin());
        let grown = (t * GROW).rem_euclid(f64::from(n)) as f32;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (dx, dy) = (x - w * 0.5, (y - h * 0.5) * SQUASH);
            let r = dx.hypot(dy);
            // The points of the star. There is no room for them in the very middle.
            let point = ((dy.atan2(dx) + spin) * self.mirrors).cos() * smoothstep(0.5, 3.5, r);
            let place = r / self.width + point * fold - breath - grown;
            let shape = place.floor();
            // 0 in the middle of a shape, 1 between two.
            let edge = (place - shape - 0.5).abs() * 2.0;
            let gap = smoothstep(1.0 - 0.5 * self.dark, 1.02 - 0.12 * self.dark, edge);
            *px = Rgba::opaque(dim(gradient::looped(&self.colors, shape / n), 1.0 - gap));
        }
        Next::At(ctx.t + FRAME)
    }
}
