//! Polished stone: two close tones, a few veins that branch, and a band of light that slides over the top.

use std::time::Duration;

use led_core::{Direction, Rgb, dial::marble};

use super::super::{
    laps::mix,
    lights::cycle,
    noise::{hash, noise},
    space::{heading, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// How steep a vein lies: keys to the left for each key down.
const LEAN: f64 = 1.5;
/// Keys per second that the stone drifts, and changes of a vein's bend per second.
const FLOW: f32 = 0.12;
const BEND: f32 = 0.05;
/// Keys that a vein bends out of its line, all the way from one side to the other.
const BOW: f32 = 3.0;
/// Rows from one branch of a vein to its next, and rows a branch runs down before it thins out.
const BRANCH: f64 = 5.0;
const REACH: f32 = 3.4;
/// Of 1: how many veins branch. Closer together than this, in keys, none does: it would be a net.
const BRANCHING: f32 = 0.45;
const ROOM: f32 = 4.5;
/// The light of the stone away from the band, which adds this much of it. Seconds from one band to the next.
const LIGHT: f32 = 0.88;
const SHINE: f32 = 0.3;
const SWEEP: f64 = 7.0;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct Marble {
    /// Two tones at least.
    stone: Vec<Rgb>,
    vein: Rgb,
    speed: f32,
    direction: Direction,
    veins: f32,
    /// Keys.
    width: f32,
    /// Of the usual.
    flow: f32,
    polish: f32,
}

impl Marble {
    pub(crate) fn new(
        Params {
            mut colors,
            speed,
            direction,
            dials,
        }: Params,
    ) -> Self {
        let first = gradient::open(&colors, 0.0);
        let vein = if colors.len() > 1 {
            colors.pop().unwrap_or(first)
        } else {
            dim(first, 0.2)
        };
        if colors.len() < 2 {
            colors = vec![first, dim(first, 0.75)];
        }
        Self {
            stone: colors,
            vein,
            speed,
            direction,
            veins: dials.get(&marble::VEINS),
            width: dials.get(&marble::WIDTH),
            flow: dials.part(&marble::FLOW),
            polish: dials.part(&marble::POLISH),
        }
    }
}

/// The veins of a stone at one moment.
struct Veins {
    /// Keys from one to the next, along a row.
    space: f32,
    /// Keys.
    width: f32,
    bend: f64,
}

impl Veins {
    /// Where vein `i` runs in row `y`: `x + LEAN * y` of its middle.
    fn line(&self, i: i64, y: f64) -> f64 {
        let place = i as f64 + 0.4 * f64::from(hash(i, 3, 0) - 0.5);
        // Close together they hold a straighter line, or they would read as speckles.
        let bow = BOW * (self.space / 6.0).min(1.0).powi(2);
        let bend = noise(i as f64 * 3.7 + 0.5, y * 0.42, self.bend) - 0.5;
        place * f64::from(self.space) + f64::from(bow * bend)
    }

    /// How much of a key at `x`, `y` is vein, `0.0..=1.0`.
    fn cover(&self, x: f64, y: f64) -> f32 {
        // A clear edge: it does not blur into the stone.
        let ink = |keys: f64, width: f32| {
            let off = keys.abs() as f32;
            1.0 - smoothstep(width * 0.5 - 0.1, width * 0.5 + 0.2, off)
        };
        let along = x + LEAN * y;
        let nearest = (along / f64::from(self.space)).floor() as i64;
        let mut cover = 0.0_f32;
        for i in nearest - 1..=nearest + 2 {
            cover = cover.max(ink(along - self.line(i, y), self.width));
            if self.space > ROOM && hash(i, 9, 0) < BRANCHING {
                // It leaves the vein at `root` and runs down the other way.
                let down = (y - 3.0 * f64::from(hash(i, 11, 0))).rem_euclid(BRANCH);
                let root = y - down;
                let middle = self.line(i, root) - LEAN * root + 1.2 * down;
                let end = 1.0 - smoothstep(REACH - 0.8, REACH, down as f32);
                cover = cover.max(0.9 * end * ink(x - middle, self.width * 0.8));
            }
        }
        cover
    }
}

impl Effect for Marble {
    /// The stone drifts toward `direction`. The last colour is the veins, the others the stone.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let [hx, hy] = heading(self.direction).map(f64::from);
        let gone = t * f64::from(FLOW * self.flow);
        let veins = Veins {
            space: ((w + 0.5 * LEAN as f32 * h) / self.veins).max(0.5),
            width: self.width,
            // Faster than double, a vein would whip.
            bend: t * f64::from(BEND * self.flow.min(2.0)),
        };
        // The band of light starts and ends beyond the corners.
        let band = cycle(t / SWEEP).1 * (w + h + 8.0) - 4.0;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let off = (x + 0.8 * y - band) / 2.2;
            let shine = self.polish * (1.0 - off * off).max(0.0);
            let (x, y) = (f64::from(x) - hx * gone, f64::from(y) - hy * gone);
            let tone = smoothstep(0.25, 0.75, noise(x / 6.5, y / 5.0, t * 0.02));
            let cover = veins.cover(x, y);
            let color = gradient::open(&[gradient::open(&self.stone, tone), self.vein], cover);
            // No brighter than its brightest channel can be, so gold stays gold. White light does the rest.
            let top = f32::from(color.r.max(color.g).max(color.b).max(1));
            let lit = dim(color, (LIGHT * (1.0 + SHINE * shine)).min(255.0 / top));
            let white = mix([0.12, 0.03], cover) * shine;
            *px = Rgba::opaque(gradient::open(&[lit, Rgb::WHITE], white));
        }
        Next::At(ctx.t + FRAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Veins stay thin and apart: with the usual three, stone covers most of the board and every row has a vein.
    #[test]
    fn a_vein_is_a_line_through_every_row() {
        for step in 0..200 {
            let veins = Veins {
                space: 6.25,
                width: 1.0,
                bend: f64::from(step) * 0.37,
            };
            for row in 0..5 {
                let y = f64::from(row) + 0.5;
                let full = (0..150)
                    .filter(|&i| veins.cover(f64::from(i) * 0.1, y) > 0.5)
                    .count();
                assert!((5..75).contains(&full), "row {row}: {full} of 150");
            }
        }
    }
}
