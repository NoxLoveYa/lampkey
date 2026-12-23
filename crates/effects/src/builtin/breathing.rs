//! Colors fading in and out, one breath each.

use std::f64::consts::TAU;

use led_core::Rgb;

use super::timing::after_level_change;
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Radians per second at speed 1.0: one breath per 2.6 s.
const RATE: f64 = 2.4;
/// Brightness at the bottom of a breath: fully off, so the breath reads as a breath.
const MIN_LEVEL: f32 = 0.0;

pub(crate) struct Breathing {
    colors: Vec<Rgb>,
    speed: f32,
    /// The brightest channel of any color: sizes the step to the next frame.
    brightest: u8,
}

impl Breathing {
    pub(crate) fn new(Params { colors, speed, .. }: Params) -> Self {
        let brightest = colors
            .iter()
            .map(|c| c.r.max(c.g).max(c.b))
            .max()
            .unwrap_or(0);
        Self {
            colors,
            speed,
            brightest,
        }
    }
}

impl Effect for Breathing {
    /// Breath `k` (from t = 0, `0, 1, 2, ...`) shows color `k mod n`: `MIN_LEVEL` at its start, a cosine
    /// ease in and out up to 1 and back, so the colors change while the board is dark. Every key
    /// one color. `At(t + step)` where the step is one color level of the brightest channel at the
    /// steepest part of the curve; an all-black list never changes: `Static`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let radians = ctx.t.as_secs_f64() * f64::from(self.speed) * RATE;
        let breath = (radians / TAU) as usize;
        let color = self.colors.get(breath % self.colors.len().max(1));
        let color = color.copied().unwrap_or(Rgb::BLACK);
        let v = MIN_LEVEL + (1.0 - MIN_LEVEL) * (0.5 - 0.5 * radians.rem_euclid(TAU).cos() as f32);
        let scale = |c: u8| (f32::from(c) * v).round() as u8;
        out.fill(Rgba::opaque(Rgb::new(
            scale(color.r),
            scale(color.g),
            scale(color.b),
        )));
        if self.brightest == 0 {
            return Next::Static;
        }
        // Steepest slope of the level: (1 - MIN) / 2 * RATE per second at speed 1.
        let slope = (1.0 - MIN_LEVEL) * 0.5 * RATE as f32 * self.speed;
        after_level_change(ctx.t, slope * f32::from(self.brightest))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{grid, ms, params, render, secs};

    const COLOR: Rgb = Rgb::new(200, 100, 50);

    #[test]
    fn off_at_the_start_full_at_half_a_breath_and_off_again() {
        let g = grid(1, 3);
        let mut e = Breathing::new(params(vec![COLOR], 1.0));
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
        let (_, next) = render(
            &mut Breathing::new(params(vec![COLOR], 1.0)),
            &g,
            ms(0),
            &[],
        );
        match next {
            Next::At(at) => assert!(at > ms(0) && at <= ms(10), "{at:?}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn each_breath_takes_the_next_color_and_the_list_loops() {
        let g = grid(1, 2);
        let list = vec![
            Rgb::new(255, 0, 0),
            Rgb::new(0, 255, 0),
            Rgb::new(0, 0, 255),
        ];
        let mut e = Breathing::new(params(list.clone(), 1.0));
        let breath = std::f32::consts::TAU / RATE as f32;
        // Full brightness is half a breath into each one.
        for k in 0..7 {
            let (out, _) = render(&mut e, &g, secs((k as f32 + 0.5) * breath), &[]);
            let want = Rgba::opaque(list[k % 3]);
            assert!(out.iter().all(|px| *px == want), "breath {k}: {out:?}");
        }
        // Between two breaths it is dark.
        let (out, _) = render(&mut e, &g, secs(breath), &[]);
        assert!(out.iter().all(|px| *px == Rgba::opaque(Rgb::BLACK)));
    }

    #[test]
    fn the_step_is_sized_for_the_brightest_color_of_the_list() {
        let g = grid(1, 1);
        let dim = Rgb::new(10, 0, 0);
        let (_, next) = render(
            &mut Breathing::new(params(vec![dim, COLOR], 1.0)),
            &g,
            ms(1000),
            &[],
        );
        match next {
            Next::At(at) => assert!(at <= ms(1100), "{at:?}"),
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn speed_scales_the_breath() {
        let g = grid(1, 1);
        let breath = std::f32::consts::TAU / RATE as f32;
        let (out, _) = render(
            &mut Breathing::new(params(vec![COLOR], 2.0)),
            &g,
            secs(breath / 4.0),
            &[],
        );
        assert_eq!(out[0], Rgba::opaque(COLOR));
    }

    #[test]
    fn asks_for_the_next_frame_unless_black() {
        let g = grid(1, 1);
        let (_, next) = render(
            &mut Breathing::new(params(vec![COLOR], 1.0)),
            &g,
            ms(1000),
            &[],
        );
        match next {
            Next::At(at) => assert!(at > ms(1000) && at <= ms(1100), "{at:?}"),
            other => panic!("{other:?}"),
        }
        let (_, next) = render(
            &mut Breathing::new(params(vec![Rgb::BLACK], 1.0)),
            &g,
            ms(1000),
            &[],
        );
        assert_eq!(next, Next::Static);
    }
}
