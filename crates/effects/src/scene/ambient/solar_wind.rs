//! A sun at one edge of the board, and soft gusts of light that stream off it.

use std::time::Duration;

use led_core::{Direction, Rgb, dial::solar_wind};

use super::super::{
    lights::Light,
    noise::noise,
    space::{heading, positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Key units per second the wind blows at speed 1.0, and the length of a gust.
const WIND: f64 = 3.2;
const GUST: f64 = 3.6;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct SolarWind {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    /// Key units.
    sun: f32,
    gust: f64,
    /// Key units per second.
    wind: f64,
    /// How much of the light is gone between two gusts, of the usual.
    dark: f32,
}

impl SolarWind {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        let gust = dials.part(&solar_wind::GUST);
        Self {
            colors,
            speed,
            direction,
            sun: dials.get(&solar_wind::SUN),
            gust: GUST * f64::from(gust),
            // Short gusts in a fast wind would strobe: it blows slower.
            wind: WIND * f64::from((gust * 4.0 / speed).min(1.0)),
            dark: dials.part(&solar_wind::DARK),
        }
    }
}

impl Effect for SolarWind {
    /// The sun sits at the edge the wind comes from.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let [hx, hy] = heading(self.direction);
        let sun = [w * 0.5 * (1.0 - hx), h * 0.5 * (1.0 - hy)];
        let reach = ((w * hx).abs() + (h * hy).abs()).max(self.sun * 2.0);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (dx, dy) = (x - sun[0], y - sun[1]);
            let r = dx.hypot(dy);
            // Sideways of the wind; the streams fan out, so far away they are wider.
            let side = f64::from((dx * hy + dy * hx) / (0.8 + 0.09 * r));
            let mut light = Light::DARK;
            if self.sun > 0.0 {
                let surface = self.sun * (0.82 + 0.36 * noise(side * 0.9, 3.0, t * 0.8));
                light.brighten(1.0 - smoothstep(surface - 1.1, surface + 0.5, r), || {
                    gradient::open(&self.colors, 0.1 + 0.25 * (r / self.sun).powi(2))
                });
            }
            let along = (f64::from(r) - self.wind * t) / self.gust;
            let bend = 0.7 * f64::from(noise(along * 0.6, 9.0, t * 0.2));
            let gust = smoothstep(0.36, 0.7, noise(side * 0.62 + bend, along, t * 0.12));
            let gust = (1.0 - self.dark) + self.dark * gust;
            let far = ((r - self.sun) / (reach - self.sun)).clamp(0.0, 1.0);
            light.brighten(gust * (1.0 - 0.45 * far), || {
                gradient::open(&self.colors, 0.3 + 0.75 * far)
            });
            *px = light.opaque();
        }
        Next::At(ctx.t + FRAME)
    }
}
