//! Keeps a key from strobing, whatever a stack draws that has a scene in it, or a plain effect with settings of its
//! own. It watches the value (the brightest channel) of the colour that goes to the keyboard. A flash is a rise of
//! 0.4 of full or more after a fall as large, and a key has at most [`FLASHES`] of them in any [`WINDOW`]. Its own
//! press always has one left.

use std::time::Duration;

use led_core::{KeyState, Rgb};

use crate::FrameCtx;

/// 0.4 of full: a change this large is half of a flash, one step less is not.
const SWING: u8 = 102;
const FLASHES: usize = 3;
const WINDOW: Duration = Duration::from_secs(1);
/// How long after a press a rise still counts as the key's own answer.
const ANSWER: Duration = Duration::from_millis(105);

/// A colour below this value has too little of a hue left to be made brighter.
pub(crate) const NEARLY_BLACK: u8 = 32;

pub(crate) fn value(c: Rgb) -> u8 {
    c.r.max(c.g).max(c.b)
}

/// `c` made as bright as `to`. `c` is not black.
pub(crate) fn at_value(c: Rgb, to: u8) -> Rgb {
    let from = u32::from(value(c)).max(1);
    let s = |v: u8| ((u32::from(v) * u32::from(to) + from / 2) / from) as u8;
    Rgb::new(s(c.r), s(c.g), s(c.b))
}

/// One key: a zigzag over its value.
#[derive(Clone, Default)]
struct Limiter {
    seen: bool,
    /// The last turn was a rise.
    up: bool,
    /// The highest value since that rise, or the lowest since the last fall.
    mark: u8,
    /// When it rose, oldest first.
    rises: [Option<Duration>; FLASHES],
    pressed: Option<Duration>,
    /// What the key showed last: the colour a held level keeps.
    last: Rgb,
}

impl Limiter {
    /// Changes `px` when showing it could make one flash too many. True while it does: the key is owed another
    /// frame.
    fn limit(&mut self, px: &mut Rgb, now: Duration) -> bool {
        let x = value(*px);
        if !std::mem::replace(&mut self.seen, true) {
            self.mark = x;
        }
        let recent = |t: &&Duration| now.saturating_sub(**t) < WINDOW;
        let spent = self.rises.iter().flatten().filter(recent).count();
        let mut changed = false;
        if self.up {
            self.mark = self.mark.max(x);
            if self.mark - x >= SWING {
                if spent >= FLASHES {
                    // It may not fall either: so a key that is dark always has a flash left for its own press.
                    // In its new hue: an old white held low is grey.
                    let hue = if x < NEARLY_BLACK { self.last } else { *px };
                    *px = at_value(hue, self.mark - (SWING - 1));
                    changed = true;
                } else {
                    (self.up, self.mark) = (false, x);
                }
            }
        } else {
            self.mark = self.mark.min(x);
            if x - self.mark >= SWING {
                let own = self
                    .pressed
                    .is_some_and(|at| now.saturating_sub(at) < ANSWER);
                // The last flash of the second is kept for the key's own press.
                if spent >= FLASHES - usize::from(!own) {
                    *px = at_value(*px, self.mark + (SWING - 1));
                    changed = true;
                } else {
                    self.rises.rotate_left(1);
                    self.rises[FLASHES - 1] = Some(now);
                    (self.up, self.mark) = (true, x);
                }
            }
        }
        self.last = *px;
        changed
    }
}

#[cfg(test)]
thread_local! {
    /// Key frames changed on this thread: how much the strobe tests lean on the limiter.
    pub(crate) static CHANGED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The limit for a whole board: one [`Limiter`] per frame slot. It is made for one layout: a new layout needs a
/// new compositor.
#[derive(Default)]
pub(crate) struct Limiters(Vec<Limiter>);

impl Limiters {
    /// Limits `frame`. True while a key is held back: render again, even if no effect asks for it.
    pub(crate) fn limit(&mut self, ctx: &FrameCtx, frame: &mut [Rgb]) -> bool {
        if self.0.len() != frame.len() {
            self.0.clear();
            self.0.resize_with(frame.len(), Limiter::default);
        }
        for ev in ctx.input.iter().filter(|ev| ev.state == KeyState::Down) {
            for (limiter, key) in self.0.iter_mut().zip(ctx.keys) {
                if key.base() == ev.key.base() {
                    limiter.pressed = Some(ctx.t);
                }
            }
        }
        let mut held = false;
        for (px, limiter) in frame.iter_mut().zip(&mut self.0) {
            let changed = limiter.limit(px, ctx.t);
            #[cfg(test)]
            CHANGED.set(CHANGED.get() + usize::from(changed));
            held |= changed;
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::ms;

    const RED: Rgb = Rgb::new(255, 0, 0);
    const OFF: Rgb = Rgb::BLACK;

    /// Shows `c` at `at` ms: what comes out, and whether the limiter wants another frame.
    fn show(key: &mut Limiter, at: u64, c: Rgb) -> (Rgb, bool) {
        let mut px = c;
        let held = key.limit(&mut px, ms(at));
        (px, held)
    }

    #[test]
    fn the_third_flash_of_a_second_is_the_presses_own() {
        let mut key = Limiter::default();
        show(&mut key, 0, OFF);
        for at in [10, 200] {
            assert_eq!(show(&mut key, at, RED), (RED, false));
            assert_eq!(show(&mut key, at + 50, OFF), (OFF, false));
        }
        // Red is dim to the eye and counts all the same.
        assert_eq!(show(&mut key, 400, RED), (Rgb::new(101, 0, 0), true));
        key.pressed = Some(ms(450));
        assert_eq!(show(&mut key, 500, RED), (RED, false));
        // Three are spent: it may not fall by a flash, and keeps its colour.
        assert_eq!(show(&mut key, 600, OFF), (Rgb::new(154, 0, 0), true));
        assert_eq!(
            show(&mut key, 700, Rgb::new(200, 0, 0)).0,
            Rgb::new(200, 0, 0)
        );
        // The first is a second old: it lets go.
        assert_eq!(show(&mut key, 1011, OFF), (OFF, false));
        // Two are left in the second: the next rise is the press's alone.
        assert!(show(&mut key, 1100, RED).1);
        key.pressed = Some(ms(1105));
        assert_eq!(show(&mut key, 1110, RED), (RED, false));
    }

    #[test]
    fn a_held_level_takes_the_new_hue_unless_it_is_nearly_black() {
        let mut key = Limiter::default();
        show(&mut key, 0, OFF);
        key.pressed = Some(ms(0));
        for at in [10, 100] {
            show(&mut key, at, Rgb::WHITE);
            show(&mut key, at + 20, OFF);
        }
        key.pressed = Some(ms(200));
        assert!(!show(&mut key, 200, Rgb::WHITE).1);
        // Three are spent.
        assert_eq!(
            show(&mut key, 300, Rgb::new(0, 0, 60)),
            (Rgb::new(0, 0, 154), true)
        );
        assert_eq!(
            show(&mut key, 400, Rgb::new(0, 0, 9)),
            (Rgb::new(0, 0, 154), true)
        );
    }

    #[test]
    fn a_change_under_the_swing_is_left_alone() {
        let mut key = Limiter::default();
        let (low, high) = (Rgb::new(0, 0, 100), Rgb::new(0, 0, 201));
        for at in 0..100 {
            let c = if at % 2 == 0 { low } else { high };
            assert_eq!(show(&mut key, at * 16, c), (c, false));
        }
    }

    #[test]
    fn a_press_answers_only_for_a_short_while() {
        let mut key = Limiter::default();
        show(&mut key, 0, OFF);
        for at in [10, 100] {
            show(&mut key, at, RED);
            show(&mut key, at + 20, OFF);
        }
        key.pressed = Some(ms(200));
        assert!(show(&mut key, 400, RED).1, "too late to be the answer");
    }
}
