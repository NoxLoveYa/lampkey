//! Every key one color, blending through the list.

use led_core::{Rgb, dial::spectrum};

use super::{gradient, timing::after_level_change};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Laps of the whole list per second at speed 1.0: one lap per 9 s, however many colors it holds.
const LAPS_PER_S: f64 = 1.0 / 9.0;

pub(crate) struct Spectrum {
    speed: f32,
    colors: Vec<Rgb>,
    /// Seconds at speed 1.0 it stands still on each color.
    rest: f64,
    /// Seconds at speed 1.0 the last key is behind the first.
    spread: f64,
}

impl Spectrum {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        Self {
            speed,
            colors,
            // Real seconds, at any speed.
            rest: f64::from(dials.get(&spectrum::REST) * speed),
            spread: f64::from(dials.part(&spectrum::SPREAD)) / LAPS_PER_S,
        }
    }

    /// The color at `t` seconds at speed 1.0.
    fn color(&self, t: f64) -> Rgb {
        let mut laps = t * LAPS_PER_S;
        if self.rest > 0.0 {
            let n = self.colors.len() as f64;
            let blend = 1.0 / (LAPS_PER_S * n);
            let turns = t / (blend + self.rest);
            let at = (turns - turns.floor()) * (blend + self.rest);
            laps = (turns.floor() + (at - self.rest).max(0.0) / blend) / n;
        }
        gradient::looped(&self.colors, laps.rem_euclid(1.0) as f32)
    }
}

impl Effect for Spectrum {
    /// The first color at t = 0, then each next one after `1 / n` of a lap, the last blending back
    /// into the first; every key alike, or the further right the later. One color never changes: `Static`.
    /// Otherwise `At(t + step)`, one color level of the fastest channel.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let n = self.colors.len();
        if n < 2 {
            let color = self.colors.first().copied().unwrap_or(Rgb::BLACK);
            out.fill(Rgba::opaque(color));
            return Next::Static;
        }
        let t = ctx.t.as_secs_f64() * f64::from(self.speed);
        if self.spread == 0.0 {
            out.fill(Rgba::opaque(self.color(t)));
        } else {
            for (px, [x, _]) in out.iter_mut().zip(ctx.centers) {
                *px = Rgba::opaque(self.color(t - self.spread * f64::from(*x)));
            }
        }
        // A lap crosses `n` segments of up to 255 levels on one channel.
        let levels_per_s = LAPS_PER_S as f32 * self.speed * 255.0 * n as f32;
        after_level_change(ctx.t, levels_per_s)
    }
}

#[cfg(test)]
mod tests {
    use led_core::effect::spectrum_palette;

    use super::*;
    use crate::testing::{grid, ms, params, render, secs};

    const RED: Rgb = Rgb::new(255, 0, 0);
    const GREEN: Rgb = Rgb::new(0, 255, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    fn first(out: &[Rgba]) -> Rgba {
        assert!(out.windows(2).all(|w| w[0] == w[1]), "every key alike");
        out[0]
    }

    #[test]
    fn the_default_list_keeps_the_old_hues_on_every_key() {
        let g = grid(2, 3);
        let mut e = Spectrum::new(params(spectrum_palette(), 1.0));
        let at = |e: &mut Spectrum, t| first(&render(e, &g, t, &[]).0);
        assert_eq!(at(&mut e, ms(0)), Rgba::opaque(Rgb::new(255, 38, 38)));
        // 120 degrees after 3 s: green; a whole lap (9 s) is red again.
        assert_eq!(at(&mut e, secs(3.0)), Rgba::opaque(Rgb::new(38, 255, 38)));
        assert_eq!(at(&mut e, secs(9.0)), at(&mut e, ms(0)));
        // 30 degrees is halfway from red to yellow.
        assert_eq!(at(&mut e, secs(0.75)), Rgba::opaque(Rgb::new(255, 147, 38)));
    }

    #[test]
    fn blends_through_the_list_in_order_and_loops() {
        let g = grid(1, 2);
        let mut e = Spectrum::new(params(vec![RED, GREEN, BLUE], 1.0));
        let mut at = |s: f32| first(&render(&mut e, &g, secs(s), &[]).0);
        // A 9 s lap, 3 s per stop.
        assert_eq!(at(0.0), Rgba::opaque(RED));
        assert_eq!(at(3.0), Rgba::opaque(GREEN));
        assert_eq!(at(6.0), Rgba::opaque(BLUE));
        assert_eq!(at(1.5), Rgba::opaque(Rgb::new(128, 128, 0)));
        assert_eq!(at(7.5), Rgba::opaque(Rgb::new(128, 0, 128)));
        assert_eq!(at(9.0), Rgba::opaque(RED));
        assert_eq!(at(12.0), Rgba::opaque(GREEN));
    }

    #[test]
    fn one_color_is_solid_and_needs_no_timer() {
        let g = grid(1, 2);
        let (out, next) = render(
            &mut Spectrum::new(params(vec![BLUE], 1.0)),
            &g,
            secs(4.0),
            &[],
        );
        assert_eq!(first(&out), Rgba::opaque(BLUE));
        assert_eq!(next, Next::Static);
    }

    #[test]
    fn speed_scales_the_lap_and_next_frame_is_close() {
        let g = grid(1, 1);
        let list = spectrum_palette();
        let (fast, _) = render(
            &mut Spectrum::new(params(list.clone(), 2.0)),
            &g,
            secs(1.5),
            &[],
        );
        let (slow, _) = render(
            &mut Spectrum::new(params(list.clone(), 1.0)),
            &g,
            secs(3.0),
            &[],
        );
        assert_eq!(fast, slow);
        let (_, next) = render(&mut Spectrum::new(params(list, 1.0)), &g, ms(0), &[]);
        match next {
            Next::At(at) => assert!(at > ms(0) && at <= ms(20), "{at:?}"),
            other => panic!("{other:?}"),
        }
    }
}
