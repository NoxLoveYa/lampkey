//! Reactive: a pressed key lights, holds while down, fades after release.

use led_core::{Rgb, dial::fade};

use super::{
    gradient,
    key_light::{KeyLight, alpha},
    timing::next_frame,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

pub(crate) struct Fade {
    colors: Vec<Rgb>,
    light: KeyLight,
    /// Key units its light reaches past a key.
    spread: f32,
}

impl Fade {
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
            // The fade is shorter the faster it is.
            light: KeyLight::new(speed / dials.part(&fade::GLOW)),
            spread: dials.get(&fade::SPREAD),
        }
    }
}

impl Effect for Fade {
    /// Pressed keys are the first color at full coverage while held, then fade out (coverage, so
    /// lower layers show through) from the release while their color blends on to the last one,
    /// evenly over the fade. With a spread, the keys around it light too, weaker the further away.
    /// Idle keys stay [`Rgba::CLEAR`].
    ///
    /// `Next`: `At` while a key is fading, else `OnInput`. A held key is a finished picture
    /// (nothing changes until its release event), so it needs no timer either.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.light.apply(ctx, |_, _| {});
        let fading = self.light.settle(ctx.t);
        let [w, h] = ctx.size;
        for (slot, (px, [x, y])) in out.iter_mut().zip(ctx.centers).enumerate() {
            // The key whose light is strongest here.
            let (mut level, mut from) = (self.light.level(slot, ctx.t), slot);
            if self.spread > 0.0 {
                for (other, [ox, oy]) in ctx.centers.iter().enumerate() {
                    let light = self.light.level(other, ctx.t);
                    if light > level {
                        let d = ((x - ox) * w).hypot((y - oy) * h);
                        let here = light * (1.0 - d / (self.spread + 1.0));
                        if here > level {
                            (level, from) = (here, other);
                        }
                    }
                }
            }
            let a = alpha(level);
            if a > 0 {
                let color = gradient::open(&self.colors, self.light.progress(from, ctx.t));
                *px = Rgba::new(color, a);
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
    use crate::testing::{down, grid, ms, params, render, secs, up};

    const ORANGE: Rgb = Rgb::new(255, 138, 61);

    #[test]
    fn idle_draws_nothing_and_sleeps_until_input() {
        let g = grid(1, 3);
        let mut e = Fade::new(params(vec![ORANGE], 1.0));
        let (out, next) = render(&mut e, &g, ms(100), &[]);
        assert!(out.iter().all(|px| *px == Rgba::CLEAR));
        assert_eq!(next, Next::OnInput);
        assert!(e.needs_input());
    }

    #[test]
    fn a_held_key_stays_full_with_no_timer() {
        let g = grid(1, 3);
        let mut e = Fade::new(params(vec![ORANGE], 1.0));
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
        let mut e = Fade::new(params(vec![ORANGE], 1.0));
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
    fn several_colors_blend_from_first_to_last_while_fading() {
        let g = grid(1, 1);
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        let mut e = Fade::new(params(vec![red, Rgb::new(0, 255, 0), blue], 1.0));
        // Held: the first color, however long.
        let (out, _) = render(&mut e, &g, ms(0), &[down(0, ms(0))]);
        assert_eq!(out[0], Rgba::opaque(red));
        let (out, _) = render(&mut e, &g, secs(5.0), &[]);
        assert_eq!(out[0], Rgba::opaque(red));
        // Released at 5 s: halfway through the 1.1 s fade it is the middle color, at 25 % coverage.
        let (out, _) = render(&mut e, &g, secs(5.0), &[up(0, secs(5.0))]);
        assert_eq!(out[0], Rgba::opaque(red));
        let (out, _) = render(&mut e, &g, secs(5.55), &[]);
        assert_eq!(out[0], Rgba::new(Rgb::new(0, 255, 0), 64));
        // A quarter of the way: halfway from the first color to the middle one.
        let (out, _) = render(&mut e, &g, secs(5.275), &[]);
        assert!(crate::testing::diff(out[0], Rgba::new(Rgb::new(128, 128, 0), out[0].a)) <= 1);
        // Near the end it is nearly the last color.
        let (out, _) = render(&mut e, &g, secs(6.0), &[]);
        assert!(
            out[0].a > 0 && out[0].rgb.b > 200 && out[0].rgb.g < 60,
            "{:?}",
            out[0]
        );
    }

    #[test]
    fn speed_sets_the_fade_length() {
        let g = grid(1, 1);
        let mut fast = Fade::new(params(vec![ORANGE], 2.0));
        render(&mut fast, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        let (out, next) = render(&mut fast, &g, ms(600), &[]);
        assert_eq!((out[0], next), (Rgba::CLEAR, Next::OnInput));
        let mut slow = Fade::new(params(vec![ORANGE], 1.0));
        render(&mut slow, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        let (out, _) = render(&mut slow, &g, ms(550), &[]);
        assert_eq!(out[0].a, 64);
    }

    #[test]
    fn pressing_again_while_fading_relights_and_unknown_keys_are_ignored() {
        let g = grid(1, 2);
        let mut e = Fade::new(params(vec![ORANGE], 1.0));
        render(&mut e, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        let events = [down(0, ms(500)), down(77, ms(500)), up(77, ms(500))];
        let (out, next) = render(&mut e, &g, ms(500), &events);
        assert_eq!(out[0], Rgba::opaque(ORANGE));
        assert_eq!(out[1], Rgba::CLEAR);
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn a_spread_lights_the_neighbours_and_they_fade_with_the_key() {
        let g = grid(1, 7);
        let mut params = params(vec![ORANGE], 1.0);
        params.dials.set(fade::ALL, "spread", 1.0);
        let mut e = Fade::new(params);
        let (out, _) = render(&mut e, &g, ms(0), &[down(3, ms(0))]);
        assert_eq!(out[3], Rgba::opaque(ORANGE));
        assert_eq!((out[2].a, out[4].a), (128, 128));
        assert_eq!((out[1], out[5]), (Rgba::CLEAR, Rgba::CLEAR));
        render(&mut e, &g, ms(0), &[up(3, ms(0))]);
        let (out, next) = render(&mut e, &g, ms(1200), &[]);
        assert!(out.iter().all(|px| *px == Rgba::CLEAR));
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn each_key_fades_on_its_own_clock() {
        let g = grid(1, 2);
        let mut e = Fade::new(params(vec![ORANGE], 1.0));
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
