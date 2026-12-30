//! One stream of key events from two kinds of source: Raw Input, and the keyboards' own key interfaces
//! (`vendor_keys`). Raw Input tells the key a press types, its makes and breaks kept per keyboard, so one keyboard's
//! release is not another's. A board's interface tells the matrix place as well: its press is one of its own, apart
//! from any other that types the same, and carries that place. A board whose physical device Windows cannot tell
//! places nothing: its keys count with Raw Input's, a key being down while any of them holds it.
//!
//! A board with an open interface sends each press twice. Its Raw Input press is dropped while the board holds the
//! key, or when the board reported a press whose copy has not come yet. What was dropped stays dropped until its
//! release, also when the interface is closed meanwhile, so that its repeats are no new presses. Nothing else is
//! remembered for longer: a key the interface stops reporting (another profile, an advanced key) keeps arriving through
//! Raw Input. Releases are never dropped; one for a key Raw Input does not hold is nothing anyway. One make of Raw
//! Input is one press of a board at most: a second key that types the same is a press of its own.
//!
//! "Its" means the same physical device, not the same model. When Windows cannot tell the device, nothing is
//! dropped: at worst a tap that is over before Raw Input delivers it counts twice, but no press is lost.
//!
//! The copy may also come first. It would then pass as a press with no place, which lights the key it types, so while
//! places are wanted a press from a board whose reader is ready ([`KeyMerge::ready`]) is held back until the report
//! claims it, or until two ticks of [`KeyMerge::flush`] have passed: a key the interface does not report is that much
//! late. A board that has named no key is given up on after [`PATIENCE`] of those, until it names one.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
};

use led_core::{KeyId, KeyPress, KeyState, Place};

use crate::{
    physical_device::PhysicalDevice,
    raw_input::{KeyTracker, side_vkey},
};

/// How many presses may wait in vain for a board that has named no key.
const PATIENCE: u8 = 4;

/// A plain key down on a board's interface.
#[derive(Debug, Clone, Copy)]
struct Down {
    key: KeyId,
    /// It is a press of its own, with its place. Else it counts with Raw Input's.
    placed: bool,
}

#[derive(Debug)]
struct Board {
    id: u32,
    device: Option<PhysicalDevice>,
    /// The USB vendor and product ids Windows names it by.
    usb: (u16, u16),
    /// The keys down, by matrix place.
    down: BTreeMap<(u8, u8), Down>,
    /// Pressed on the board, its Raw Input copy not seen yet. It may never come (an elevated window).
    owed: BTreeSet<KeyId>,
    /// Presses whose Raw Input copy was dropped, by the Raw Input device that sent it, until its release: its
    /// repeats are dropped too. With each the virtual key Windows knows it by, for the held check: that release may
    /// never come.
    swallowed: BTreeMap<(usize, KeyId), u16>,
    /// For how many more presses that it does not report it is waited for: none before its reader is ready, then
    /// [`PATIENCE`]. `None`: it has named a key, and is waited for every time.
    patience: Option<u8>,
}

impl Board {
    fn holds(&self, key: KeyId) -> bool {
        self.down.values().any(|d| d.key == key)
    }

    /// Whether a Raw Input press of `key` from this board's device is a copy.
    fn expects(&self, key: KeyId) -> bool {
        self.holds(key) || self.owed.contains(&key)
    }

    fn press(&self, cell: (u8, u8), key: KeyId) -> KeyPress {
        let at = Some(Place {
            reader: self.id,
            board: self.usb,
            cell,
        });
        KeyPress { key, at }
    }
}

/// What Raw Input holds down for one of its devices.
#[derive(Debug, Default)]
struct RawKeyboard {
    /// `None` when not known, or not asked because no board was open.
    device: Option<PhysicalDevice>,
    keys: KeyTracker,
    /// The keys down whose make is a board's press already: it is no other's.
    matched: BTreeSet<KeyId>,
}

/// A Raw Input press that waits for its board's report.
#[derive(Debug)]
struct Waiting {
    source: usize,
    device: PhysicalDevice,
    key: KeyId,
    vkey: u16,
    /// Its release has come already.
    released: bool,
    /// One tick has passed.
    ripe: bool,
}

#[derive(Debug, Default)]
pub struct KeyMerge {
    /// By Raw Input device handle; 0 is injected input.
    raw: BTreeMap<usize, RawKeyboard>,
    boards: Vec<Board>,
    waiting: Vec<Waiting>,
    /// Dropped copies whose board's interface was closed before their release, as in `Board::swallowed`.
    orphaned: BTreeMap<(usize, KeyId), u16>,
}

impl KeyMerge {
    /// A board's interface was opened. `id` names it in [`Self::board`] and [`Self::close`].
    pub fn open(&mut self, id: u32, device: Option<PhysicalDevice>, usb: (u16, u16)) {
        self.boards.push(Board {
            id,
            device,
            usb,
            down: BTreeMap::new(),
            owed: BTreeSet::new(),
            swallowed: BTreeMap::new(),
            patience: Some(0),
        });
    }

    /// The reader of the interface `id` has read that no plain key is down: it reports the next press.
    pub fn ready(&mut self, id: u32) {
        let unready = |b: &&mut Board| b.id == id && b.patience == Some(0);
        if let Some(board) = self.boards.iter_mut().find(unready) {
            board.patience = Some(PATIENCE);
        }
    }

    /// The interface is gone. Returns the presses that are up now because of it.
    pub fn close(&mut self, id: u32) -> Vec<KeyPress> {
        let Some(at) = self.boards.iter().position(|b| b.id == id) else {
            return Vec::new();
        };
        let mut board = self.boards.remove(at);
        self.orphaned.append(&mut board.swallowed);
        let up = board.down.iter().filter_map(|(&cell, down)| {
            if down.placed {
                Some(board.press(cell, down.key))
            } else {
                (!self.is_down(down.key)).then_some(down.key.into())
            }
        });
        up.collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// The Raw Input device `source` is gone: what it held is forgotten, so another with its handle starts afresh.
    /// Returns the keys that are up now because of it.
    pub fn remove(&mut self, source: usize) -> Vec<KeyId> {
        for board in &mut self.boards {
            board.swallowed.retain(|&(s, _), _| s != source);
        }
        self.waiting.retain(|w| w.source != source);
        self.orphaned.retain(|&(s, _), _| s != source);
        let Some(keyboard) = self.raw.remove(&source) else {
            return Vec::new();
        };
        keyboard.keys.keys().filter(|&k| !self.is_down(k)).collect()
    }

    /// A Raw Input make or break of the Raw Input device `source`. `from` gives the physical device it came from,
    /// and is asked only for a new press while a board is open. `placing`: places are wanted, so a press may wait
    /// for its board (see [`Self::waits`]).
    pub fn raw(
        &mut self,
        key: KeyId,
        vkey: u16,
        is_break: bool,
        source: usize,
        from: impl FnOnce() -> Option<PhysicalDevice>,
        placing: bool,
    ) -> Option<(KeyPress, KeyState)> {
        let same = |w: &Waiting| w.source == source && w.key == key;
        if is_break {
            // Only the latest of those that wait can still be down.
            if let Some(waiting) = self.waiting.iter_mut().find(|w| same(w) && !w.released) {
                waiting.released = true;
                return None;
            }
            self.orphaned.remove(&(source, key));
            for board in &mut self.boards {
                board.swallowed.remove(&(source, key));
            }
            return self.hear(source, key, vkey, true);
        }
        match self.waiting.iter().rfind(|w| same(w)) {
            // A repeat.
            Some(waiting) if !waiting.released => return None,
            // Another tap: it goes out, or is claimed, after the ones before it.
            Some(&Waiting { device, .. }) => {
                self.wait(source, device, key, vkey);
                return None;
            }
            None => {}
        }
        if self.orphaned.contains_key(&(source, key)) {
            return None;
        }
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
        let waited_for = |b: &Board| b.device == device && b.patience != Some(0);
        if let Some(device) = device.filter(|_| placing && self.boards.iter().any(waited_for)) {
            self.wait(source, device, key, vkey);
            return None;
        }
        self.raw.entry(source).or_default().device = device;
        self.hear(source, key, vkey, false)
    }

    fn wait(&mut self, source: usize, device: PhysicalDevice, key: KeyId, vkey: u16) {
        self.waiting.push(Waiting {
            source,
            device,
            key,
            vkey,
            released: false,
            ripe: false,
        });
    }

    /// Whether a press waits for its board: [`Self::flush`] has to be called.
    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// A tick: the presses that have waited since the one before go out as Raw Input's own.
    pub fn flush(&mut self) -> Vec<(KeyPress, KeyState)> {
        let (go, mut stay): (Vec<_>, Vec<_>) = mem::take(&mut self.waiting)
            .into_iter()
            .partition(|w| w.ripe);
        stay.iter_mut().for_each(|w| w.ripe = true);
        self.waiting = stay;
        let mut out = Vec::new();
        for w in go {
            for board in &mut self.boards {
                if let Some(left) = &mut board.patience
                    && board.device == Some(w.device)
                {
                    *left = left.saturating_sub(1);
                }
            }
            self.raw.entry(w.source).or_default().device = Some(w.device);
            out.extend(self.hear(w.source, w.key, w.vkey, false));
            if w.released {
                out.extend(self.hear(w.source, w.key, w.vkey, true));
            }
        }
        out
    }

    /// A make or break as Raw Input's own.
    fn hear(
        &mut self,
        source: usize,
        key: KeyId,
        vkey: u16,
        is_break: bool,
    ) -> Option<(KeyPress, KeyState)> {
        let was = self.is_down(key);
        let keyboard = self.raw.get_mut(&source)?;
        keyboard.keys.update(key, vkey, is_break)?;
        if is_break {
            keyboard.matched.remove(&key);
        }
        self.change(key, was)
    }

    /// The key at the matrix place `cell` went down or up on a board's interface; `key` is what it types.
    pub fn board(
        &mut self,
        id: u32,
        cell: (u8, u8),
        key: KeyId,
        down: bool,
    ) -> Option<(KeyPress, KeyState)> {
        // A change still on its way from a closed interface finds no board.
        let at = self.boards.iter().position(|b| b.id == id)?;
        if !down {
            let held = *self.boards[at].down.get(&cell)?;
            let was = self.is_down(held.key);
            self.boards[at].down.remove(&cell);
            return if held.placed {
                Some((self.boards[at].press(cell, held.key), KeyState::Up))
            } else {
                self.change(held.key, was)
            };
        }
        let was = self.is_down(key);
        let device = self.boards[at].device;
        let waited = self
            .waiting
            .iter()
            .position(|w| w.key == key && Some(w.device) == device)
            .map(|i| self.waiting.remove(i));
        // Raw Input may have delivered this press already: from this board, or from who knows which. `held`: it holds
        // the key, so no copy is to come. `came`: with a make that is no other press of a board, which makes it this one.
        let (mut held, mut came) = (false, false);
        if waited.is_none() {
            for keyboard in self.raw.values_mut() {
                let near = keyboard.device.is_none() || keyboard.device == device;
                if near && keyboard.keys.holds(key) {
                    held = true;
                    came = came || keyboard.matched.insert(key);
                }
            }
        }
        let dropped = |&(_, k): &(usize, KeyId)| k == key;
        let orphaned = self.orphaned.keys().any(dropped);
        let board = &mut self.boards[at];
        board.patience = None;
        match waited {
            Some(w) if !w.released => {
                board
                    .swallowed
                    .insert((w.source, key), side_vkey(key, w.vkey));
            }
            Some(_) => {}
            None => {
                if !held && !orphaned && !board.swallowed.keys().any(dropped) {
                    board.owed.insert(key);
                }
            }
        }
        // One that went out without a place stays without: a second press would count it twice.
        let placed = device.is_some() && !came;
        if board.down.insert(cell, Down { key, placed }).is_some() {
            return None;
        }
        if placed {
            Some((board.press(cell, key), KeyState::Down))
        } else {
            self.change(key, was)
        }
    }

    /// The keys Raw Input holds down, those of dropped copies included: the ones [`Self::release_missing`] asks
    /// about.
    pub fn raw_keys(&self) -> impl Iterator<Item = KeyId> {
        let kept = self.raw.values().flat_map(|k| k.keys.keys());
        let dropped = self.boards.iter().flat_map(|b| b.swallowed.keys());
        kept.chain(dropped.chain(self.orphaned.keys()).map(|&(_, key)| key))
    }

    /// [`KeyTracker::release_missing`], but a key a board still reports stays down. A dropped copy is forgotten by
    /// the same rule, or the next press Raw Input alone hears would be taken for its repeat.
    pub fn release_missing(&mut self, held: impl Fn(u16) -> bool) -> Vec<KeyId> {
        let mut up = BTreeSet::new();
        for RawKeyboard { keys, matched, .. } in self.raw.values_mut() {
            up.extend(keys.release_missing(&held));
            matched.retain(|&key| keys.holds(key));
        }
        self.orphaned.retain(|_, &mut vkey| held(vkey));
        for Board {
            down, swallowed, ..
        } in &mut self.boards
        {
            swallowed
                .retain(|&(_, key), &mut vkey| down.values().any(|d| d.key == key) || held(vkey));
        }
        up.retain(|&k| !self.is_down(k));
        up.into_iter().collect()
    }

    pub fn any_down(&self) -> bool {
        self.raw.values().any(|k| k.keys.keys().next().is_some())
            || self.boards.iter().any(|b| !b.down.is_empty())
            || self.waiting.iter().any(|w| !w.released)
    }

    /// Whether Windows says that a key which is down is held. It can speak only for those Raw Input brought, also
    /// as the dropped copy of a board's press.
    pub fn confirmed(&self, held: impl Fn(u16) -> bool) -> bool {
        let raw = self.raw.values().flat_map(|k| k.keys.vkeys());
        let copies = self.boards.iter().flat_map(|b| {
            let still = b.swallowed.iter().filter(|((_, k), _)| b.holds(*k));
            still.map(|(_, &vkey)| vkey)
        });
        raw.chain(copies).any(held)
    }

    /// Forgets every key and board. Returns the presses that were down.
    pub fn clear(&mut self) -> Vec<KeyPress> {
        let raw = self.raw.values().flat_map(|k| k.keys.keys());
        let mut down: BTreeSet<KeyPress> = raw.map(KeyPress::from).collect();
        for board in self.boards.drain(..) {
            down.extend(board.down.iter().map(|(&cell, d)| {
                if d.placed {
                    board.press(cell, d.key)
                } else {
                    d.key.into()
                }
            }));
        }
        self.raw.clear();
        self.waiting.clear();
        self.orphaned.clear();
        down.into_iter().collect()
    }

    /// What to pass on about `key`, which was down or not before a source changed.
    fn change(&self, key: KeyId, was: bool) -> Option<(KeyPress, KeyState)> {
        let state = match (was, self.is_down(key)) {
            (false, true) => KeyState::Down,
            (true, false) => KeyState::Up,
            _ => return None,
        };
        Some((key.into(), state))
    }

    /// Whether `key` is down as a press with no place.
    fn is_down(&self, key: KeyId) -> bool {
        let unplaced = |d: &Down| !d.placed && d.key == key;
        self.raw.values().any(|k| k.keys.holds(key))
            || self.boards.iter().any(|b| b.down.values().any(unplaced))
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
    const USB: (u16, u16) = (0x31E3, 0x1340);
    /// Where `W` sits on a board.
    const AT: (u8, u8) = (2, 2);

    type Told = Option<(KeyPress, KeyState)>;

    fn open() -> KeyMerge {
        let mut m = KeyMerge::default();
        m.open(1, Some(WOOTING), USB);
        m
    }

    /// `W` as pressed at `cell` on the board of the reader `reader`.
    fn placed(reader: u32, cell: (u8, u8)) -> KeyPress {
        let at = Some(Place {
            reader,
            board: USB,
            cell,
        });
        KeyPress { key: W, at }
    }

    /// `W` with no place.
    fn plain(state: KeyState) -> Told {
        Some((W.into(), state))
    }

    fn at(reader: u32, state: KeyState) -> Told {
        Some((placed(reader, AT), state))
    }

    fn board(m: &mut KeyMerge, id: u32, down: bool) -> Told {
        m.board(id, AT, W, down)
    }

    fn make(m: &mut KeyMerge, from: PhysicalDevice) -> Told {
        m.raw(W, 0x57, false, from as usize, || Some(from), false)
    }

    /// The same while places are wanted.
    fn early(m: &mut KeyMerge, from: PhysicalDevice) -> Told {
        m.raw(W, 0x57, false, from as usize, || Some(from), true)
    }

    fn brk(m: &mut KeyMerge, from: PhysicalDevice) -> Told {
        let asked = || unreachable!("a release is not asked about");
        m.raw(W, 0x57, true, from as usize, asked, true)
    }

    #[test]
    fn a_press_seen_by_both_counts_once_whichever_comes_first_or_ends_first() {
        for raw_ends_first in [true, false] {
            // Raw Input first, with places not wanted: the report adds no second press.
            let mut m = open();
            assert_eq!(make(&mut m, WOOTING), plain(Down));
            assert_eq!(board(&mut m, 1, true), None);
            if raw_ends_first {
                assert_eq!(brk(&mut m, WOOTING), None);
                assert_eq!(board(&mut m, 1, false), plain(Up));
            } else {
                assert_eq!(board(&mut m, 1, false), None);
                assert_eq!(brk(&mut m, WOOTING), plain(Up));
            }
            // Later ones are the interface's alone, also a tap that is over before Raw Input delivers it.
            assert_eq!(board(&mut m, 1, true), at(1, Down));
            assert_eq!(board(&mut m, 1, false), at(1, Up));
            assert_eq!(make(&mut m, WOOTING), None);
            assert_eq!(brk(&mut m, WOOTING), None);
        }
    }

    #[test]
    fn a_raw_input_press_that_comes_first_waits_for_its_board_and_goes_out_once() {
        let mut m = open();
        // A board whose reader is not ready holds nothing back.
        assert_eq!(early(&mut m, WOOTING), plain(Down));
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
        m.ready(1);
        // Now it does, from the first press on, and the report claims it.
        assert_eq!(early(&mut m, WOOTING), None);
        assert_eq!(early(&mut m, WOOTING), None, "a repeat");
        assert!(m.waits() && m.any_down());
        assert_eq!(board(&mut m, 1, true), at(1, Down));
        assert!(!m.waits());
        assert_eq!(early(&mut m, WOOTING), None, "a repeat");
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        // Also one that was over before the report: nothing is left of it.
        assert_eq!(early(&mut m, WOOTING), None);
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(board(&mut m, 1, true), at(1, Down));
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        assert!(!m.any_down() && m.flush().is_empty());
        // A key the board does not report goes out at the second tick.
        assert_eq!(early(&mut m, WOOTING), None);
        assert!(m.flush().is_empty());
        assert_eq!(m.flush(), [(W.into(), Down)]);
        assert!(!m.waits());
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
        // A tap goes out whole.
        early(&mut m, WOOTING);
        brk(&mut m, WOOTING);
        m.flush();
        assert_eq!(m.flush(), [(W.into(), Down), (W.into(), Up)]);
        assert!(!m.any_down());
        // Another keyboard waits for nothing.
        assert_eq!(early(&mut m, OTHER), plain(Down));
    }

    /// The two ticks a press waits for at most.
    fn ticks(m: &mut KeyMerge) -> Vec<(KeyPress, KeyState)> {
        let mut out = m.flush();
        out.extend(m.flush());
        out
    }

    #[test]
    fn a_board_that_names_no_key_is_given_up_on_until_it_does() {
        let mut m = open();
        m.ready(1);
        for _ in 0..PATIENCE {
            assert_eq!(early(&mut m, WOOTING), None);
            assert_eq!(brk(&mut m, WOOTING), None);
            assert_eq!(ticks(&mut m), [(W.into(), Down), (W.into(), Up)]);
        }
        assert_eq!(early(&mut m, WOOTING), plain(Down), "not for ever");
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
        // One that has named a key is waited for, however many it does not report.
        board(&mut m, 1, true);
        board(&mut m, 1, false);
        make(&mut m, WOOTING);
        brk(&mut m, WOOTING);
        for _ in 0..=PATIENCE {
            assert_eq!(early(&mut m, WOOTING), None);
            assert_eq!(brk(&mut m, WOOTING), None);
            ticks(&mut m);
        }
        assert_eq!(early(&mut m, WOOTING), None);
    }

    #[test]
    fn taps_inside_one_wait_are_each_a_press_claimed_in_their_order() {
        let tap = [(KeyPress::from(W), Down), (W.into(), Up)];
        let taps = |m: &mut KeyMerge| {
            for _ in 0..2 {
                assert_eq!(early(m, WOOTING), None);
                assert_eq!(early(m, WOOTING), None, "a repeat");
                assert_eq!(brk(m, WOOTING), None);
            }
        };
        // The board does not report the key: both go out.
        let mut m = open();
        m.ready(1);
        taps(&mut m);
        assert_eq!(ticks(&mut m), [tap, tap].concat());
        // It reports them: one each, and nothing is left.
        taps(&mut m);
        for _ in 0..2 {
            assert_eq!(board(&mut m, 1, true), at(1, Down));
            assert_eq!(board(&mut m, 1, false), at(1, Up));
        }
        assert!(!m.waits() && !m.any_down() && ticks(&mut m).is_empty());
        // A third is still held as the report claims the ones before it.
        taps(&mut m);
        assert_eq!(early(&mut m, WOOTING), None);
        for down in [true, false, true, false, true] {
            board(&mut m, 1, down);
        }
        assert!(!m.waits());
        assert_eq!(early(&mut m, WOOTING), None, "its repeat");
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        assert!(!m.any_down());
    }

    #[test]
    fn a_make_is_one_board_press_s_so_a_second_key_set_alike_is_not_hidden() {
        // Raw Input came first and the press went out without a place, which the board's report then is.
        let mut m = open();
        assert_eq!(make(&mut m, WOOTING), plain(Down));
        assert_eq!(board(&mut m, 1, true), None);
        let second = (3, 4);
        assert_eq!(m.board(1, second, W, true), Some((placed(1, second), Down)));
        assert_eq!(m.board(1, second, W, false), Some((placed(1, second), Up)));
        // The same make is not the next press's either, once the board has let go of the first.
        assert_eq!(board(&mut m, 1, false), None, "Raw Input holds it");
        assert_eq!(board(&mut m, 1, true), at(1, Down));
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
        assert_eq!(board(&mut m, 1, false), at(1, Up));
    }

    #[test]
    fn the_repeats_of_a_dropped_copy_stay_dropped_when_its_interface_is_closed() {
        // Each way it ends.
        let ends: [fn(&mut KeyMerge); 4] = [
            |m| assert_eq!(brk(m, WOOTING), None),
            |m| assert!(m.remove(WOOTING as usize).is_empty()),
            |m| assert!(m.clear().is_empty()),
            |m| assert!(m.release_missing(|_| false).is_empty()),
        ];
        for end in ends {
            let mut m = open();
            board(&mut m, 1, true);
            assert_eq!(make(&mut m, WOOTING), None, "the copy");
            assert_eq!(m.close(1), [placed(1, AT)]);
            assert_eq!(make(&mut m, WOOTING), None, "a repeat");
            assert!(m.release_missing(|vkey| vkey == 0x57).is_empty());
            assert_eq!(make(&mut m, WOOTING), None, "still held");
            assert!(m.raw_keys().eq([W]), "to be asked about");
            end(&mut m);
            assert_eq!(m.raw_keys().count(), 0);
            assert_eq!(make(&mut m, WOOTING), plain(Down));
        }
    }

    #[test]
    fn another_keyboard_s_press_and_a_second_key_set_alike_are_presses_of_their_own() {
        let mut m = open();
        // Nothing named yet: an advanced key, or a silent interface.
        assert_eq!(make(&mut m, WOOTING), plain(Down));
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
        board(&mut m, 1, true);
        board(&mut m, 1, false);
        assert_eq!(make(&mut m, OTHER), plain(Down));
        assert_eq!(board(&mut m, 1, true), at(1, Down));
        assert_eq!(m.board(1, (3, 4), W, true), Some((placed(1, (3, 4)), Down)));
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        assert_eq!(m.board(1, (3, 4), W, false), Some((placed(1, (3, 4)), Up)));
        assert_eq!(brk(&mut m, OTHER), plain(Up));
        // Injected input has no keyboard.
        assert_eq!(m.raw(W, 0x57, false, 0, || None, true), plain(Down));
    }

    #[test]
    fn a_key_the_interface_stops_reporting_is_not_dead() {
        let mut m = open();
        board(&mut m, 1, true);
        board(&mut m, 1, false);
        make(&mut m, WOOTING);
        brk(&mut m, WOOTING); // the plain tap's own Raw Input copy
        assert_eq!(make(&mut m, WOOTING), plain(Down)); // now an advanced key
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
    }

    #[test]
    fn a_late_repeat_of_a_press_is_not_counted_again() {
        let mut m = open();
        assert_eq!(board(&mut m, 1, true), at(1, Down));
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        assert_eq!(make(&mut m, WOOTING), None, "the repeat");
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(make(&mut m, WOOTING), plain(Down));
    }

    #[test]
    fn a_raw_input_copy_that_never_came_costs_one_press_at_most() {
        // Typed under an elevated window: no copy at all.
        let mut m = open();
        board(&mut m, 1, true);
        board(&mut m, 1, false);
        assert_eq!(make(&mut m, WOOTING), None, "taken for the missing copy");
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(make(&mut m, WOOTING), plain(Down));

        // The copy came, but an elevated window took the focus before the release.
        let mut m = open();
        board(&mut m, 1, true);
        make(&mut m, WOOTING);
        board(&mut m, 1, false);
        board(&mut m, 1, true);
        board(&mut m, 1, false);
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(make(&mut m, WOOTING), plain(Down));
    }

    #[test]
    fn closing_an_interface_releases_its_keys_and_raw_input_takes_over() {
        let mut m = open();
        board(&mut m, 1, true);
        assert_eq!(m.close(1), [placed(1, AT)]);
        assert_eq!(board(&mut m, 1, true), None, "a change still on its way");
        assert_eq!(make(&mut m, WOOTING), plain(Down));
        assert_eq!(m.close(1), []);

        // A press that Raw Input brought first stays its.
        let mut m = open();
        make(&mut m, WOOTING);
        board(&mut m, 1, true);
        assert_eq!(m.close(1), []);
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
    }

    #[test]
    fn a_removed_keyboard_releases_only_its_own_keys_and_its_handle_starts_afresh() {
        let mut m = open();
        make(&mut m, OTHER);
        make(&mut m, TWIN);
        assert_eq!(m.remove(OTHER as usize), [], "the other one holds it");
        assert_eq!(m.remove(TWIN as usize), [W]);
        // A press that was dropped as the board's copy, its release never seen.
        board(&mut m, 1, true);
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(m.remove(WOOTING as usize), []);
        board(&mut m, 1, false);
        assert_eq!(make(&mut m, WOOTING), plain(Down));
    }

    #[test]
    fn two_boards_of_one_model_are_told_apart() {
        // Only one board's interface is open: the other's press is no copy of the first's.
        let mut m = open();
        assert_eq!(board(&mut m, 1, true), at(1, Down));
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(make(&mut m, TWIN), plain(Down));
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        assert_eq!(brk(&mut m, TWIN), plain(Up));

        // Both are open, and the second one's press reaches Raw Input before its report.
        let mut m = open();
        m.open(2, Some(TWIN), USB);
        board(&mut m, 1, true);
        make(&mut m, WOOTING);
        assert_eq!(make(&mut m, TWIN), plain(Down));
        assert_eq!(brk(&mut m, WOOTING), None);
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        assert_eq!(board(&mut m, 2, true), None);
        assert_eq!(brk(&mut m, TWIN), None, "its interface still holds it");
        assert_eq!(board(&mut m, 2, false), plain(Up));
    }

    #[test]
    fn a_device_that_cannot_be_told_places_nothing_loses_no_press_and_leaves_no_key_down() {
        let mut m = KeyMerge::default();
        m.open(1, None, USB);
        // Held on both sources: down until both let go.
        assert_eq!(board(&mut m, 1, true), plain(Down));
        assert_eq!(make(&mut m, WOOTING), None);
        assert_eq!(board(&mut m, 1, false), None);
        assert_eq!(brk(&mut m, WOOTING), plain(Up));
        // A press the board may not have reported is never dropped.
        board(&mut m, 1, true);
        board(&mut m, 1, false);
        assert_eq!(early(&mut m, TWIN), plain(Down));
        assert_eq!(brk(&mut m, TWIN), plain(Up));
    }

    #[test]
    fn windows_is_asked_about_every_held_key_it_has_heard_of() {
        let mut m = open();
        assert!(!m.any_down() && !m.confirmed(|_| true));
        // The board first: Raw Input's copy is dropped, and still names the key to Windows.
        board(&mut m, 1, true);
        assert!(m.any_down() && !m.confirmed(|_| true), "no copy yet");
        assert_eq!(make(&mut m, WOOTING), None);
        assert!(m.confirmed(|vkey| vkey == 0x57));
        assert!(!m.confirmed(|_| false));
        // The board let go: the copy left over says nothing.
        board(&mut m, 1, false);
        assert!(!m.any_down() && !m.confirmed(|_| true));
        make(&mut m, OTHER);
        assert!(m.any_down() && m.confirmed(|vkey| vkey == 0x57));
    }

    #[test]
    fn a_lock_releases_everything() {
        let mut m = open();
        make(&mut m, OTHER);
        board(&mut m, 1, true);
        m.board(1, (5, 6), KeyId::Space, true);
        let mut down = m.clear();
        let mut expected = vec![W.into(), placed(1, AT)];
        let space = down.iter().copied().find(|p| p.key == KeyId::Space);
        expected.extend(space);
        down.sort();
        expected.sort();
        assert_eq!((down.len(), down), (3, expected));
        assert_eq!(board(&mut m, 1, false), None);
        assert_eq!(make(&mut m, WOOTING), plain(Down));
    }

    /// The board reported first, so Raw Input's copy was dropped, and an elevated window took its release.
    #[test]
    fn a_dropped_copy_whose_release_was_lost_is_retired_by_the_held_check() {
        let mut m = open();
        board(&mut m, 1, true);
        assert_eq!(make(&mut m, WOOTING), None, "the copy");
        assert_eq!(m.release_missing(|_| false), [], "the board holds it");
        assert_eq!(board(&mut m, 1, false), at(1, Up));
        // Windows still holds it: Raw Input's release is only late, and repeats are still dropped.
        assert_eq!(m.release_missing(|vkey| vkey == 0x57), []);
        assert_eq!(make(&mut m, WOOTING), None, "a repeat");
        assert!(m.raw_keys().eq([W]), "still to be asked about");
        assert_eq!(m.release_missing(|_| false), [], "it was up already");
        assert_eq!(m.raw_keys().count(), 0);
        assert_eq!(make(&mut m, WOOTING), plain(Down));
    }

    #[test]
    fn the_held_check_never_releases_a_key_the_interface_reports_down() {
        let mut m = open();
        board(&mut m, 1, true);
        assert_eq!(m.release_missing(|_| false), []);
        // Raw Input's release of the first press went to an elevated window.
        let mut m = open();
        make(&mut m, WOOTING);
        board(&mut m, 1, true);
        assert_eq!(m.release_missing(|_| false), []);
        assert_eq!(board(&mut m, 1, false), plain(Up));
        let mut m = open();
        make(&mut m, WOOTING);
        board(&mut m, 1, true);
        board(&mut m, 1, false);
        assert_eq!(m.release_missing(|_| false), [W]);
    }
}
