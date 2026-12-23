//! Slow clouds of colour drifting over black.

use std::time::Duration;

use led_core::{Direction, Rgb, dial::nebula};

use super::super::{
    noise::{fbm, noise},
    space::{heading, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Key units per noise cell: a cloud is about this wide.
const CLOUD: f64 = 4.0;
/// Key units per second the clouds drift, and noise cells per second they change shape, at speed 1.0.
const DRIFT: f64 = 0.6;
const CHURN: f64 = 0.15;
/// Slow motion: 30 frames a second are enough.
const FRAME: Duration = Duration::from_millis(33);

pub(crate) struct Nebula {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    /// Key units.
    cloud: f64,
    /// Added to the density a cloud begins at: less of it shows.
    thin: f32,
    /// Per second.
    drift: f64,
    churn: f64,
}

impl Nebula {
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
            cloud: CLOUD * f64::from(dials.part(&nebula::SIZE)),
            thin: (0.5 - dials.part(&nebula::COVER)) * 0.5,
            drift: DRIFT * f64::from(dials.part(&nebula::DRIFT)),
            churn: CHURN * f64::from(dials.part(&nebula::CHURN)),
        }
    }
}

impl Effect for Nebula {
    /// Two noise fields over the drifting board: one is the density (stretched so the gaps are true black),
    /// the other picks the colour, so neighbouring clouds differ and every listed colour shows up.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [hx, hy] = heading(self.direction);
        let (drift_x, drift_y) = (
            f64::from(hx) * self.drift * t,
            f64::from(hy) * self.drift * t,
        );
        let churn = t * self.churn;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let u = (f64::from(x) - drift_x) / self.cloud;
            // Squeezed vertically: a board is wide and low, round clouds would be cut off.
            let v = (f64::from(y) - drift_y) / self.cloud * 1.8;
            let density = smoothstep(0.34 + self.thin, 0.66 + self.thin, fbm(u, v, churn, 2));
            let hue = noise(u * 0.6 + 31.7, v * 0.6 + 11.3, churn * 0.7);
            let color = gradient::looped(&self.colors, hue * 2.2 + (t * 0.02 % 1.0) as f32);
            // Squared: LEDs show dark tones coarsely and bright, so the thin edges stay thin.
            *px = Rgba::opaque(dim(color, density * density));
        }
        Next::At(ctx.t + FRAME)
    }
}
