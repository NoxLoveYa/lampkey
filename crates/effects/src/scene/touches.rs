//! The presses a reactive scene still draws, with how long each key was held and how crowded the typing was.

use std::time::Duration;

use led_core::{KeyId, KeyState};

use super::{noise::hash, space::events};
use crate::{FrameCtx, Next, builtin::next_frame};

/// Presses closer together than this make each other smaller.
const CROWD: Duration = Duration::from_millis(500);

/// Makes room for one more in a list that holds `cap`, oldest first: drops the oldest whose key is not held,
/// the oldest of all when every one is.
pub(crate) fn make_room<T>(list: &mut Vec<T>, cap: usize, held: impl Fn(&T) -> bool) {
    if list.len() >= cap && !list.is_empty() {
        let drop = list.iter().position(|p| !held(p)).unwrap_or(0);
        list.remove(drop);
    }
}

/// Seconds of scene time from `then` to `now`.
fn since(now: Duration, then: Duration, speed: f32) -> f32 {
    now.saturating_sub(then).as_secs_f32() * speed
}

/// One press a scene still draws.
pub(crate) struct Touch {
    /// Key units.
    pub pos: [f32; 2],
    /// The press before, when its light was still there.
    pub from: Option<[f32; 2]>,
    /// 1 for a lone press, smaller in fast typing: how much of the board it may take.
    pub room: f32,
    /// Counts the presses: picks a colour or a side in turn.
    pub order: u32,
    pub key: KeyId,
    at: Duration,
    released: Option<Duration>,
}

/// Seconds of scene time in the life of a [`Touch`].
#[derive(Clone, Copy)]
pub(crate) struct Times {
    pub age: f32,
    /// How long the key was down, or has been until now.
    pub held: f32,
    /// Since the release; `None` while held.
    pub gone: Option<f32>,
}

impl Touch {
    pub(crate) fn times(&self, now: Duration, speed: f32) -> Times {
        Times {
            age: since(now, self.at, speed),
            held: since(self.released.unwrap_or(now), self.at, speed),
            gone: self.released.map(|r| since(now, r, speed)),
        }
    }

    /// A random value of this press, `0.0..1.0`, another for each `n`.
    pub(crate) fn random(&self, n: i64) -> f32 {
        let spot = (self.pos[0] * 64.0 + self.pos[1] * 8192.0) as i64;
        hash(self.at.as_micros() as i64, spot, n)
    }
}

/// A bounded list of presses, oldest first. [`Touches::retain`] forgets each one when its light is gone.
pub(crate) struct Touches {
    list: Vec<Touch>,
    cap: usize,
    count: u32,
}

impl Touches {
    /// At most `cap` presses (one at least); a new one beyond that drops the oldest released one.
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            list: Vec::with_capacity(cap),
            cap,
            count: 0,
        }
    }

    pub(crate) fn take(&mut self, ctx: &FrameCtx) {
        for (ev, pos) in events(ctx) {
            let (key, t) = (ev.key.base(), ev.t);
            // A key is down once: a release ends its touch, and so does a second press without one.
            for touch in &mut self.list {
                if touch.key == key {
                    touch.released.get_or_insert(t);
                }
            }
            if ev.state == KeyState::Down {
                let near = |p: &&Touch| t.saturating_sub(p.at) < CROWD;
                let crowd = self.list.iter().filter(near).count();
                let from = self.list.last().map(|p| p.pos);
                make_room(&mut self.list, self.cap, |p| p.released.is_none());
                self.list.push(Touch {
                    pos,
                    from,
                    room: 1.0 / (1.0 + 0.2 * crowd as f32),
                    order: self.count,
                    key,
                    at: t,
                    released: None,
                });
                self.count = self.count.wrapping_add(1);
            }
        }
    }

    /// Keeps the held ones and those whose times pass `keep`.
    pub(crate) fn retain(&mut self, now: Duration, speed: f32, keep: impl Fn(Times) -> bool) {
        self.list.retain(|p| {
            let times = p.times(now, speed);
            times.gone.is_none() || keep(times)
        });
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Touch> {
        self.list.iter()
    }

    /// The next frame while there is something to draw, else a rest until a key event.
    pub(crate) fn next(&self, now: Duration) -> Next {
        if self.list.is_empty() {
            Next::OnInput
        } else {
            next_frame(now)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{down, grid, ms, up};

    #[test]
    fn touches_keep_the_last_key_the_room_and_the_release() {
        let g = grid(1, 4);
        let mut touches = Touches::new(2);
        let events = [
            down(0, ms(0)),
            up(0, ms(50)),
            down(2, ms(100)),
            down(3, ms(2000)),
            up(3, ms(2500)),
        ];
        touches.take(&g.ctx(ms(3000), ms(0), &events));
        let kept: Vec<_> = touches.iter().collect();
        assert_eq!(kept.len(), 2, "the cap drops the oldest");
        assert_eq!((kept[0].pos, kept[0].from), ([2.5, 0.5], Some([0.5, 0.5])));
        assert!(kept[0].room < 1.0 && kept[1].room == 1.0);
        assert_eq!((kept[0].order, kept[1].order), (1, 2));
        let times = kept[1].times(ms(3000), 2.0);
        assert_eq!((times.age, times.held, times.gone), (2.0, 1.0, Some(1.0)));
        assert_eq!(kept[0].times(ms(3000), 1.0).gone, None);
        // The held one stays however strict the test, and the scene goes on.
        touches.retain(ms(3000), 1.0, |_| false);
        assert_eq!(touches.iter().count(), 1);
        assert_ne!(touches.next(ms(3000)), Next::OnInput);
    }

    #[test]
    fn a_full_list_drops_released_presses_before_held_ones() {
        let g = grid(1, 4);
        let mut touches = Touches::new(2);
        let events = [
            down(0, ms(0)),
            down(1, ms(10)),
            up(1, ms(20)),
            down(2, ms(30)),
        ];
        touches.take(&g.ctx(ms(30), ms(0), &events));
        let kept: Vec<_> = touches.iter().map(|p| p.pos[0]).collect();
        assert_eq!(kept, [0.5, 2.5]);
    }

    #[test]
    fn a_key_pressed_twice_without_a_release_is_one_press() {
        let g = grid(1, 4);
        let mut touches = Touches::new(4);
        let events = [down(0, ms(0)), down(0, ms(10)), up(0, ms(20))];
        touches.take(&g.ctx(ms(20), ms(0), &events));
        touches.retain(ms(20), 1.0, |_| false);
        assert_eq!(touches.iter().count(), 0);
    }
}
