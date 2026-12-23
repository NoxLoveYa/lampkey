//! Broad bands of colour on a dark film, that bend and slide.

use std::time::Duration;

use led_core::{Direction, Rgb, dial::oil_slick};

use super::super::{
    noise::noise,
    space::{heading, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Key units from one band to the next: three keys of colour, the rest is dark film.
const WIDTH: f32 = 4.6;
/// Key units per noise cell, along the board and down it, and how far a bend carries a band.
const CELL: [f64; 2] = [7.0, 3.6];
const BEND: f32 = 5.6;
/// Bands per second that slide past a key, and noise cells per second that the bends change.
const SLIDE: f64 = 0.3;
const CHURN: f64 = 0.09;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct OilSlick {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    /// Key units from band to band.
    width: f32,
    /// Key units a bend carries a band.
    bend: f32,
    /// How much of a band is dark film, of the usual.
    dark: f32,
}

impl OilSlick {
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
            width: WIDTH * dials.part(&oil_slick::BANDS),
            bend: BEND * dials.part(&oil_slick::BEND),
            dark: dials.part(&oil_slick::DARK),
        }
    }
}

impl Effect for OilSlick {
    /// Every band is the next colour of the list, with a little of the one after it at its far side. Between two
    /// bands the film is dark, so colours never mix there.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [hx, hy] = heading(self.direction);
        // Always a little across, so on five rows more than one band is seen going up and down too.
        let way = [hx + 0.55 * hy, 0.85 * hy + 0.35 * hx.abs()];
        let n = self.colors.len().max(1) as f32;
        let slide = (t * SLIDE).rem_euclid(f64::from(n)) as f32;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let bent = noise(f64::from(x) / CELL[0], f64::from(y) / CELL[1], t * CHURN) - 0.5;
            let film = (x * way[0] + y * way[1] + bent * self.bend) / self.width - slide;
            let band = film.floor();
            let across = film - band;
            // 0 in the middle of a band, 1 between two.
            let edge = (across - 0.5).abs() * 2.0;
            let gap = smoothstep(1.0 - 0.62 * self.dark, 1.01 - 0.21 * self.dark, edge);
            let shine = 0.62 + 0.38 * smoothstep(0.0, 0.75, across);
            let color = gradient::looped(&self.colors, (band + 0.25 * across) / n);
            *px = Rgba::opaque(dim(color, (1.0 - gap) * shine));
        }
        Next::At(ctx.t + FRAME)
    }
}
