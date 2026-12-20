//! A color fading in and out.

use std::{f64::consts::TAU, time::Duration};

use led_core::Rgb;

use super::timing::after_level_change;
use crate::{Effect, FrameCtx, Next, Rgba};

/// Radians per second at speed 1.0: one breath per 2.6 s.
const RATE: f64 = 2.4;
/// Brightness at the bottom of a breath: fully off, so the breath reads as a breath.
const MIN_LEVEL: f32 = 0.0;

pub(crate) struct Breathing {
    color: Rgb,
    speed: f32,
}

impl Breathing {
    pub(crate) fn new(color: Rgb, speed: f32) -> Self {
        Self { color, speed }
    }

    /// `MIN_LEVEL` at t = 0, a cosine ease in and out up to 1 and back.
    fn level(&self, t: Duration) -> f32 {
        let phase = (t.as_secs_f64() * f64::from(self.speed) * RATE).rem_euclid(TAU);
        MIN_LEVEL + (1.0 - MIN_LEVEL) * (0.5 - 0.5 * phase.cos() as f32)
    }
}

impl Effect for Breathing {
    /// Every key one color scaled by the breath. `At(t + step)` where the step is one color level
    /// of the brightest channel at the steepest part of the curve; a black color never changes: `Static`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let v = self.level(ctx.t);
        let scale = |c: u8| (f32::from(c) * v).round() as u8;
        let rgb = Rgb::new(
            scale(self.color.r),
            scale(self.color.g),
            scale(self.color.b),
        );
        out.fill(Rgba::opaque(rgb));
        let brightest = self.color.r.max(self.color.g).max(self.color.b);
        if brightest == 0 {
            return Next::Static;
        }
        // Steepest slope of the level: (1 - MIN) / 2 * RATE per second at speed 1.
        let slope = (1.0 - MIN_LEVEL) * 0.5 * RATE as f32 * self.speed;
        after_level_change(ctx.t, slope * f32::from(brightest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{grid, ms, render, secs};

    const COLOR: Rgb = Rgb::new(200, 100, 50);

    #[test]
    fn off_at_the_start_full_at_half_a_breath_and_off_again() {
        let g = grid(1, 3);
        let mut e = Breathing::new(COLOR, 1.0);
        let breath = std::f32::consts::TAU / RATE as f32;
        let (out, _) = render(&mut e, &g, ms(0), &[]);
        assert!(out.iter().all(|px| *px == Rgba::opaque(Rgb::BLACK)));
        let (out, _) = render(&mut e, &g, secs(breath / 2.0), &[]);
        assert!(out.iter().all(|px| *px == Rgba::opaque(COLOR)));
        let (out, _) = render(&mut e, &g, secs(breath), &[]);
        assert!(out.iter().all(|px| *px == Rgba::opaque(Rgb::BLACK)));
    }

    #[test]
    fn the_next_frame_stays_close_at_the_bottom_of_the_breath() {
        // Off is a flat spot of the curve, but the slope there is still what the step is sized for.
        let g = grid(1, 1);
        let (_, next) = render(&mut Breathing::new(COLOR, 1.0), &g, ms(0), &[]);
        match next {
            Next::At(at) => assert!(at > ms(0) && at <= ms(10), "{at:?}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn speed_scales_the_breath() {
        let g = grid(1, 1);
        let breath = std::f32::consts::TAU / RATE as f32;
        let (out, _) = render(&mut Breathing::new(COLOR, 2.0), &g, secs(breath / 4.0), &[]);
        assert_eq!(out[0], Rgba::opaque(COLOR));
    }

    #[test]
    fn asks_for_the_next_frame_unless_black() {
        let g = grid(1, 1);
        let (_, next) = render(&mut Breathing::new(COLOR, 1.0), &g, ms(1000), &[]);
        match next {
            Next::At(at) => assert!(at > ms(1000) && at <= ms(1100), "{at:?}"),
            other => panic!("{other:?}"),
        }
        let (_, next) = render(&mut Breathing::new(Rgb::BLACK, 1.0), &g, ms(1000), &[]);
        assert_eq!(next, Next::Static);
    }
}
