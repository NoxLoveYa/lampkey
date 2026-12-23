//! A lighthouse in space: beams sweep around a small beating core.

use std::f32::consts::{FRAC_PI_2, TAU};

use led_core::{Rgb, dial::pulsar};

use super::super::{
    lights::{Light, cycle, glow},
    space::{positions, time},
    tone::gradient,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds for one turn of the beams at speed 1.0.
const TURN: f64 = 5.2;
/// Half the beam's width in key units at the core, and how much it opens per key of distance.
const WIDTH: f32 = 0.85;
const OPEN: f32 = 0.1;
/// How far behind the beam its afterglow reaches, in radians.
const AFTERGLOW: f32 = 1.15;

pub(crate) struct Pulsar {
    colors: Vec<Rgb>,
    speed: f32,
    beams: f32,
    /// Half a beam's width in key units.
    width: f32,
    /// Radians.
    after: f32,
    /// Of the usual.
    core: f32,
}

impl Pulsar {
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
            beams: dials.get(&pulsar::BEAMS),
            width: WIDTH * dials.part(&pulsar::WIDTH),
            after: AFTERGLOW * dials.part(&pulsar::AFTER),
            core: dials.part(&pulsar::CORE),
        }
    }
}

impl Effect for Pulsar {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let turned = cycle(t / TURN).1 * TAU;
        let (mx, my) = (ctx.size[0] / 2.0, ctx.size[1] / 2.0);
        // The core beats as a beam points along the board.
        let beat = 0.5 + 0.5 * (self.beams * turned).cos();
        // Radians from one beam to the next.
        let apart = TAU / self.beams;
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (dx, dy) = (x - mx, y - my);
            let r = dx.hypot(dy);
            let fall = 1.0 - 0.45 * (r / mx.max(1.0)).min(1.0);
            let mut light = Light::DARK;
            // Radians since the last beam passed here.
            let since = (turned - dy.atan2(dx)).rem_euclid(apart);
            let beside = r * since.min(apart - since).min(FRAC_PI_2).sin();
            let beam = glow(beside, self.width + OPEN * r) * fall;
            light.brighten(beam, || gradient::open(&self.colors, 0.6 * (1.0 - beam)));
            let after = (1.0 - since / self.after.max(1e-3)).max(0.0);
            // The last colour is reached while the afterglow can still be seen.
            light.brighten(after * after * 0.6 * fall, || {
                gradient::open(&self.colors, 1.0 - 0.6 * ((after - 0.7) / 0.3).max(0.0))
            });
            let core = glow(r, ((1.5 + 0.5 * beat) * self.core).max(1e-3));
            light.brighten(core, || gradient::open(&self.colors, 0.6 * (1.0 - core)));
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}
