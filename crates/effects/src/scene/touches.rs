//! The presses a reactive scene still draws, with how long each key was held and how crowded the typing was.

use std::time::Duration;

use led_core::KeyState;

use super::{
    noise::hash,
    space::{key_pos, positions},
};
use crate::{FrameCtx, Next, builtin::next_frame};

/// Presses closer together than this make each other smaller.
const CROWD: Duration = Duration::from_millis(500);

/// The key events of this frame, on the board in key units. The position is the LED nearest to the middle of
/// the key, so a point of light drawn there always lands on one.
pub(crate) fn events<'a>(
    ctx: &'a FrameCtx<'a>,
) -> impl Iterator<Item = ([f32; 2], KeyState, Duration)> + 'a {
    ctx.input.iter().filter_map(|ev| {
        let middle = key_pos(ctx, ev.key)?;
        let pos = ctx
            .keys
            .iter()
            .zip(positions(ctx))
            .filter(|(k, _)| k.base() == ev.key.base())
            .map(|(_, pos)| pos)
            .min_by(|&a, &b| distance(a, middle).total_cmp(&distance(b, middle)))?;
        Some((pos, ev.state, ev.t))
    })
}

pub(crate) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(crate) fn mix(a: [f32; 2], b: [f32; 2], f: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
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
    /// At most `cap` presses (one at least); a new one beyond that drops the oldest.
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            list: Vec::with_capacity(cap),
            cap,
            count: 0,
        }
    }

    pub(crate) fn take(&mut self, ctx: &FrameCtx) {
        for (pos, state, t) in events(ctx) {
            match state {
                KeyState::Down => {
                    let near = |p: &&Touch| t.saturating_sub(p.at) < CROWD;
                    let crowd = self.list.iter().filter(near).count();
                    let from = self.list.last().map(|p| p.pos);
                    if self.list.len() >= self.cap {
                        self.list.remove(0);
                    }
                    self.list.push(Touch {
                        pos,
                        from,
                        room: 1.0 / (1.0 + 0.2 * crowd as f32),
                        order: self.count,
                        at: t,
                        released: None,
                    });
                    self.count = self.count.wrapping_add(1);
                }
                KeyState::Up => {
                    let down = |p: &&mut Touch| p.pos == pos && p.released.is_none();
                    if let Some(touch) = self.list.iter_mut().rev().find(down) {
                        touch.released = Some(t);
                    }
                }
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
    use crate::testing::{bar_grid, down, grid, ms, named, up};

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
    fn an_event_lands_on_an_led_of_its_key() {
        let g = bar_grid(true);
        let input = [named(led_core::KeyId::Space, KeyState::Down, ms(0))];
        let ctx = g.ctx(ms(0), ms(0), &input);
        assert_eq!(events(&ctx).next().unwrap().0, [2.5, 1.5]);
    }
}
