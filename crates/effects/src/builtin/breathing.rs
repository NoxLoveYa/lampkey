//! Colors fading in and out, one breath each.

use std::f64::consts::{PI, TAU};

use led_core::{Rgb, dial::breathing};

use super::{gradient, timing::after_level_change};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Radians per second at speed 1.0: one breath per 2.6 s.
const RATE: f64 = 2.4;
/// A breath that is never dark turns into its color up to this part of the way from the lowest light to the full one.
const CHANGE: f32 = 0.25;

pub(crate) struct Breathing {
    colors: Vec<Rgb>,
    speed: f32,
    /// Radians it rests at the bottom and at the top of a breath.
    dark: f64,
    bright: f64,
    /// Brightness at the bottom of a breath. Fully off by default, so the breath reads as a breath.
    low: f32,
    /// The brightest channel of any color: sizes the step to the next frame.
    brightest: u8,
}

impl Breathing {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let brightest = colors
            .iter()
            .map(|c| c.r.max(c.g).max(c.b))
            .max()
            .unwrap_or(0);
        // Rests are real seconds, at any speed.
        let rest = |dial| f64::from(dials.get(dial) * speed) * RATE;
        Self {
            dark: rest(&breathing::REST_DARK),
            bright: rest(&breathing::REST_BRIGHT),
            low: dials.part(&breathing::LOW),
            colors,
            speed,
            brightest,
        }
    }
}

impl Effect for Breathing {
    /// Breath `k` (from t = 0, `0, 1, 2, ...`) shows color `k mod n`: the lowest light at its start, a cosine
    /// ease in and out up to 1 and back, so the colors change while the board is dark. When it never is, a
    /// breath starts in the color of the last one and turns into its own. Every key one color.
    /// `At(t + step)` where the step is one color level of the brightest channel at the steepest part of the
    /// curve; an all-black list never changes: `Static`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let radians = ctx.t.as_secs_f64() * f64::from(self.speed) * RATE;
        // Up, the rest at the top, down, the rest at the bottom.
        let lap = TAU + self.bright + self.dark;
        let breath = (radians / lap) as usize;
        let at = radians.rem_euclid(lap);
        let rising = at < PI;
        let at = if rising {
            at
        } else {
            (at - self.bright).clamp(PI, TAU)
        };
        let wave = 0.5 - 0.5 * at.cos() as f32;
        let v = self.low + (1.0 - self.low) * wave;
        let n = self.colors.len().max(1);
        let of = |breath: usize| self.colors.get(breath % n).copied().unwrap_or(Rgb::BLACK);
        let color = if self.low > 0.0 && rising {
            gradient::open(&[of(breath + n - 1), of(breath)], wave / CHANGE)
        } else {
            of(breath)
        };
        let scale = |c: u8| (f32::from(c) * v).round() as u8;
        out.fill(Rgba::opaque(Rgb::new(
            scale(color.r),
            scale(color.g),
            scale(color.b),
        )));
        if self.brightest == 0 {
            return Next::Static;
        }
        // Steepest slope of the level: RATE / 2 per second at speed 1.
        let slope = 0.5 * RATE as f32 * self.speed;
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

    fn with(settings: &[(&str, f32)], colors: Vec<Rgb>, speed: f32) -> Breathing {
        let mut params = params(colors, speed);
        for (id, value) in settings {
            params.dials.set(breathing::ALL, id, *value);
        }
        Breathing::new(params)
    }

    #[test]
    fn it_rests_for_real_seconds_at_both_ends() {
        let g = grid(1, 1);
        for speed in [0.5, 1.0, 4.0] {
            let breath = std::f32::consts::TAU / RATE as f32 / speed;
            let mut e = with(
                &[("rest_dark", 2.0), ("rest_bright", 3.0)],
                vec![COLOR],
                speed,
            );
            let mut at = |t: f32| render(&mut e, &g, secs(t), &[]).0[0];
            let full = breath / 2.0;
            assert_eq!(at(full + 0.01), Rgba::opaque(COLOR));
            assert_eq!(at(full + 2.99), Rgba::opaque(COLOR));
            let off = breath + 3.0;
            assert_eq!(at(off + 0.01), Rgba::opaque(Rgb::BLACK));
            assert_eq!(at(off + 1.99), Rgba::opaque(Rgb::BLACK));
            // And on it goes: full again in the next breath.
            assert_eq!(at(off + 2.0 + full), Rgba::opaque(COLOR));
        }
    }

    #[test]
    fn above_dark_one_color_turns_into_the_next_without_a_jump() {
        let g = grid(1, 1);
        let list = vec![Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)];
        let mut e = with(&[("low", 50.0)], list.clone(), 1.0);
        let breath = std::f32::consts::TAU / RATE as f32;
        let mut last = render(&mut e, &g, ms(0), &[]).0[0];
        for i in 1..1200 {
            let now = render(&mut e, &g, secs(i as f32 / 120.0), &[]).0[0];
            assert!(
                crate::testing::diff(now, last) <= 8,
                "step {i}: {last:?} {now:?}"
            );
            assert!(now.rgb.r.max(now.rgb.b) >= 60, "never dark: {now:?}");
            last = now;
        }
        let (out, _) = render(&mut e, &g, secs(1.5 * breath), &[]);
        assert_eq!(out[0], Rgba::opaque(list[1]));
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
