//! One stream of key events from two kinds of source: Raw Input, and the keyboards' own key interfaces
//! (`vendor_keys`). A key is down while any source holds it, and only the change of that is passed on.
//!
//! A board with an open interface sends each press twice. Its Raw Input press is dropped while the board holds the
//! key, or when the board reported a press whose copy has not come yet. Nothing is remembered for longer: a key the
//! interface stops reporting (another profile, an advanced key) keeps arriving through Raw Input. Releases are never
//! dropped; one for a key Raw Input does not hold is nothing anyway.

use std::collections::BTreeSet;

use led_core::{KeyId, KeyState};

use crate::{raw_input::KeyTracker, system_events::UsbId};

#[derive(Debug)]
struct Board {
    id: u32,
    usb: UsbId,
    down: BTreeSet<KeyId>,
    /// Pressed on the board, its Raw Input copy not seen yet. It may never come (an elevated window).
    owed: BTreeSet<KeyId>,
    /// Presses whose Raw Input copy was dropped, until its release: its repeats are dropped too.
    swallowed: BTreeSet<KeyId>,
}

impl Board {
    /// Whether a Raw Input press of `key` from this board is a copy.
    fn expects(&self, key: KeyId) -> bool {
        [&self.down, &self.owed, &self.swallowed]
            .iter()
            .any(|keys| keys.contains(&key))
    }
}

#[derive(Debug, Default)]
pub struct KeyMerge {
    raw: KeyTracker,
    boards: Vec<Board>,
}

impl KeyMerge {
    /// A board's interface was opened. `id` names it in [`Self::board`] and [`Self::close`].
    pub fn open(&mut self, id: u32, usb: UsbId) {
        self.boards.push(Board {
            id,
            usb,
            down: BTreeSet::new(),
            owed: BTreeSet::new(),
            swallowed: BTreeSet::new(),
        });
    }

    /// The interface is gone. Returns the keys that are up now because of it.
    pub fn close(&mut self, id: u32) -> Vec<KeyId> {
        let Some(at) = self.boards.iter().position(|b| b.id == id) else {
            return Vec::new();
        };
        let board = self.boards.remove(at);
        board
            .down
            .into_iter()
            .filter(|&k| !self.is_down(k))
            .collect()
    }

    /// A Raw Input make or break. `from` gives the USB ids of the keyboard it came from, and is asked only when a
    /// board may have reported this press.
    pub fn raw(
        &mut self,
        key: KeyId,
        vkey: u16,
        is_break: bool,
        from: impl FnOnce() -> Option<UsbId>,
    ) -> Option<KeyState> {
        if is_break {
            for board in &mut self.boards {
                board.swallowed.remove(&key);
            }
        } else if self.boards.iter().any(|b| b.expects(key))
            && let Some(usb) = from()
            && let Some(board) = self
                .boards
                .iter_mut()
                .find(|b| b.usb == usb && b.expects(key))
        {
            // A repeat of a dropped press changes nothing; the first copy settles what was owed.
            if board.owed.remove(&key) || board.down.contains(&key) {
                board.swallowed.insert(key);
            }
            return None;
        }
        let was = self.is_down(key);
        match self.raw.update(key, vkey, is_break)? {
            KeyState::Down => (!was).then_some(KeyState::Down),
            KeyState::Up => (!self.is_down(key)).then_some(KeyState::Up),
        }
    }

    /// A key went down or up on a board's interface.
    pub fn board(&mut self, id: u32, key: KeyId, down: bool) -> Option<KeyState> {
        let was = self.is_down(key);
        let raw_holds = self.raw.holds(key);
        // A change still on its way from a closed interface finds no board.
        let board = self.boards.iter_mut().find(|b| b.id == id)?;
        if down {
            if !raw_holds && !board.swallowed.contains(&key) {
                board.owed.insert(key);
            }
            board.down.insert(key);
        } else {
            board.down.remove(&key);
        }
        match (was, self.is_down(key)) {
            (false, true) => Some(KeyState::Down),
            (true, false) => Some(KeyState::Up),
            _ => None,
        }
    }

    /// [`KeyTracker::release_missing`], but a key a board still reports stays down.
    pub fn release_missing(&mut self, held: impl Fn(u16) -> bool) -> Vec<KeyId> {
        let mut up = self.raw.release_missing(held);
        up.retain(|&k| !self.is_down(k));
        up
    }

    /// Forgets every key and board. Returns the keys that were down.
    pub fn clear(&mut self) -> Vec<KeyId> {
        let mut down: BTreeSet<KeyId> = self.raw.keys().collect();
        down.extend(self.boards.drain(..).flat_map(|b| b.down));
        self.raw.clear();
        down.into_iter().collect()
    }

    fn is_down(&self, key: KeyId) -> bool {
        self.raw.holds(key) || self.boards.iter().any(|b| b.down.contains(&key))
    }
}

#[cfg(test)]
mod tests {
    use KeyState::{Down, Up};

    use super::*;

    const WOOTING: UsbId = UsbId {
        vid: 0x31E3,
        pid: 0x1322,
    };
    const OTHER: UsbId = UsbId { vid: 1, pid: 2 };
    const W: KeyId = KeyId::KeyW;

    fn open() -> KeyMerge {
        let mut m = KeyMerge::default();
        m.open(1, WOOTING);
        m
    }

    fn make(m: &mut KeyMerge, from: UsbId) -> Option<KeyState> {
        m.raw(W, 0x57, false, || Some(from))
    }

    fn brk(m: &mut KeyMerge) -> Option<KeyState> {
        m.raw(W, 0x57, true, || {
            unreachable!("a release is not asked about")
        })
    }

    #[test]
    fn a_press_seen_by_both_counts_once_whichever_comes_first_or_ends_first() {
        for raw_ends_first in [true, false] {
            // The first press of a key may reach Raw Input first.
            let mut m = open();
            assert_eq!(make(&mut m, WOOTING), Some(Down));
            assert_eq!(m.board(1, W, true), None);
            if raw_ends_first {
                assert_eq!(brk(&mut m), None);
                assert_eq!(m.board(1, W, false), Some(Up));
            } else {
                assert_eq!(m.board(1, W, false), None);
                assert_eq!(brk(&mut m), Some(Up));
            }
            // Later ones are the interface's alone, also a tap that is over before Raw Input delivers it.
            assert_eq!(m.board(1, W, true), Some(Down));
            assert_eq!(m.board(1, W, false), Some(Up));
            assert_eq!(make(&mut m, WOOTING), None);
            assert_eq!(brk(&mut m), None);
        }
    }

    #[test]
    fn keys_the_interface_does_not_report_and_other_keyboards_keep_raw_input() {
        let mut m = open();
        // Nothing named yet: an advanced key, or a silent interface.
        assert_eq!(make(&mut m, WOOTING), Some(Down));
        assert_eq!(brk(&mut m), Some(Up));
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(make(&mut m, OTHER), Some(Down));
        assert_eq!(m.board(1, W, true), None, "already down");
        assert_eq!(m.board(1, W, false), None, "the other keyboard holds it");
        assert_eq!(brk(&mut m), Some(Up));
        // Injected input has no keyboard.
        assert_eq!(m.raw(W, 0x57, false, || None), Some(Down));
    }

    #[test]
    fn a_key_the_interface_stops_reporting_is_not_dead() {
        let mut m = open();
        m.board(1, W, true);
        m.board(1, W, false);
        make(&mut m, WOOTING);
        brk(&mut m); // the plain tap's own Raw Input copy
        assert_eq!(make(&mut m, WOOTING), Some(Down)); // now an advanced key
        assert_eq!(brk(&mut m), Some(Up));
    }

    #[test]
    fn a_late_repeat_of_a_press_is_not_counted_again() {
        let mut m = open();
        assert_eq!(m.board(1, W, true), Some(Down));
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(m.board(1, W, false), Some(Up));
        assert_eq!(make(&mut m, WOOTING), None, "the repeat");
        assert_eq!(brk(&mut m), None);
        assert_eq!(make(&mut m, WOOTING), Some(Down));
    }

    #[test]
    fn a_raw_input_copy_that_never_came_costs_one_press_at_most() {
        // Typed under an elevated window: no copy at all.
        let mut m = open();
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(make(&mut m, WOOTING), None, "taken for the missing copy");
        assert_eq!(brk(&mut m), None);
        assert_eq!(make(&mut m, WOOTING), Some(Down));

        // The copy came, but an elevated window took the focus before the release.
        let mut m = open();
        m.board(1, W, true);
        make(&mut m, WOOTING);
        m.board(1, W, false);
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(brk(&mut m), None);
        assert_eq!(make(&mut m, WOOTING), Some(Down));
    }

    #[test]
    fn closing_an_interface_releases_its_keys_and_raw_input_takes_over() {
        let mut m = open();
        m.board(1, W, true);
        assert_eq!(m.close(1), [W]);
        assert_eq!(m.board(1, W, true), None, "a change still on its way");
        assert_eq!(make(&mut m, WOOTING), Some(Down));
        assert_eq!(m.close(1), []);

        // A key Raw Input holds as well stays down.
        let mut m = open();
        make(&mut m, OTHER);
        m.board(1, W, true);
        assert_eq!(m.close(1), []);
        assert_eq!(brk(&mut m), Some(Up));
    }

    #[test]
    fn a_lock_releases_everything() {
        let mut m = open();
        make(&mut m, OTHER);
        m.board(1, W, true);
        m.board(1, KeyId::Space, true);
        assert_eq!(m.clear(), [W, KeyId::Space]);
        assert_eq!(m.board(1, W, false), None);
        assert_eq!(make(&mut m, WOOTING), Some(Down));
    }

    #[test]
    fn the_held_check_never_releases_a_key_the_interface_reports_down() {
        let mut m = open();
        m.board(1, W, true);
        assert_eq!(m.release_missing(|_| false), []);
        // Raw Input's release of the first press went to an elevated window.
        let mut m = open();
        make(&mut m, WOOTING);
        m.board(1, W, true);
        assert_eq!(m.release_missing(|_| false), []);
        assert_eq!(m.board(1, W, false), Some(Up));
        let mut m = open();
        make(&mut m, WOOTING);
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(m.release_missing(|_| false), [W]);
    }
}
