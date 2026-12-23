//! A spiral galaxy seen from the side: its arms turn around a bright core.

use std::{f32::consts::TAU, time::Duration};

use led_core::{Rgb, dial::galaxy};

use super::super::{
    lights::{Light, cycle, glow},
    noise::noise,
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds for one turn of the arms at speed 1.0.
const TURN: f64 = 14.0;
/// How tightly the arms wind.
const WIND: f32 = 2.6;
/// Seconds a cloud of stars lives while the inner part overtakes the outer one.
const SHEAR: f64 = 6.0;
const FRAME: Duration = Duration::from_millis(25);

pub(crate) struct Galaxy {
    colors: Vec<Rgb>,
    speed: f32,
    arms: f32,
    wind: f32,
    /// Key units.
    core: f32,
    /// 1.0 turns right, -1.0 left.
    way: f32,
}

impl Galaxy {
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
            arms: dials.get(&galaxy::ARMS),
            wind: WIND * dials.part(&galaxy::WIND),
            core: dials.get(&galaxy::CORE),
            way: 1.0 - 2.0 * dials.get(&galaxy::TURN),
        }
    }
}

impl Effect for Galaxy {
    /// The arms turn as one shape, or they would wind up for ever. The star clouds in them do go faster near
    /// the core: two sets of them, each drawn out for `SHEAR` seconds, take turns.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let turned = cycle(t / TURN).1 * TAU;
        let (mx, my) = (ctx.size[0].max(1.0) / 2.0, ctx.size[1].max(1.0) / 2.0);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            // The disc leans a little: its long axis is not a row of keys.
            let (dx, dy) = (self.way * (x - mx) / mx, (y - my) / my);
            let (u, v) = (dx * 0.98 + dy * 0.1, dy * 0.86 - dx * 0.24);
            let r = u.hypot(v);
            let angle = v.atan2(u);
            let arm =
                0.5 + 0.5 * (self.arms * (angle - turned + self.wind * (r + 0.12).ln())).cos();
            let mut clouds = 0.0;
            for set in 0..2_i64 {
                let (n, age) = cycle(t / SHEAR + set as f64 * 0.5);
                let a = angle - turned - (age - 0.5) * 1.6 / (r + 0.3);
                let seed = (n * 2 + set) as f64 * 7.3;
                let near = noise(
                    f64::from(a.cos() * r * 3.4) + seed,
                    f64::from(a.sin() * r * 3.4),
                    seed,
                );
                clouds += near * (1.0 - (2.0 * age - 1.0).abs());
            }
            let disc = 1.0 - smoothstep(0.7, 1.25, r);
            let arms = smoothstep(0.35, 0.95, arm) * disc * smoothstep(0.15, 0.7, clouds);
            let mut light = Light::DARK;
            light.brighten(arms, || gradient::open(&self.colors, 0.3 + r * 0.8));
            // The core is a ball, not part of the flat disc: round in key units.
            let core = glow((x - mx).hypot(y - my), self.core);
            light.brighten(core, || gradient::open(&self.colors, 0.35 * (1.0 - core)));
            *px = light.opaque();
        }
        Next::At(ctx.t + FRAME)
    }
}
