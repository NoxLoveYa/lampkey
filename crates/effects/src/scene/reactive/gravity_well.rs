//! Reactive: a pressed key falls in and becomes a black hole. Two broad arms wind into the bright ring around it,
//! and the light of the layers below goes dark. Held, it grows.

use std::f32::consts::{PI, TAU};

use led_core::{Rgb, dial::gravity_well};

use super::super::{
    canvas::Canvas,
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0: the shortest a well stays open, and how long it takes to close.
const OPEN: f32 = 0.55;
const CLOSE: f32 = 0.45;
/// Wider than high, like a disc seen from the side: a board has room to the left and right only.
const TILT: f32 = 1.5;
/// Radians per second, shared by the arms: more of them turn slower, so no key flickers. And how tightly each winds.
const SPIN: f32 = 7.0;
const WIND: f32 = 1.3;
/// Half the width of an arm in key units, and the most of the room between two that it takes.
const ARM: f32 = 0.75;
const SHARE: f32 = 0.27;
/// More than this many wells at once drop the oldest.
const MAX_WELLS: usize = 10;

pub(crate) struct GravityWell {
    colors: Vec<Rgb>,
    speed: f32,
    /// Of the usual.
    size: f32,
    arms: f32,
    wind: f32,
    /// How far the layers below go dark.
    dark: f32,
    wells: Touches,
    canvas: Canvas,
}

impl GravityWell {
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
            size: dials.part(&gravity_well::SIZE),
            arms: dials.get(&gravity_well::ARMS),
            wind: WIND * dials.part(&gravity_well::WIND),
            dark: dials.part(&gravity_well::DARK),
            wells: Touches::new(MAX_WELLS),
            canvas: Canvas::new(),
        }
    }
}

impl Effect for GravityWell {
    /// Hot in the first colour at the rim of the hole, the last where the arms begin.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.wells.take(ctx);
        self.wells
            .retain(ctx.t, self.speed, |n| n.age < n.held.max(OPEN) + CLOSE);
        self.canvas.begin(ctx);
        for well in self.wells.iter() {
            let n = well.times(ctx.t, self.speed);
            let mass = 1.0 - (-n.held / 1.1).exp();
            // In fast typing a well stays small and shuts sooner, or they would fill the board.
            let shut = match n.gone {
                Some(_) => smoothstep(0.0, CLOSE, n.age - n.held.max(OPEN * well.room)),
                None => 0.0,
            };
            let open = (1.0 - (-n.age / 0.07).exp()) * (1.0 - shut);
            let reach = (2.6 + 2.9 * mass) * self.size * well.room * (0.35 + 0.65 * open);
            let hole = 0.4 + 0.75 * mass * open;
            let place = |[x, y]: [f32; 2]| {
                let (dx, dy) = ((x - well.pos[0]) / TILT, y - well.pos[1]);
                (dx.hypot(dy), dy.atan2(dx))
            };
            self.canvas
                .veil(|p| self.dark * open * smoothstep(reach, reach * 0.45, place(p).0));
            // It turns no faster above speed 1.
            let turn = well.random(0) * 6.3 + SPIN * n.age / self.speed.max(1.0);
            self.canvas.paint(|p| {
                let (r, angle) = place(p);
                if r >= reach {
                    return None;
                }
                // An arm moves inward as it turns: that is the pull.
                let phase = self.arms * (angle - self.wind * r.max(0.2).ln()) - turn;
                // How far the middle of the nearest arm is, across it, and from one arm to the next.
                let across = r / (1.0 + self.wind * self.wind).sqrt() / self.arms;
                let off = (phase - (phase / TAU).round() * TAU).abs() * across;
                let half = ARM.min(SHARE * TAU * across).max(0.3);
                let arm = smoothstep(half + 0.35, half - 0.3, off);
                let rim = smoothstep(hole - 0.1, hole + 0.35, r);
                let out = (r - hole) / (reach - hole).max(0.1);
                let glow = smoothstep(1.0, 0.45, out);
                // The arms run into one ring around the hole.
                let ring = 0.8 * smoothstep(hole + 0.95, hole + 0.35, r);
                let level = rim * glow * arm.max(ring) * open;
                // What is dim is also cooler: a pale colour at a low level is grey.
                let hue = out.max(0.0) * 0.8 + 0.45 * (1.0 - level);
                Some((level, gradient::open(&self.colors, hue)))
            });
            // The key flares as it falls in, and once more when the well shuts.
            let flare = (1.0 - n.age / 0.16).max(0.0);
            let last = 0.6 * (PI * shut).sin();
            let hot = flare.max(last);
            let color = gradient::open(&self.colors, 0.5 * (1.0 - hot));
            self.canvas.dot(well.pos, 1.0, hot, color);
        }
        self.canvas.show(out);
        self.wells.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
