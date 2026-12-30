//! One stream of key events from two kinds of source: Raw Input, and the keyboards' own key interfaces
//! (`vendor_keys`). A key is down while any source holds it, and only the change of that is passed on. Raw Input's
//! makes and breaks are kept per keyboard, so one keyboard's release is not another's.
//!
//! A board with an open interface sends each press twice. Its Raw Input press is dropped while the board holds the
//! key, or when the board reported a press whose copy has not come yet. Nothing is remembered for longer: a key the
//! interface stops reporting (another profile, an advanced key) keeps arriving through Raw Input. Releases are never
//! dropped; one for a key Raw Input does not hold is nothing anyway.
//!
//! "Its" means the same physical device, not the same model. When Windows cannot tell the device, nothing is
//! dropped: at worst a tap that is over before Raw Input delivers it counts twice, but no press is lost.

use std::collections::{BTreeMap, BTreeSet};

use led_core::{KeyId, KeyState};

use crate::{
    physical_device::PhysicalDevice,
    raw_input::{KeyTracker, side_vkey},
};

#[derive(Debug)]
struct Board {
    id: u32,
    device: Option<PhysicalDevice>,
    down: BTreeSet<KeyId>,
    /// Pressed on the board, its Raw Input copy not seen yet. It may never come (an elevated window).
    owed: BTreeSet<KeyId>,
    /// Presses whose Raw Input copy was dropped, by the Raw Input device that sent it, until its release: its
    /// repeats are dropped too. With each the virtual key Windows knows it by, for the held check: that release may
    /// never come.
    swallowed: BTreeMap<(usize, KeyId), u16>,
}

impl Board {
    /// Whether a Raw Input press of `key` from this board's device is a copy.
    fn expects(&self, key: KeyId) -> bool {
        self.down.contains(&key) || self.owed.contains(&key)
    }
}

/// What Raw Input holds down for one of its devices.
#[derive(Debug, Default)]
struct RawKeyboard {
    /// `None` when not known, or not asked because no board was open.
    device: Option<PhysicalDevice>,
    keys: KeyTracker,
}

#[derive(Debug, Default)]
pub struct KeyMerge {
    /// By Raw Input device handle; 0 is injected input.
    raw: BTreeMap<usize, RawKeyboard>,
    boards: Vec<Board>,
}

impl KeyMerge {
    /// A board's interface was opened. `id` names it in [`Self::board`] and [`Self::close`].
    pub fn open(&mut self, id: u32, device: Option<PhysicalDevice>) {
        self.boards.push(Board {
            id,
            device,
            down: BTreeSet::new(),
            owed: BTreeSet::new(),
            swallowed: BTreeMap::new(),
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

    /// The Raw Input device `source` is gone: what it held is forgotten, so another with its handle starts afresh.
    /// Returns the keys that are up now because of it.
    pub fn remove(&mut self, source: usize) -> Vec<KeyId> {
        for board in &mut self.boards {
            board.swallowed.retain(|&(s, _), _| s != source);
        }
        let Some(keyboard) = self.raw.remove(&source) else {
            return Vec::new();
        };
        keyboard.keys.keys().filter(|&k| !self.is_down(k)).collect()
    }

    /// A Raw Input make or break of the Raw Input device `source`. `from` gives the physical device it came from,
    /// and is asked only for a new press while a board is open.
    pub fn raw(
        &mut self,
        key: KeyId,
        vkey: u16,
        is_break: bool,
        source: usize,
        from: impl FnOnce() -> Option<PhysicalDevice>,
    ) -> Option<KeyState> {
        let was = self.is_down(key);
        if is_break {
            for board in &mut self.boards {
                board.swallowed.remove(&(source, key));
            }
            self.raw.get_mut(&source)?.keys.update(key, vkey, true)?;
        } else {
            // A repeat changes nothing; the first copy of a dropped press settles what was owed.
            let dropped = |b: &&mut Board| b.swallowed.contains_key(&(source, key));
            if let Some(board) = self.boards.iter_mut().find(dropped) {
                board.owed.remove(&key);
                return None;
            }
            if self.raw.get(&source).is_some_and(|k| k.keys.holds(key)) {
                return None;
            }
            let device = if self.boards.is_empty() { None } else { from() };
            let copy = |b: &&mut Board| device.is_some() && b.device == device && b.expects(key);
            if let Some(board) = self.boards.iter_mut().find(copy) {
                board.owed.remove(&key);
                board.swallowed.insert((source, key), side_vkey(key, vkey));
                return None;
            }
            let keyboard = self.raw.entry(source).or_default();
            keyboard.device = device;
            keyboard.keys.update(key, vkey, false);
        }
        self.change(key, was)
    }

    /// A key went down or up on a board's interface.
    pub fn board(&mut self, id: u32, key: KeyId, down: bool) -> Option<KeyState> {
        let was = self.is_down(key);
        // A change still on its way from a closed interface finds no board.
        let board = self.boards.iter_mut().find(|b| b.id == id)?;
        if down {
            // Raw Input may have delivered this press already: from this board, or from who knows which.
            let came = self
                .raw
                .values()
                .any(|k| k.keys.holds(key) && (k.device.is_none() || k.device == board.device));
            if !came && !board.swallowed.keys().any(|&(_, k)| k == key) {
                board.owed.insert(key);
            }
            board.down.insert(key);
        } else {
            board.down.remove(&key);
        }
        self.change(key, was)
    }

    /// The keys Raw Input holds down, those of dropped copies included: the ones [`Self::release_missing`] asks
    /// about.
    pub fn raw_keys(&self) -> impl Iterator<Item = KeyId> {
        let kept = self.raw.values().flat_map(|k| k.keys.keys());
        let dropped = self.boards.iter().flat_map(|b| b.swallowed.keys());
        kept.chain(dropped.map(|&(_, key)| key))
    }

    /// [`KeyTracker::release_missing`], but a key a board still reports stays down. A dropped copy is forgotten by
    /// the same rule, or the next press Raw Input alone hears would be taken for its repeat.
    pub fn release_missing(&mut self, held: impl Fn(u16) -> bool) -> Vec<KeyId> {
        let mut up: BTreeSet<KeyId> = self
            .raw
            .values_mut()
            .flat_map(|k| k.keys.release_missing(&held))
            .collect();
        for Board {
            down, swallowed, ..
        } in &mut self.boards
        {
            swallowed.retain(|&(_, key), &mut vkey| down.contains(&key) || held(vkey));
        }
        up.retain(|&k| !self.is_down(k));
        up.into_iter().collect()
    }

    pub fn any_down(&self) -> bool {
        self.raw.values().any(|k| k.keys.keys().next().is_some())
            || self.boards.iter().any(|b| !b.down.is_empty())
    }

    /// Whether Windows says that a key which is down is held. It can speak only for those Raw Input brought, also
    /// as the dropped copy of a board's press.
    pub fn confirmed(&self, held: impl Fn(u16) -> bool) -> bool {
        let raw = self.raw.values().flat_map(|k| k.keys.vkeys());
        let copies = self.boards.iter().flat_map(|b| {
            let still = b.swallowed.iter().filter(|((_, k), _)| b.down.contains(k));
            still.map(|(_, &vkey)| vkey)
        });
        raw.chain(copies).any(held)
    }

    /// Forgets every key and board. Returns the keys that were down.
    pub fn clear(&mut self) -> Vec<KeyId> {
        let mut down: BTreeSet<KeyId> = self.raw.values().flat_map(|k| k.keys.keys()).collect();
        down.extend(self.boards.drain(..).flat_map(|b| b.down));
        self.raw.clear();
        down.into_iter().collect()
    }

    /// What to pass on about `key`, which was down or not before a source changed.
    fn change(&self, key: KeyId, was: bool) -> Option<KeyState> {
        match (was, self.is_down(key)) {
            (false, true) => Some(KeyState::Down),
            (true, false) => Some(KeyState::Up),
            _ => None,
        }
    }

    fn is_down(&self, key: KeyId) -> bool {
        self.raw.values().any(|k| k.keys.holds(key))
            || self.boards.iter().any(|b| b.down.contains(&key))
    }
}

#[cfg(test)]
mod tests {
    use KeyState::{Down, Up};

    use super::*;

    /// Two boards of one model, and another keyboard.
    const WOOTING: PhysicalDevice = 1;
    const TWIN: PhysicalDevice = 2;
    const OTHER: PhysicalDevice = 3;
    const W: KeyId = KeyId::KeyW;

    fn open() -> KeyMerge {
        let mut m = KeyMerge::default();
        m.open(1, Some(WOOTING));
        m
    }

    fn make(m: &mut KeyMerge, from: PhysicalDevice) -> Option<KeyState> {
        m.raw(W, 0x57, false, from as usize, || Some(from))
    }

    fn brk(m: &mut KeyMerge, from: PhysicalDevice) -> Option<KeyState> {
        m.raw(W, 0x57, true, from as usize, || {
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
                assert_eq!(brk(&mut m, WOOTING), None);
                assert_eq!(m.board(1, W, false), Some(Up));
            } else {
                assert_eq!(m.board(1, W, false), None);
                assert_eq!(brk(&mut m, WOOTING), Some(Up));
            }
            // Later ones are the interface's alone, also a tap that is over before Raw Input delivers it.
            assert_eq!(m.board(1, W, true), Some(Down));
            assert_eq!(m.board(1, W, false), Some(Up));
            assert_eq!(make(&mut m, WOOTING), None);
            assert_eq!(brk(&mut m, WOOTING), None);
        }
    }

    #[test]
    fn keys_the_interface_does_not_report_and_other_keyboards_keep_raw_input() {
        let mut m = open();
        // Nothing named yet: an advanced key, or a silent interface.
        assert_eq!(make(&mut m, WOOTING), Some(Down));
        assert_eq!(brk(&mut m, WOOTING), Some(Up));
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(make(&mut m, OTHER), Some(Down));
        assert_eq!(m.board(1, W, true), None, "already down");
        assert_eq!(m.board(1, W, false), None, "the other keyboard holds it");
        assert_eq!(brk(&mut m, OTHER), Some(Up));
        // Injected input has no keyboard.
        assert_eq!(m.raw(W, 0x57, false, 0, || None), Some(Down));
    }

    #[test]
    fn a_key_the_interface_stops_reporting_is_not_dead() {
        let mut m = open();
        m.board(1, W, true);
        m.board(1, W, false);
        make(&mut m, WOOTING);
        brk(&mut m, WOOTING); // the plain tap's own Raw Input copy
        assert_eq!(make(&mut m, WOOTING), Some(Down)); // now an advanced key
        assert_eq!(brk(&mut m, WOOTING), Some(Up));
    }

    #[test]
    fn a_late_repeat_of_a_press_is_not_counted_again() {
        let mut m = open();
        assert_eq!(m.board(1, W, true), Some(Down));
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(m.board(1, W, false), Some(Up));
        assert_eq!(make(&mut m, WOOTING), None, "the repeat");
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(make(&mut m, WOOTING), Some(Down));
    }

    #[test]
    fn a_raw_input_copy_that_never_came_costs_one_press_at_most() {
        // Typed under an elevated window: no copy at all.
        let mut m = open();
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(make(&mut m, WOOTING), None, "taken for the missing copy");
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(make(&mut m, WOOTING), Some(Down));

        // The copy came, but an elevated window took the focus before the release.
        let mut m = open();
        m.board(1, W, true);
        make(&mut m, WOOTING);
        m.board(1, W, false);
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(brk(&mut m, WOOTING), None);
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
        assert_eq!(brk(&mut m, OTHER), Some(Up));
    }

    #[test]
    fn a_removed_keyboard_releases_only_its_own_keys_and_its_handle_starts_afresh() {
        let mut m = open();
        make(&mut m, OTHER);
        make(&mut m, TWIN);
        assert_eq!(m.remove(OTHER as usize), [], "the other one holds it");
        assert_eq!(m.remove(TWIN as usize), [W]);
        // A press that was dropped as the board's copy, its release never seen.
        m.board(1, W, true);
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(m.remove(WOOTING as usize), [], "the board holds it");
        m.board(1, W, false);
        assert_eq!(make(&mut m, WOOTING), Some(Down));
    }

    #[test]
    fn two_boards_of_one_model_are_told_apart() {
        // Only one board's interface is open: the other's press is no copy of the first's.
        let mut m = open();
        assert_eq!(m.board(1, W, true), Some(Down));
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(make(&mut m, TWIN), None, "already down");
        assert_eq!(m.board(1, W, false), None, "the other board holds it");
        assert_eq!(brk(&mut m, TWIN), Some(Up));

        // Both are open, and the second one's press reaches Raw Input before its report.
        let mut m = open();
        m.open(2, Some(TWIN));
        m.board(1, W, true);
        make(&mut m, WOOTING);
        assert_eq!(make(&mut m, TWIN), None);
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(m.board(1, W, false), None, "the other board holds it");
        assert_eq!(m.board(2, W, true), None);
        assert_eq!(brk(&mut m, TWIN), None, "its interface still holds it");
        assert_eq!(m.board(2, W, false), Some(Up));
    }

    #[test]
    fn a_device_that_cannot_be_told_loses_no_press_and_leaves_no_key_down() {
        let mut m = KeyMerge::default();
        m.open(1, None);
        // Held on both sources: down until both let go.
        assert_eq!(m.board(1, W, true), Some(Down));
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(m.board(1, W, false), None);
        assert_eq!(brk(&mut m, WOOTING), Some(Up));
        // A press the board may not have reported is never dropped.
        m.board(1, W, true);
        m.board(1, W, false);
        assert_eq!(make(&mut m, TWIN), Some(Down));
        assert_eq!(brk(&mut m, TWIN), Some(Up));
    }

    #[test]
    fn windows_is_asked_about_every_held_key_it_has_heard_of() {
        let mut m = open();
        assert!(!m.any_down() && !m.confirmed(|_| true));
        // The board first: Raw Input's copy is dropped, and still names the key to Windows.
        m.board(1, W, true);
        assert!(m.any_down() && !m.confirmed(|_| true), "no copy yet");
        assert_eq!(make(&mut m, WOOTING), None);
        assert!(m.confirmed(|vkey| vkey == 0x57));
        assert!(!m.confirmed(|_| false));
        // The board let go: the copy left over says nothing.
        m.board(1, W, false);
        assert!(!m.any_down() && !m.confirmed(|_| true));
        make(&mut m, OTHER);
        assert!(m.any_down() && m.confirmed(|vkey| vkey == 0x57));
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

    /// The board reported first, so Raw Input's copy was dropped, and an elevated window took its release.
    #[test]
    fn a_dropped_copy_whose_release_was_lost_is_retired_by_the_held_check() {
        let mut m = open();
        m.board(1, W, true);
        assert_eq!(make(&mut m, WOOTING), None, "the copy");
        assert_eq!(m.release_missing(|_| false), [], "the board holds it");
        assert_eq!(m.board(1, W, false), Some(Up));
        // Windows still holds it: Raw Input's release is only late, and repeats are still dropped.
        assert_eq!(m.release_missing(|vkey| vkey == 0x57), []);
        assert_eq!(make(&mut m, WOOTING), None, "a repeat");
        assert!(m.raw_keys().eq([W]), "still to be asked about");
        assert_eq!(m.release_missing(|_| false), [], "it was up already");
        assert_eq!(m.raw_keys().count(), 0);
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
