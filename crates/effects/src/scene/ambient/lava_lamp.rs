//! A lava lamp: fat blobs warm up, rise, melt into each other, cool and sink.

use std::{f64::consts::TAU, time::Duration};

use led_core::{Rgb, dial::lava_lamp};

use super::super::{
    lights::Light,
    noise::hash,
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Keys of width per blob.
const SPACING: f32 = 3.0;
/// Seconds the quickest blob takes up and down again at speed 1.0, and how much longer the laziest does.
const TRIP: f64 = 13.0;
const LAZY: f64 = 8.0;
const FRAME: Duration = Duration::from_millis(33);

pub(crate) struct LavaLamp {
    colors: Vec<Rgb>,
    speed: f32,
    wax: Wax,
    /// This frame's.
    blobs: Vec<Blob>,
}

impl LavaLamp {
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
            wax: Wax {
                many: dials.part(&lava_lamp::BLOBS),
                size: dials.part(&lava_lamp::SIZE),
                lazy: LAZY * f64::from(dials.part(&lava_lamp::LAZY)),
            },
            blobs: Vec::new(),
        }
    }
}

/// What the settings change.
#[derive(Clone, Copy)]
struct Wax {
    /// Of the usual.
    many: f32,
    size: f32,
    /// Seconds the laziest blob takes longer than the quickest.
    lazy: f64,
}

struct Blob {
    pos: [f32; 2],
    radius: f32,
    /// Taller than wide while it moves.
    stretch: f32,
    /// 0 is hot and rising, 1 cooled down and sinking.
    cool: f32,
}

fn blobs(size: [f32; 2], t: f64, wax: Wax) -> impl Iterator<Item = Blob> {
    let [w, h] = size;
    let most = 10.0 * wax.many.max(1.0);
    let count = (w / SPACING * wax.many).round().clamp(1.0, most) as i64;
    (0..count).map(move |i| {
        let trip = TRIP + wax.lazy * f64::from(hash(i, 0, 0));
        let a = (t / trip + i as f64 * 0.381_966) * TAU;
        let (sin, cos) = (a.sin() as f32, a.cos() as f32);
        let wander = (t * 0.21 + f64::from(hash(i, 0, 1)) * TAU).sin() as f32;
        Blob {
            pos: [
                (i as f32 + 0.5) / count as f32 * w + wander * 1.1,
                // It rests at both ends and hurries through the middle.
                h / 2.0 + h * 0.44 * cos * (1.5 - 0.5 * cos * cos),
            ],
            radius: (1.35 + 0.6 * hash(i, 0, 2)) * wax.size,
            stretch: 1.0 + 0.35 * sin.abs(),
            cool: smoothstep(-0.9, 0.9, -sin),
        }
    })
}

impl Effect for LavaLamp {
    /// The blobs' pull adds up, and the wax is where it is strong: two close ones grow a bridge and merge.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.blobs.clear();
        self.blobs
            .extend(blobs(ctx.size, time(ctx, self.speed), self.wax));
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (mut pull, mut cool) = (0.0, 0.0);
            for blob in &self.blobs {
                let dx = (x - blob.pos[0]) * blob.stretch;
                let dy = (y - blob.pos[1]) / blob.stretch;
                let one = blob.radius * blob.radius / (dx * dx + dy * dy).max(0.05);
                // Squared: far blobs count for little, so the gaps stay dark.
                pull += one * one;
                cool += one * one * blob.cool;
            }
            let mut light = Light::DARK;
            let level = smoothstep(0.35, 1.5, pull) * (0.55 + 0.45 * smoothstep(1.0, 5.0, pull));
            light.brighten(level, || gradient::open(&self.colors, cool / pull));
            *px = light.pixel();
        }
        Next::At(ctx.t + FRAME)
    }
}
