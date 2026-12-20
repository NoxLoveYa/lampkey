//! Every key one hue, cycling.

use std::time::Duration;

use super::{hsv::hsv_to_rgb, timing::after_level_change};
use crate::{Effect, FrameCtx, Next, Rgba};

/// Degrees of hue per second at speed 1.0: one lap per 9 s.
const DEGREES_PER_S: f64 = 40.0;
const SATURATION: f32 = 0.85;
/// Color levels one degree of hue moves on the fastest channel (255 * saturation per 60 degrees).
const LEVELS_PER_DEGREE: f32 = 255.0 * SATURATION / 60.0;

pub(crate) struct Spectrum {
    speed: f32,
}

impl Spectrum {
    pub(crate) fn new(speed: f32) -> Self {
        Self { speed }
    }

    fn hue(&self, t: Duration) -> f32 {
        (t.as_secs_f64() * f64::from(self.speed) * DEGREES_PER_S).rem_euclid(360.0) as f32
    }
}

impl Effect for Spectrum {
    /// Hue 0 (red) at t = 0, then `DEGREES_PER_S * speed` per second, on every key alike.
    /// `At(t + step)`: one color level of the fastest channel.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        out.fill(Rgba::opaque(hsv_to_rgb(self.hue(ctx.t), SATURATION, 1.0)));
        let degrees_per_s = DEGREES_PER_S as f32 * self.speed;
        after_level_change(ctx.t, degrees_per_s * LEVELS_PER_DEGREE)
    }
}

#[cfg(test)]
mod tests {
    use led_core::Rgb;

    use super::*;
    use crate::testing::{grid, ms, render, secs};

    #[test]
    fn hue_follows_time_on_every_key() {
        let g = grid(2, 3);
        let mut e = Spectrum::new(1.0);
        let at = |e: &mut Spectrum, t| render(e, &g, t, &[]).0;
        assert!(
            at(&mut e, ms(0))
                .iter()
                .all(|px| *px == Rgba::opaque(Rgb::new(255, 38, 38)))
        );
        // 120 degrees after 3 s: green; a whole lap (9 s) is red again.
        assert!(
            at(&mut e, secs(3.0))
                .iter()
                .all(|px| *px == Rgba::opaque(Rgb::new(38, 255, 38)))
        );
        assert_eq!(at(&mut e, secs(9.0)), at(&mut e, ms(0)));
    }

    #[test]
    fn speed_scales_the_lap_and_next_frame_is_close() {
        let g = grid(1, 1);
        let (fast, _) = render(&mut Spectrum::new(2.0), &g, secs(1.5), &[]);
        let (slow, _) = render(&mut Spectrum::new(1.0), &g, secs(3.0), &[]);
        assert_eq!(fast, slow);
        let (_, next) = render(&mut Spectrum::new(1.0), &g, ms(0), &[]);
        match next {
            Next::At(at) => assert!(at > ms(0) && at <= ms(20), "{at:?}"),
            other => panic!("{other:?}"),
        }
    }
}
