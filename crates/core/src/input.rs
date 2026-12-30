//! Key presses as effects see them. Built by the daemon's Raw Input source; never sent over IPC,
//! never stored, never logged (the preview stream carries only the set of keys currently down).

use std::time::Duration;

use crate::key::KeyId;

/// Places in a keyboard's matrix, `(row, col)` as in [`crate::KeyDef::matrix`]: a set over the 8 rows and 32 columns
/// that a board's report can name. A place outside them is in no set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cells([u32; 8]);

impl Cells {
    fn bit(col: u8) -> u32 {
        1u32.checked_shl(col.into()).unwrap_or(0)
    }

    pub fn insert(&mut self, (row, col): (u8, u8)) {
        if let Some(bits) = self.0.get_mut(usize::from(row)) {
            *bits |= Self::bit(col);
        }
    }

    pub fn remove(&mut self, (row, col): (u8, u8)) {
        if let Some(bits) = self.0.get_mut(usize::from(row)) {
            *bits &= !Self::bit(col);
        }
    }

    pub fn contains(&self, (row, col): (u8, u8)) -> bool {
        let row = self.0.get(usize::from(row));
        row.is_some_and(|bits| bits & Self::bit(col) != 0)
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Those in either set.
    pub fn union(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] | other.0[i]))
    }

    /// Those not in `other`.
    pub fn minus(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] & !other.0[i]))
    }

    /// Those in one set only.
    pub fn xor(self, other: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] ^ other.0[i]))
    }

    pub fn iter(self) -> impl Iterator<Item = (u8, u8)> {
        (0..8u8)
            .flat_map(|row| (0..32u8).map(move |col| (row, col)))
            .filter(move |&at| self.contains(at))
    }
}

/// What a keyboard's own interface says is down, key by key at its matrix place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usages {
    /// The usage of the HID keyboard page that each place types while it is down, 0 for none; at `row << 5 | col`.
    at: [u8; 256],
    /// Whether `Fn` is held.
    pub fn_held: bool,
    /// The places of the held keys that turn the key there off, or on again (a keyboard's own key lock).
    pub locks: Cells,
    /// The places of the held keys that switch the keyboard to another of its profiles.
    pub profiles: Cells,
}

impl Default for Usages {
    fn default() -> Self {
        Self {
            at: [0; 256],
            fn_held: false,
            locks: Cells::default(),
            profiles: Cells::default(),
        }
    }
}

/// Where a key was pressed, as the keyboard's own interface tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place {
    /// Which reader of an interface told of it: it tells two boards of one model apart.
    pub reader: u32,
    /// The USB vendor and product ids Windows names the board by.
    pub board: (u16, u16),
    /// The matrix place, `(row, col)`.
    pub cell: (u8, u8),
}

/// One press as it is held: what it types and, when its board told it, where it was made. Its release is equal to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyPress {
    pub key: KeyId,
    pub at: Option<Place>,
}

impl From<KeyId> for KeyPress {
    fn from(key: KeyId) -> Self {
        Self { key, at: None }
    }
}

/// What is told of the keyboards themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardEvent {
    /// What the boards' key locks have off, all of it: it replaces what was told before.
    Locks {
        /// Which time round the locks were wanted when this was told. What is of an earlier one is old news.
        round: u32,
        /// Each board that is there, by the USB vendor and product ids Windows names it by, with the matrix places of
        /// its keys that are off. Two boards of one model are two entries with the same ids.
        boards: Vec<((u16, u16), Cells)>,
        /// The board's ids and the place of the press that changed this, if a press did.
        pressed: Option<((u16, u16), (u8, u8))>,
    },
    /// The boards whose `Fn` is held, all of them: it replaces what was told before. Only a board's own interface
    /// tells of `Fn`.
    Fn {
        /// Each by the USB vendor and product ids Windows names it by, one entry for each board.
        boards: Vec<(u16, u16)>,
    },
    /// The profile of this board, by the USB vendor and product ids Windows names it by, may have changed: a key that
    /// switches it was let go. Which key is not said.
    Profile { board: (u16, u16) },
}

impl Usages {
    /// Stands for a held `Fn`, which is no usage of the keyboard page (this one is reserved there).
    pub const FN: u8 = 0xFF;

    fn index((row, col): (u8, u8)) -> Option<usize> {
        (row < 8 && col < 32).then(|| usize::from(row) << 5 | usize::from(col))
    }

    fn place(index: usize) -> (u8, u8) {
        ((index >> 5) as u8, (index & 0x1F) as u8)
    }

    /// The key at `cell` is down and types `usage`. A place outside the matrix of a report is ignored.
    pub fn press(&mut self, cell: (u8, u8), usage: u8) {
        if let Some(i) = Self::index(cell) {
            self.at[i] = usage;
        }
    }

    pub fn release(&mut self, cell: (u8, u8)) {
        self.press(cell, 0);
    }

    /// Whether some key that types `usage` is down; for [`Self::FN`], whether `Fn` is held.
    pub fn contains(&self, usage: u8) -> bool {
        if usage == Self::FN {
            self.fn_held
        } else {
            usage != 0 && self.at.contains(&usage)
        }
    }

    /// The places of the plain keys that are down.
    pub fn cells(&self) -> Cells {
        let mut cells = Cells::default();
        let down = self.at.iter().enumerate().filter(|&(_, &u)| u != 0);
        down.for_each(|(i, _)| cells.insert(Self::place(i)));
        cells
    }

    /// What differs among the plain keys in `now`: `(place, usage, down)`. A place that types something else now goes
    /// up first, then down.
    pub fn changes(self, now: Self) -> impl Iterator<Item = ((u8, u8), u8, bool)> {
        (0..256usize)
            .filter(move |&i| self.at[i] != now.at[i])
            .flat_map(move |i| {
                let up = (self.at[i] != 0).then(|| (Self::place(i), self.at[i], false));
                let down = (now.at[i] != 0).then(|| (Self::place(i), now.at[i], true));
                up.into_iter().chain(down)
            })
    }
}

/// A HID interface of a vendor on which a keyboard reports, by itself, the keys that are down. It is only read.
#[derive(Debug, Clone, Copy)]
pub struct KeyInterface {
    /// Usage page of its top-level collection.
    pub usage_page: u16,
    /// The keys down after an input report as `ReadFile` returns it (the report id in front), given those down
    /// before it. `None`: not such a report.
    pub keys_down: fn(&[u8], Usages) -> Option<Usages>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Down,
    Up,
}

/// One press or release. Key repeat is filtered out before this exists: a held key is `Down` once,
/// then `Up` once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: KeyId,
    pub state: KeyState,
    /// Engine clock: time since the daemon's epoch, the same clock as `FrameCtx::t` in `effects`.
    /// A `Duration` instead of an `Instant`, so tests can render at fixed times.
    pub t: Duration,
}
