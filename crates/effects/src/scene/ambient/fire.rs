//! A log fire: flames from the bottom row that lick upward, sway together and tear off at the top.

use led_core::{Direction, Rgb};

use super::super::{
    lights::Light,
    noise::noise,
    space::{positions, time},
    tone::{gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Key units per second the flames rise at speed 1.0.
const RISE: f64 = 3.4;
/// Width and length of a tongue in key units.
const TONGUE: [f64; 2] = [1.7, 2.9];

pub(crate) struct Fire {
    colors: Vec<Rgb>,
    speed: f32,
}

impl Fire {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self { colors, speed }
    }
}

impl Effect for Fire {
    /// Noise that rises, cut off by a threshold that grows with the height: what is above it is flame, so the
    /// tongues end in points and their tips tear off by themselves.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let h = ctx.size[1].max(1.0);
        // A fast fire would strobe: its tongues grow longer and the small licks blur instead.
        let fast = self.speed.max(1.0);
        let (length, fine) = (TONGUE[1] * f64::from(fast).sqrt(), 0.5 / fast);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let (x, up) = (f64::from(x), f64::from(h - y));
            let height = (h - y) / h;
            // A draught that climbs through the flames and moves their tips more than their feet.
            let sway = noise(x / 6.0, (up - RISE * 0.8 * t) / 5.0, t * 0.25) - 0.5;
            let u = x + f64::from(sway * 3.2 * height);
            let tongue = noise(u / TONGUE[0], (up - RISE * t) / length, t * 0.35);
            let lick = noise(u / 0.95 + 40.0, (up - RISE * 1.35 * t) / 1.7, t * 0.6);
            // Some places burn high for a while, others low.
            let fuel = noise(x / 3.1 + 80.0, 0.0, t * 0.42);
            // Never quite out at the bottom.
            let bed = 0.3 * (1.0 - height * 3.0).max(0.0);
            let heat =
                0.6 + bed + 0.75 * (fuel - 0.5) + 1.25 * (tongue - 0.5) + fine * (lick - 0.5)
                    - 0.95 * (height - 0.1);
            let mut light = Light::DARK;
            let level = smoothstep(0.04, 0.56, heat);
            // The last colour is reached while the flame can still be seen.
            light.brighten(level * level, || {
                gradient::open(&self.colors, 1.0 - (heat - 0.35).max(0.0) * 1.5)
            });
            *px = light.pixel();
        }
        next_frame(ctx.t)
    }
}
