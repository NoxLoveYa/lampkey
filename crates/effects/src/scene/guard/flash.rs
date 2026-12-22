//! Every press shows, whatever the scene does with it: a key it leaves dark flashes in the first colour, and a
//! key that is lit already dips. Where the scene answers as bright or brighter, the flash does not show.

use std::time::Duration;

use led_core::{KeyState, Rgb};

use super::value;
use crate::{FrameCtx, Rgba, builtin::alpha, compositor::scale};

/// Seconds of scene time the flash takes to fade.
const FADE: f32 = 0.15;
/// A key lit above this dips to `DIP` of its light for `DIP_FOR` instead.
const LIT: f32 = 0.7;
const DIP: f32 = 0.7;
const DIP_FOR: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, Default)]
struct Key {
    /// The scene had it lit at the last frame.
    lit: bool,
    /// The press being answered: when, and whether by a dip.
    press: Option<(Duration, bool)>,
}

pub(super) struct Flash {
    color: Rgb,
    keys: Vec<Key>,
}

impl Flash {
    pub(super) fn new(color: Rgb) -> Self {
        Self {
            color,
            keys: Vec::new(),
        }
    }

    /// Lays the answers over what the scene drew. True while one fades: it needs another frame.
    pub(super) fn answer(&mut self, ctx: &FrameCtx, speed: f32, out: &mut [Rgba]) -> bool {
        self.keys.resize(out.len(), Key::default());
        for ev in ctx.input.iter().filter(|ev| ev.state == KeyState::Down) {
            for (key, id) in self.keys.iter_mut().zip(ctx.keys) {
                if id.base() == ev.key.base() {
                    key.press = Some((ctx.t, key.lit));
                }
            }
        }
        let mut busy = false;
        for (key, px) in self.keys.iter_mut().zip(out) {
            let own = value(*px);
            key.lit = own > LIT;
            let Some((at, mut dips)) = key.press else {
                continue;
            };
            let since = ctx.t.saturating_sub(at);
            // A key that went dark with the press has nothing to dip.
            if since.is_zero() && !key.lit {
                dips = false;
                key.press = Some((at, dips));
            }
            let level = 1.0 - since.as_secs_f32() * speed / FADE;
            if dips && since < DIP_FOR {
                px.a = (f32::from(px.a) * DIP).round() as u8;
            } else if !dips && level > 0.0 {
                if level * value(Rgba::opaque(self.color)) > own {
                    let flash = alpha(level);
                    // Never less covering than the scene: what it darkens stays dark.
                    let a = flash.max(px.a);
                    *px = Rgba::new(scale(self.color, f32::from(flash) / f32::from(a)), a);
                }
            } else {
                key.press = None;
                continue;
            }
            busy = true;
        }
        busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{down, grid, ms};

    const WHITE: Rgba = Rgba::opaque(Rgb::WHITE);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    /// One frame at `at` ms over a scene that draws `scene` on the first key.
    fn frame(flash: &mut Flash, at: u64, pressed: bool, scene: Rgba) -> (Rgba, bool) {
        let g = grid(1, 2);
        let events = [down(0, ms(at))];
        let events = if pressed { &events[..] } else { &[] };
        let mut out = vec![scene, Rgba::CLEAR];
        let busy = flash.answer(&g.ctx(ms(at), ms(16), events), 1.0, &mut out);
        assert_eq!(out[1], Rgba::CLEAR, "the other key");
        (out[0], busy)
    }

    #[test]
    fn a_dark_key_flashes_and_fades() {
        let mut flash = Flash::new(BLUE);
        let clear = Rgba::CLEAR;
        assert_eq!(
            frame(&mut flash, 0, true, clear),
            (Rgba::opaque(BLUE), true)
        );
        let (half, busy) = frame(&mut flash, 75, false, clear);
        assert!(
            busy && half.rgb == BLUE && (126..=129).contains(&half.a),
            "{half:?}"
        );
        assert_eq!(frame(&mut flash, 150, false, clear), (clear, false));
        // What the scene darkens stays covered.
        let (px, _) = frame(&mut flash, 200, true, Rgba::opaque(Rgb::BLACK));
        assert_eq!(px, Rgba::opaque(BLUE));
    }

    #[test]
    fn a_brighter_answer_of_the_scene_is_left_alone() {
        let mut flash = Flash::new(BLUE);
        assert_eq!(frame(&mut flash, 0, true, WHITE), (WHITE, true));
        assert_eq!(frame(&mut flash, 30, false, WHITE).0, WHITE);
    }

    #[test]
    fn a_lit_key_dips_unless_the_press_darkens_it() {
        let mut flash = Flash::new(BLUE);
        frame(&mut flash, 0, false, WHITE);
        let (px, busy) = frame(&mut flash, 16, true, WHITE);
        assert_eq!((px.rgb, px.a, busy), (Rgb::WHITE, 179, true));
        assert_eq!(frame(&mut flash, 90, false, WHITE), (WHITE, false));
        let (px, _) = frame(&mut flash, 120, true, Rgba::CLEAR);
        assert_eq!(px, Rgba::opaque(BLUE));
    }
}
