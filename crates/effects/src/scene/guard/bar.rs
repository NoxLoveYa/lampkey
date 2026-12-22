//! A space bar with several LEDs is one key: a press answers on all of it, not on the LED in its middle alone.
//! The scenes draw at the middle of a key; this copies what they draw there to the rest of the bar while the
//! key is down, and lets go of it shortly after.

use std::time::Duration;

use led_core::{KeyId, KeyState};

use super::{
    super::space::{key_pos, positions},
    limiter::light,
};
use crate::{FrameCtx, Rgba};

/// Seconds of scene time the copy fades after the release.
const FADE: f32 = 0.3;

/// The segmented key last pressed, while it still answers.
#[derive(Default)]
pub(super) struct Bar {
    held: Option<(KeyId, Option<Duration>)>,
}

impl Bar {
    /// Lays the middle LED's light over the rest of the bar, where that is brighter than what is there. True
    /// while the answer fades: it needs another frame.
    pub(super) fn answer(&mut self, ctx: &FrameCtx, speed: f32, out: &mut [Rgba]) -> bool {
        for ev in ctx.input {
            let key = ev.key.base();
            match (ev.state, &mut self.held) {
                (KeyState::Down, _) if ctx.keys.iter().filter(|k| k.base() == key).count() > 1 => {
                    self.held = Some((key, None));
                }
                (KeyState::Up, Some((held, released @ None))) if *held == key => {
                    *released = Some(ev.t);
                }
                _ => {}
            }
        }
        let Some((key, released)) = self.held else {
            return false;
        };
        let share = released.map_or(1.0, |up| {
            1.0 - ctx.t.saturating_sub(up).as_secs_f32() * speed / FADE
        });
        let Some(at) = key_pos(ctx, key).filter(|_| share > 0.0) else {
            self.held = None;
            return false;
        };
        let off = |p: [f32; 2]| (p[0] - at[0]).hypot(p[1] - at[1]);
        let slots = || {
            ctx.keys
                .iter()
                .zip(positions(ctx))
                .enumerate()
                .filter(move |(_, (k, _))| k.base() == key)
        };
        let Some((middle, _)) = slots().min_by(|a, b| off(a.1.1).total_cmp(&off(b.1.1))) else {
            return false;
        };
        let mut copy = out[middle];
        copy.a = (f32::from(copy.a) * share).round() as u8;
        for (slot, _) in slots() {
            if light(out[slot]) < light(copy) {
                out[slot] = copy;
            }
        }
        released.is_some()
    }
}

#[cfg(test)]
mod tests {
    use led_core::Rgb;

    use super::*;
    use crate::testing::{bar_grid, ms, named};

    #[test]
    fn the_whole_bar_shows_its_middle_until_shortly_after_the_release() {
        let g = bar_grid(true);
        let mut bar = Bar::default();
        let white = Rgba::opaque(Rgb::WHITE);
        let frame = |bar: &mut Bar, t: u64, events: &[led_core::KeyEvent]| {
            let mut out = vec![Rgba::CLEAR; g.len()];
            out[3] = white; // the middle LED
            let fading = bar.answer(&g.ctx(ms(t), ms(16), events), 1.0, &mut out);
            (out, fading)
        };
        let down = named(KeyId::SpaceLed(1), KeyState::Down, ms(0));
        let (out, fading) = frame(&mut bar, 0, &[down]);
        assert_eq!(out[1..=5], [white; 5]);
        assert_eq!(out[0], Rgba::CLEAR);
        assert!(!fading, "held: the scene asks for its own frames");
        let up = named(KeyId::Space, KeyState::Up, ms(1000));
        let (out, fading) = frame(&mut bar, 1150, &[up]);
        assert_eq!((out[1].a, out[3].a, fading), (128, 255, true));
        let (out, fading) = frame(&mut bar, 1300, &[]);
        assert_eq!((out[1], fading), (Rgba::CLEAR, false));
    }

    #[test]
    fn a_one_led_bar_is_left_alone() {
        let g = bar_grid(false);
        let down = named(KeyId::Space, KeyState::Down, ms(0));
        let mut out = vec![Rgba::CLEAR; g.len()];
        out[1] = Rgba::opaque(Rgb::WHITE);
        let before = out.clone();
        let mut bar = Bar::default();
        assert!(!bar.answer(&g.ctx(ms(0), ms(0), &[down]), 1.0, &mut out));
        assert_eq!(out, before);
        assert!(bar.held.is_none());
    }
}
