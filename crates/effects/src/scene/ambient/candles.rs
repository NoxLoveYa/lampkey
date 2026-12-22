//! A row of candles: each flame flickers by itself, and a draught bends them all.

use led_core::{Direction, Rgb};

use super::super::{
    lights::{Light, glow},
    noise::noise,
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Keys of width per candle.
const SPACING: f32 = 4.8;
/// Where the wick is, in key units above the bottom.
const WICK: f32 = 0.9;

pub(crate) struct Candles {
    colors: Vec<Rgb>,
    speed: f32,
    /// This frame's.
    flames: Vec<Flame>,
}

impl Candles {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            flames: Vec::new(),
        }
    }
}

struct Flame {
    /// Where it stands, and how far its tip is to the side, in key units.
    foot: f32,
    lean: f32,
    tall: f32,
    bright: f32,
}

fn flames(size: [f32; 2], t: f64) -> impl Iterator<Item = Flame> {
    let [w, h] = size;
    let count = (w / SPACING).round().clamp(1.0, 8.0) as usize;
    (0..count).map(move |i| {
        let foot = (i as f32 + 0.5) / count as f32 * w;
        let own = i as f64 * 13.7;
        // The draught travels along the row, so the flames bend one after the other.
        let draught = noise(t * 0.45 - f64::from(foot) / 14.0, 5.0, 0.0) - 0.5;
        let gust = smoothstep(0.18, 0.42, draught.abs()) * draught.signum();
        let quiver = noise(own, t * 2.1, 3.0);
        Flame {
            foot,
            lean: 2.4 * gust + 0.7 * (noise(own, t * 1.1, 0.0) - 0.5),
            tall: ((h - WICK) * (0.78 + 0.4 * quiver - 0.22 * gust.abs())).max(0.5),
            bright: 0.95 + 0.25 * quiver,
        }
    })
}

impl Effect for Candles {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.flames.clear();
        self.flames.extend(flames(ctx.size, time(ctx, self.speed)));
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
