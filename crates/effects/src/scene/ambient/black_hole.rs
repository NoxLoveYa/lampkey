//! A black hole: a bright leaning ring around nothing, and light that spirals into it.

use std::f32::consts::TAU;

use led_core::{Rgb, dial::black_hole};

use super::super::{
    lights::{Light, cycle, glow},
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds a piece of light takes from the edge to the ring at speed 1.0, and the most that are on their way.
const INFALL: f64 = 6.0;
const PIECES: usize = black_hole::FALLING.max as usize;
/// Half the ring's width, of its radius.
const WIDTH: f32 = 0.48;
/// Points of its path that are drawn for each piece, and the part of its life between two.
const TRAIL: usize = 9;
const TRAIL_STEP: f32 = 0.022;
/// Seconds the bright side of the ring takes around it.
const ORBIT: f64 = 3.8;

pub(crate) struct BlackHole {
    colors: Vec<Rgb>,
    speed: f32,
    /// Of the usual.
    ring: f32,
    lean: f32,
    /// Half the ring's width, of its radius.
    width: f32,
    pieces: usize,
}

impl BlackHole {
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
            ring: dials.part(&black_hole::RING),
            lean: dials.part(&black_hole::LEAN),
            width: WIDTH * dials.part(&black_hole::WIDTH),
            pieces: dials.get(&black_hole::FALLING) as usize,
        }
    }
}

/// The `pieces` of light on their way in: `x`, `y` in the ring's frame, and how bright. The rest are dark.
fn infall(t: f64, pieces: usize) -> [[f32; 3]; PIECES * TRAIL] {
    let mut points = [[0.0; 3]; PIECES * TRAIL];
    for (i, point) in points.iter_mut().take(pieces * TRAIL).enumerate() {
        let (piece, back) = (i / TRAIL, (i % TRAIL) as f32);
        let (n, age) = cycle(t / INFALL - piece as f64 / pieces as f64);
        let p = age - back * TRAIL_STEP;
        if p < 0.0 {
            continue;
        }
        // Slow far out, then faster and faster around.
        let r = 1.0 + 1.9 * (1.0 - p * p);
        // The golden ratio spreads the starts, so no two pieces pass the same keys right after another.
        let start = ((n * pieces as i64 + piece as i64) as f64 * 0.618_034).fract() as f32 * TAU;
        let angle = start + 1.5 * p + 3.2 * p * p * p;
        // The ring swallows it.
        let shown = smoothstep(0.0, 0.25, age) * (1.0 - smoothstep(0.75, 1.0, p));
        let level = shown * (1.0 - back / TRAIL as f32);
        *point = [r * angle.cos(), r * angle.sin(), level];
    }
    points
}

impl Effect for BlackHole {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let (mx, my) = (ctx.size[0].max(1.0) / 2.0, ctx.size[1].max(1.0) / 2.0);
        let (sin, cos) = (self.lean * (-0.2 + 0.16 * (t * 0.37).sin() as f32)).sin_cos();
        let orbit = cycle(t / ORBIT).1 * TAU;
        // In the ring's own frame the ring is the circle of radius 1.
        let (long, short) = (mx * 0.48 * self.ring, my * 0.66 * self.ring);
        let points = infall(t, self.pieces);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (dx, dy) = (x - mx, y - my);
            let (u, v) = ((dx * cos + dy * sin) / long, (dy * cos - dx * sin) / short);
            let r = u.hypot(v);
            let mut light = Light::DARK;
            // One side of the ring is brighter, and that side goes around.
            let side = 0.5 + 0.5 * (v.atan2(u) - orbit).cos();
            let ring = glow(r - 1.05, self.width) * (0.3 + 0.7 * side);
            light.brighten(ring, || gradient::open(&self.colors, 0.75 * (1.0 - ring)));
            if r > 1.0 {
                for &[tx, ty, level] in &points[..self.pieces * TRAIL] {
                    let d = (u - tx).hypot((v - ty) * 0.8);
                    light.brighten(level * glow(d, 0.42), || {
                        gradient::open(&self.colors, 0.25 + (r - 1.0) * 0.6)
                    });
                }
            }
            *px = light.opaque();
        }
        next_frame(ctx.t)
    }
}
