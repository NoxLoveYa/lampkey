//! The key presses a reactive scene still draws something for: where and when, no more. A scene drops each
//! one with [`Presses::retain`] as soon as its light is gone.

use std::time::Duration;

use led_core::{KeyId, KeyState};

use super::space::key_pos;
use crate::FrameCtx;

pub(crate) struct Press {
    /// Key units.
    pub pos: [f32; 2],
    /// When it went down.
    pub at: Duration,
    /// When it came up; `None` while held.
    pub released: Option<Duration>,
    /// To match the release.
    key: KeyId,
}

pub(crate) struct Presses {
    /// Oldest first.
    list: Vec<Press>,
    cap: usize,
}

impl Presses {
    /// At most `cap` presses; a new one beyond that drops the oldest.
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            list: Vec::with_capacity(cap),
            cap,
        }
    }

    /// Takes this frame's key events. `on_event` is called with the key's position for each press and
    /// release: one call per physical key, a segmented space bar included.
    pub(crate) fn take(&mut self, ctx: &FrameCtx, mut on_event: impl FnMut([f32; 2], KeyState)) {
        for ev in ctx.input {
            let Some(pos) = key_pos(ctx, ev.key) else {
                continue;
            };
            let key = ev.key.base();
            match ev.state {
                KeyState::Down => {
                    if self.list.len() >= self.cap && !self.list.is_empty() {
                        self.list.remove(0);
                    }
                    if self.cap > 0 {
                        self.list.push(Press {
                            pos,
                            at: ev.t,
                            released: None,
                            key,
                        });
                    }
                }
                KeyState::Up => {
                    if let Some(press) = self
                        .list
                        .iter_mut()
                        .rev()
                        .find(|p| p.key == key && p.released.is_none())
                    {
                        press.released = Some(ev.t);
                    }
                }
            }
            on_event(pos, ev.state);
        }
    }

    pub(crate) fn retain(&mut self, keep: impl FnMut(&Press) -> bool) {
        self.list.retain(keep);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Press> {
        self.list.iter()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{down, grid, ms, up};

    #[test]
    fn keeps_position_and_times_up_to_its_cap() {
        let g = grid(1, 4);
        let mut p = Presses::new(2);
        let events = [
            down(0, ms(1)),
            down(1, ms(2)),
            up(1, ms(3)),
            down(3, ms(4)),
            down(99, ms(5)), // not on the board
        ];
        let mut seen = Vec::new();
        p.take(&g.ctx(ms(5), ms(0), &events), |pos, state| {
            seen.push((pos[0], state));
        });
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[2], (1.5, KeyState::Up));
        let kept: Vec<_> = p.iter().map(|p| (p.pos[0], p.at, p.released)).collect();
        assert_eq!(kept, [(1.5, ms(2), Some(ms(3))), (3.5, ms(4), None)]);
        p.retain(|p| p.released.is_none());
        assert_eq!(p.iter().count(), 1);
        p.retain(|_| false);
        assert!(p.is_empty());
    }
}
