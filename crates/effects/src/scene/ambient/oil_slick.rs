//! Bands of colour on a dark film, that bend and slide.

use std::{f32::consts::TAU, time::Duration};

use led_core::{Direction, Rgb};

use super::super::{
    noise::noise,
    space::{heading, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Key units per noise cell: how large the bends are.
const BEND: f64 = 7.0;
/// Laps through the colours across a bend, and from side to side.
const BANDS: f32 = 2.0;
const TILT: f32 = 0.09;
/// Laps per second that the colours slide, and noise cells per second that the bends change.
const SLIDE: f64 = 0.09;
const CHURN: f64 = 0.1;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct OilSlick {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
}

impl OilSlick {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            direction,
        }
    }
}

impl Effect for OilSlick {
    /// The thickness of the film picks the colour, like contour lines on a map. Every lap has a dark band.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [hx, hy] = heading(self.direction);
        let slide = (t * SLIDE).rem_euclid(1.0) as f32;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (u, v) = (f64::from(x) / BEND, f64::from(y) / BEND * 1.3);
            // Bent twice: the noise is read where another noise points.
            let bend = f64::from(noise(u + 9.0, v, t * CHURN)) * 1.1;
            let film = noise(u + bend, v - bend * 0.6, t * CHURN * 0.7);
            let lap = film * BANDS + (x * hx + y * hy) * -TILT + slide;
            let dark = 0.5 + 0.5 * (lap * TAU).cos();
            let level = 1.0 - 0.97 * smoothstep(0.35, 1.0, dark);
            // Half a colour on, so the dark band falls between two colours and hides none.
            let at = lap + 0.5 / self.colors.len().max(1) as f32;
            *px = Rgba::opaque(dim(gradient::looped(&self.colors, at), level));
        }
        Next::At(ctx.t + FRAME)
    }
}
