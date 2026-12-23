//! Thick slime hangs from the top, stretches, drops and pools.

use led_core::{Rgb, dial::dripping_goo};

use super::super::{
    laps::mix,
    lights::cycle,
    noise::{hash, noise},
    space::{positions, time},
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Key units of ceiling per drip.
const LANE: f32 = 2.5;
/// Shortest and longest time from drop to drop at one place, seconds.
const PERIOD: [f32; 2] = [6.6, 9.0];
/// Radius of a drop, smallest and largest.
const DROP: [f32; 2] = [0.75, 1.25];
/// Seconds a bulge gathers, and then stretches until the neck snaps.
const GATHER: f32 = 1.4;
const STRETCH: f32 = 3.2;
/// Key units per second squared: heavy, but through thick air.
const GRAVITY: f32 = 13.0;
/// Mean thickness of the slime on the ceiling, as a part of the board's height, and of the pool, in rows.
const CEILING: f32 = 0.2;
const POOL: f32 = 0.72;
/// How far the ceiling sags and rises, in rows.
const SAG: f32 = 1.8;
/// Brightness of slime that hangs still.
const BODY: f32 = 0.68;
/// How far two bodies of slime reach for each other, in key units.
const BLEND: f32 = 0.7;

pub(crate) struct DrippingGoo {
    colors: Vec<Rgb>,
    speed: f32,
    /// How many drips, of the usual, and the radius of a drop.
    count: f32,
    drop: [f32; 2],
    /// Seconds a drop stretches until the neck snaps.
    stretch: f32,
    /// How thick the slime on the ceiling is, and the pool, of the usual.
    top: f32,
    pool: f32,
    drips: Vec<Drip>,
}

/// What all drips of a board share.
struct Slime {
    /// Rows of the board, and rows down to the middle of the slime on the ceiling.
    h: f32,
    ceiling: f32,
    /// Seconds a drop stretches.
    stretch: f32,
    /// Rows of the pool.
    pool: f32,
}

/// One drip this frame. A part that is not there has radius or height 0.
#[derive(Debug, Clone, Copy, Default)]
struct Drip {
    x: f32,
    /// What hangs on the ceiling: how far down it comes, the radius of its neck and of its round end.
    tip: f32,
    neck: f32,
    head: f32,
    /// The drop in the air: its middle, its radius, and how much the fall has stretched it.
    fall: f32,
    drop: f32,
    long: f32,
    /// The splash in the pool: its height, its width and its light.
    heap: f32,
    wide: f32,
    glow: f32,
}

impl DrippingGoo {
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
            count: dials.part(&dripping_goo::DRIPS),
            drop: DROP.map(|r| r * dials.part(&dripping_goo::SIZE)),
            stretch: STRETCH * dials.part(&dripping_goo::STRETCH),
            top: dials.part(&dripping_goo::TOP),
            pool: dials.part(&dripping_goo::POOL),
            drips: Vec::new(),
        }
    }
}

/// Two bodies of slime, as distances to their surface, made one with a soft joint.
fn join(a: f32, b: f32) -> f32 {
    let k = (BLEND - (a - b).abs()).max(0.0) / BLEND;
    a.min(b) - k * k * BLEND * 0.25
}

/// The drip that started `s` seconds ago at `x`.
fn drip(x: f32, radius: f32, s: f32, slime: &Slime) -> Drip {
    let &Slime {
        h,
        ceiling,
        stretch: seconds,
        pool,
    } = slime;
    let mut drip = Drip {
        x,
        ..Drip::default()
    };
    let start = ceiling * 0.6;
    // The neck snaps when the drop has come this far.
    let low = h * 0.54;
    let snap = GATHER + seconds;
    if s < snap {
        let gather = smoothstep(0.0, GATHER, s);
        let stretch = ((s - GATHER) / seconds).clamp(0.0, 1.0);
        // Slow at first, then its own weight wins.
        let way = 0.55 * stretch + 0.45 * stretch.powi(4);
        drip.tip = start * gather + (low - start) * way;
        drip.head = radius * (0.35 + 0.65 * gather);
        drip.neck = radius * gather * (1.0 - 0.5 * way);
        return drip;
    }
    let s = s - snap;
    // What is left of the neck springs back and wobbles.
    let back = (-s * 2.4).exp();
    let rest = start * 0.6 * (-s * 0.8).exp();
    drip.tip = rest + (low - radius - rest).max(0.0) * back * (s * 9.0).cos().abs();
    drip.neck = radius * 0.45 * back.sqrt();
    drip.head = drip.neck;
    let ground = (h - pool).max(low);
    let v0 = 2.3 * (low - start) / seconds;
    let hit = ((v0 * v0 + 2.0 * GRAVITY * (ground - low)).sqrt() - v0) / GRAVITY;
    if s < hit {
        drip.fall = low + v0 * s + 0.5 * GRAVITY * s * s;
        drip.drop = radius;
        drip.long = 1.0 + 0.5 * s / hit;
        return drip;
    }
    let s = s - hit;
    // The pool jumps up, then the heap flows apart.
    let rise = smoothstep(-0.05, 0.16, s);
    drip.heap = radius * 1.5 * rise * (-s / 0.9).exp();
    drip.wide = radius * (0.9 + 1.7 * s.sqrt());
    drip.glow = rise * (-s / 0.55).exp();
    drip
}

impl Effect for DrippingGoo {
    /// The body is the last colour; the drops, where the slime is thick and taut, shine in the first.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let slime = Slime {
            h,
            ceiling: h * CEILING * self.top,
            stretch: self.stretch,
            pool: POOL * self.pool,
        };
        let ceiling = slime.ceiling;
        // Without a pool there is nothing that could swell.
        let swell = 0.35 * self.pool.min(1.0);
        let lanes = (w / LANE * self.count).round().max(1.0) as i64;
        self.drips.clear();
        for lane in 0..lanes {
            // A longer stretch takes its time, or the next drip would cut the drop off.
            let period = mix(PERIOD, hash(lane, 1, 7)) + (self.stretch - STRETCH);
            // Neighbours are never in step.
            let offset = lane as f32 * 0.382 + 0.2 * hash(lane, 2, 7);
            let (n, f) = cycle(t / f64::from(period) + f64::from(offset));
            let x = (lane as f32 + 0.25 + 0.5 * hash(lane, n, 3)) * w / lanes as f32;
            let radius = mix(self.drop, hash(lane, n, 4));
            self.drips.push(drip(x, radius, f * period, &slime));
        }
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let sag = noise(f64::from(x) * 0.4, 2.0, t * 0.11) - 0.45;
            let mut goo = y - ceiling - sag * (SAG * self.top);
            let mut pool = slime.pool + swell * (noise(f64::from(x) * 0.4, 9.0, t * 0.3) - 0.5);
            // A wet shine creeps down through the slime.
            let wet = noise(f64::from(x) * 0.5, f64::from(y) * 0.7 - t * 0.35, t * 0.1);
            let mut light = 0.35 * smoothstep(0.45, 0.8, wet);
            for d in &self.drips {
                let dx = x - d.x;
                if d.head > 0.0 {
                    let middle = d.tip - d.head * 0.4;
                    let head = dx.hypot(y - middle) - d.head;
                    let neck = dx.hypot((y - middle).max(0.0)) - d.neck;
                    goo = join(goo, join(neck, head));
                    let hangs = smoothstep(ceiling * 0.5, h * 0.5, d.tip);
                    light = light.max(hangs * (1.0 - smoothstep(-0.9, 0.35, head)));
                }
                if d.drop > 0.0 {
                    let drop = (dx * d.long.sqrt()).hypot((y - d.fall) / d.long) - d.drop;
                    goo = join(goo, drop);
                    light = light.max(1.0 - smoothstep(-0.7, 0.35, drop));
                }
                if d.heap > 0.0 {
                    let near = (-(dx / d.wide).powi(2)).exp();
                    pool += d.heap * near;
                    light = light.max(d.glow * near * smoothstep(h - 2.6, h - 0.5, y));
                }
            }
            let goo = join(goo, (h - pool) - y);
            let a = alpha(1.0 - smoothstep(-0.35, 0.4, goo));
            if a > 0 {
                let color = gradient::open(&self.colors, 1.0 - light);
                *px = Rgba::new(dim(color, BODY + (1.0 - BODY) * light), a);
            }
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drip_gathers_stretches_falls_and_pools_once() {
        for part in [dripping_goo::STRETCH.min, 100.0, dripping_goo::STRETCH.max] {
            one_drip(STRETCH * part / 100.0);
        }
    }

    fn one_drip(stretch: f32) {
        let h = 5.0;
        let slime = Slime {
            h,
            ceiling: h * CEILING,
            stretch,
            pool: POOL,
        };
        let at = |s: f32| drip(3.0, 0.9, s, &slime);
        assert!(at(0.5).tip < h * CEILING, "still in the ceiling");
        let snap = GATHER + stretch;
        let (before, after) = (at(snap - 0.01), at(snap + 0.01));
        assert!(
            before.drop == 0.0 && after.drop > 0.0,
            "then the neck snaps"
        );
        assert!((before.tip - after.fall).abs() < 0.2, "at the tip");
        let (mut fell, mut pooled) = (0.0, false);
        let period = PERIOD[0] + stretch - STRETCH;
        for i in 0..(period * 100.0) as i32 {
            let d = at(i as f32 * 0.01);
            assert!(d.drop == 0.0 || !pooled, "one drop");
            if d.drop > 0.0 {
                assert!(d.fall >= fell && d.fall <= h, "only down");
                fell = d.fall;
            }
            pooled |= d.heap > 0.0;
            assert!(d.tip <= h);
        }
        assert!(pooled);
        assert!(at(period).heap < 0.3, "flat again by the next drip");
    }
}
