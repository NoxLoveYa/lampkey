//! Keeps one key from strobing: whatever a scene draws, and however the presses fall together, it goes from
//! dark to bright at most [`FLASHES`] times in [`WINDOW`]. Its own press may always answer.

use std::time::Duration;

use led_core::KeyState;

use crate::{FrameCtx, Rgba};

/// A key flashes when its light goes from below `DIM` to above `BRIGHT`; a key over the limit holds `CAPPED`.
const DIM: f32 = 0.15;
const BRIGHT: f32 = 0.4;
const CAPPED: f32 = 0.38;
const FLASHES: usize = 3;
const WINDOW: Duration = Duration::from_secs(1);
/// How long after a press its flash still counts as the key's own answer.
const ANSWER: Duration = Duration::from_millis(105);

/// How bright a key looks over a black layer, `0.0..=1.0`.
pub(super) fn light(px: Rgba) -> f32 {
    let [r, g, b] = [px.rgb.r, px.rgb.g, px.rgb.b].map(f32::from);
    (0.2126 * r + 0.7152 * g + 0.0722 * b) * f32::from(px.a) / (255.0 * 255.0)
}

/// One key's flashes.
#[derive(Clone, Default)]
pub(super) struct Limiter {
    bright: bool,
    /// A press that has not flashed yet.
    pressed: Option<Duration>,
    /// When it last turned bright, oldest first.
    rises: [Option<Duration>; FLASHES],
}

impl Limiter {
    /// The key itself went down.
    pub(super) fn press(&mut self, now: Duration) {
        self.pressed = Some(now);
    }

    /// Dims `px` when this would be one flash too many.
    pub(super) fn limit(&mut self, px: &mut Rgba, now: Duration) {
        let level = light(*px);
        if level < DIM {
            self.bright = false;
        } else if level > BRIGHT && !self.bright {
            let answer = self
                .pressed
                .take()
                .is_some_and(|at| now.saturating_sub(at) < ANSWER);
            let spent = self.rises[0].is_some_and(|t| now.saturating_sub(t) < WINDOW);
            if spent && !answer {
                px.a = (f32::from(px.a) * CAPPED / level) as u8;
                return;
            }
            self.bright = true;
            self.rises.rotate_left(1);
            self.rises[FLASHES - 1] = Some(now);
        }
    }
}

/// The limit for a whole board: one [`Limiter`] per frame slot, told which keys went down.
#[derive(Default)]
pub(crate) struct Limiters(Vec<Limiter>);

impl Limiters {
    pub(crate) fn limit(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) {
        self.0.resize_with(out.len(), Limiter::default);
        for ev in ctx.input.iter().filter(|ev| ev.state == KeyState::Down) {
            for (limiter, key) in self.0.iter_mut().zip(ctx.keys) {
                if key.base() == ev.key.base() {
                    limiter.press(ctx.t);
                }
            }
        }
        for (px, limiter) in out.iter_mut().zip(&mut self.0) {
            limiter.limit(px, ctx.t);
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::Rgb;

    use super::*;
    use crate::testing::ms;

    #[test]
    fn a_fourth_flash_in_a_second_stays_dim_unless_the_key_is_pressed() {
        let mut limiter = Limiter::default();
        let mut flash = |at: u64, pressed: bool| {
            if pressed {
                limiter.press(ms(at));
            }
            let mut px = Rgba::opaque(Rgb::WHITE);
            limiter.limit(&mut px, ms(at));
            limiter.limit(&mut Rgba::CLEAR.clone(), ms(at + 50));
            light(px) > BRIGHT
        };
        assert_eq!([0, 200, 400].map(|t| flash(t, false)), [true; 3]);
        assert!(!flash(600, false));
        assert!(flash(800, true));
        // The first two are more than a second ago, the press counts.
        assert!(!flash(1100, false));
        assert!(flash(1201, false));
    }

    #[test]
    fn a_press_pays_for_a_flash_a_few_frames_later_and_no_more() {
        let mut limiter = Limiter::default();
        let show = |limiter: &mut Limiter, at: u64| {
            let mut px = Rgba::opaque(Rgb::WHITE);
            limiter.limit(&mut px, ms(at));
            limiter.limit(&mut Rgba::CLEAR.clone(), ms(at + 1));
            light(px) > BRIGHT
        };
        for at in [0, 10, 20] {
            assert!(show(&mut limiter, at));
        }
        limiter.press(ms(30));
        assert!(show(&mut limiter, 100), "its own answer");
        assert!(!show(&mut limiter, 120), "paid once");
        limiter.press(ms(200));
        assert!(!show(&mut limiter, 400), "too late to be the answer");
    }
}
