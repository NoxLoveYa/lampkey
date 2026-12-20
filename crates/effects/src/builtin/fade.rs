//! Reactive: a pressed key lights, holds while down, fades after release.

use led_core::Rgb;

use super::{
    key_light::{KeyLight, alpha},
    timing::next_frame,
};
use crate::{Effect, FrameCtx, Next, Rgba};

pub(crate) struct Fade {
    color: Rgb,
    light: KeyLight,
}

impl Fade {
    pub(crate) fn new(color: Rgb, speed: f32) -> Self {
        Self {
            color,
            light: KeyLight::new(speed),
        }
    }
}

impl Effect for Fade {
    /// Pressed keys are `color` at full coverage while held, then fade out (coverage, so lower
    /// layers show through) from the release. Idle keys stay [`Rgba::CLEAR`].
    ///
    /// `Next`: `At` while a key is fading, else `OnInput`. A held key is a finished picture
    /// (nothing changes until its release event), so it needs no timer either.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.light.apply(ctx, |_, _| {});
        let fading = self.light.settle(ctx.t);
        for (slot, px) in out.iter_mut().enumerate() {
            let a = alpha(self.light.level(slot, ctx.t));
            if a > 0 {
                *px = Rgba::new(self.color, a);
            }
        }
        if fading {
            next_frame(ctx.t)
        } else {
            Next::OnInput
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::testing::{down, grid, ms, render, secs, up};

    const ORANGE: Rgb = Rgb::new(255, 138, 61);

    #[test]
    fn idle_draws_nothing_and_sleeps_until_input() {
        let g = grid(1, 3);
        let mut e = Fade::new(ORANGE, 1.0);
        let (out, next) = render(&mut e, &g, ms(100), &[]);
        assert!(out.iter().all(|px| *px == Rgba::CLEAR));
        assert_eq!(next, Next::OnInput);
        assert!(e.needs_input());
    }

    #[test]
    fn a_held_key_stays_full_with_no_timer() {
        let g = grid(1, 3);
        let mut e = Fade::new(ORANGE, 1.0);
        let (out, next) = render(&mut e, &g, ms(100), &[down(1, ms(100))]);
        assert_eq!(out[1], Rgba::opaque(ORANGE));
        assert_eq!((out[0], out[2]), (Rgba::CLEAR, Rgba::CLEAR));
        assert_eq!(next, Next::OnInput);
        // Ten seconds later, still held, still full.
        let (out, next) = render(&mut e, &g, secs(10.0), &[]);
        assert_eq!(out[1], Rgba::opaque(ORANGE));
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn fades_with_ease_out_from_the_release_then_sleeps() {
        let g = grid(1, 3);
        let mut e = Fade::new(ORANGE, 1.0);
        render(&mut e, &g, ms(0), &[down(0, ms(0))]);
        // Released at 1 s: full at the release, (1 - 0.5)^2 = 0.25 halfway, gone after 1.1 s.
        let (out, next) = render(&mut e, &g, ms(1000), &[up(0, ms(1000))]);
        assert_eq!(out[0], Rgba::opaque(ORANGE));
        assert!(matches!(next, Next::At(_)));
        let (out, next) = render(&mut e, &g, ms(1550), &[]);
        assert_eq!(out[0], Rgba::new(ORANGE, 64));
        assert!(matches!(next, Next::At(at) if at > ms(1550)));
        let (out, next) = render(&mut e, &g, ms(2100), &[]);
        assert_eq!(out[0], Rgba::CLEAR);
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn speed_sets_the_fade_length() {
        let g = grid(1, 1);
        let mut fast = Fade::new(ORANGE, 2.0);
        render(&mut fast, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        let (out, next) = render(&mut fast, &g, ms(600), &[]);
        assert_eq!((out[0], next), (Rgba::CLEAR, Next::OnInput));
        let mut slow = Fade::new(ORANGE, 1.0);
        render(&mut slow, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        let (out, _) = render(&mut slow, &g, ms(550), &[]);
        assert_eq!(out[0].a, 64);
    }

    #[test]
    fn pressing_again_while_fading_relights_and_unknown_keys_are_ignored() {
        let g = grid(1, 2);
        let mut e = Fade::new(ORANGE, 1.0);
        render(&mut e, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        let events = [down(0, ms(500)), down(77, ms(500)), up(77, ms(500))];
        let (out, next) = render(&mut e, &g, ms(500), &events);
        assert_eq!(out[0], Rgba::opaque(ORANGE));
        assert_eq!(out[1], Rgba::CLEAR);
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn each_key_fades_on_its_own_clock() {
        let g = grid(1, 2);
        let mut e = Fade::new(ORANGE, 1.0);
        let events = [
            down(0, ms(0)),
            up(0, ms(0)),
            down(1, ms(500)),
            up(1, ms(500)),
        ];
        let (out, _) = render(&mut e, &g, ms(550), &events);
        assert!(out[0].a < out[1].a);
        let t = Duration::from_millis(1200); // key 0 is gone, key 1 still fading
        let (out, next) = render(&mut e, &g, t, &[]);
        assert_eq!(out[0], Rgba::CLEAR);
        assert!(out[1].a > 0 && matches!(next, Next::At(_)));
    }
}
