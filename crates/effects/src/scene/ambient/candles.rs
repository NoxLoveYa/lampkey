//! A row of candles: each flame flickers by itself, and a draught bends them all.

use led_core::{Rgb, dial::candles};

use super::super::{
    lights::{Light, glow},
    noise::noise,
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Keys of width per candle.
const SPACING: f32 = 4.8;
/// Where the wick is, in key units above the bottom.
const WICK: f32 = 0.9;

pub(crate) struct Candles {
    colors: Vec<Rgb>,
    speed: f32,
    row: Row,
    /// This frame's.
    flames: Vec<Flame>,
}

impl Candles {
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
            row: Row {
                many: dials.part(&candles::COUNT),
                height: 0.78 * dials.part(&candles::HEIGHT),
                flicker: dials.part(&candles::FLICKER),
                draught: 2.4 * dials.part(&candles::DRAUGHT),
            },
            flames: Vec::new(),
        }
    }
}

/// What the settings change.
#[derive(Clone, Copy)]
struct Row {
    /// Of the usual.
    many: f32,
    flicker: f32,
    /// A flame's height, of the board above the wick.
    height: f32,
    /// Key units a gust bends a flame.
    draught: f32,
}

struct Flame {
    /// Where it stands, and how far its tip is to the side, in key units.
    foot: f32,
    lean: f32,
    tall: f32,
    bright: f32,
}

fn flames(size: [f32; 2], t: f64, row: Row) -> impl Iterator<Item = Flame> {
    let [w, h] = size;
    let most = 8.0 * row.many.max(1.0);
    let count = (w / SPACING * row.many).round().clamp(1.0, most) as usize;
    (0..count).map(move |i| {
        let foot = (i as f32 + 0.5) / count as f32 * w;
        let own = i as f64 * 13.7;
        // The draught travels along the row, so the flames bend one after the other.
        let draught = noise(t * 0.45 - f64::from(foot) / 14.0, 5.0, 0.0) - 0.5;
        let gust = smoothstep(0.18, 0.42, draught.abs()) * draught.signum();
        // Calm is halfway.
        let quiver = 0.5 * (1.0 - row.flicker) + row.flicker * noise(own, t * 2.1, 3.0);
        Flame {
            foot,
            lean: row.draught * gust + 0.7 * (noise(own, t * 1.1, 0.0) - 0.5),
            tall: ((h - WICK) * (row.height + 0.4 * quiver - 0.22 * gust.abs())).max(0.5),
            bright: 0.95 + 0.25 * quiver,
        }
    })
}

impl Effect for Candles {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.flames.clear();
        self.flames
            .extend(flames(ctx.size, time(ctx, self.speed), self.row));
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let up = ctx.size[1] - y;
            let mut light = Light::DARK;
            for flame in &self.flames {
                // 0 at the wick, 1 at the tip.
                let s = (up - WICK) / flame.tall;
                if up < WICK {
                    // The wax under the flame, lit from above.
                    let wax = glow(x - flame.foot, 1.6) * 0.3 * flame.bright;
                    light.brighten(wax, || gradient::open(&self.colors, 0.9));
                } else if s < 1.25 {
                    let aside = x - flame.foot - flame.lean * s * s;
                    // A drop: widest low down, pointed at the top.
                    let width = 1.75 * (1.0 - 0.5 * s);
                    let level = glow(aside, width) * (1.0 - smoothstep(0.75, 1.25, s));
                    light.brighten(level * flame.bright, || {
                        gradient::open(&self.colors, s * 0.7 + aside.abs() * 0.4)
                    });
                }
            }
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}
