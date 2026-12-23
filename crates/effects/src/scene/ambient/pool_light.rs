//! The moving net of light on a pool floor.

use std::{f32::consts::TAU, time::Duration};

use led_core::{Direction, Rgb, dial::pool_light};

use super::super::{
    laps::turn,
    noise::{hash, noise},
    space::{heading, positions, time},
    tone::{dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// A mesh of the net in key units: wide and low, like the board.
const MESH: [f32; 2] = [4.0, 3.2];
/// How far the knots of a mesh wander, in meshes, and how often a second they come round.
const WANDER: f32 = 0.42;
const RATE: f64 = 0.16;
/// Key units per second the net usually drifts.
const DRIFT: f64 = 0.35;
/// How far from a line, in meshes, its light reaches.
const LINE: f32 = 0.42;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct PoolLight {
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
    /// A mesh in key units, and how far from a line, in meshes, its light reaches.
    mesh: [f32; 2],
    line: f32,
    /// Brightness of the water between the lines.
    floor: f32,
    /// Key units per second the net drifts.
    drift: f64,
    /// A point in every mesh over the board, row by row.
    knots: Vec<[f32; 2]>,
}

impl PoolLight {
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
            mesh: MESH.map(|side| side * dials.part(&pool_light::MESH)),
            line: LINE * dials.part(&pool_light::LINE),
            floor: dials.part(&pool_light::FLOOR),
            drift: DRIFT * f64::from(dials.part(&pool_light::DRIFT)),
            knots: Vec::new(),
        }
    }
}

impl Effect for PoolLight {
    /// Points wander over a grid; the net is where two of them are equally near. The first colour is the
    /// net, the last the water.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        // A net as fast as the fastest speeds would blink, so past 2 the speed counts for a quarter.
        let t = time(ctx, self.speed.min(2.0 + (self.speed - 2.0) * 0.25));
        let head = heading(self.direction);
        let shift = [0, 1].map(|i| -f64::from(head[i]) * self.drift * t / f64::from(self.mesh[i]));
        let base = shift.map(|s| s.floor() as i64);
        let part = [0, 1].map(|i| (shift[i] - shift[i].floor()) as f32);
        // One mesh more on each side than the board shows.
        let [cols, rows] = [0, 1].map(|i| (ctx.size[i] / self.mesh[i]).ceil() as usize + 4);
        self.knots.clear();
        for j in 0..rows {
            for i in 0..cols {
                let (cx, cy) = (i as i64 + base[0], j as i64 + base[1]);
                let sway = |axis: i64| {
                    let rate = RATE * (0.7 + 0.6 * f64::from(hash(cx, cy, axis + 2)));
                    WANDER * (turn(t, rate) + hash(cx, cy, axis) * TAU).sin()
                };
                self.knots
                    .push([i as f32 - 0.5 + sway(0), j as f32 - 0.5 + sway(1)]);
            }
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (u, v) = (x / self.mesh[0] + part[0], y / self.mesh[1] + part[1]);
            let (cu, cv) = (u as usize, v as usize);
            let (mut first, mut second) = (f32::MAX, f32::MAX);
            for row in self.knots.chunks(cols).skip(cv).take(3) {
                for knot in row.iter().skip(cu).take(3) {
                    let d = (u - knot[0]).hypot(v - knot[1]);
                    if d < first {
                        (first, second) = (d, first);
                    } else if d < second {
                        second = d;
                    }
                }
            }
            let line = 1.0 - smoothstep(0.0, self.line, second - first);
            // The waves above focus the light here and there.
            let focus = noise(f64::from(x) * 0.3, f64::from(y) * 0.3, t * 0.5);
            let light = (line * (0.45 + 0.75 * smoothstep(0.25, 0.7, focus))).min(1.0);
            // Only the brightest knots reach the first colour.
            let color = gradient::open(&self.colors, 1.0 - light * light);
            *px = Rgba::opaque(dim(color, self.floor + (1.0 - self.floor) * light));
        }
        Next::At(ctx.t + FRAME)
    }
}
