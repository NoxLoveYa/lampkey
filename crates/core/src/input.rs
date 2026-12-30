//! Key presses as effects see them. Built by the daemon's Raw Input source; never sent over IPC,
//! never stored, never logged (the preview stream carries only the set of keys currently down).

use std::time::Duration;

use crate::key::KeyId;

/// Keys as USB HID usages of the keyboard page, one bit each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usages {
    bits: [u64; 4],
    /// A held key that turns another one off or on again: the matrix cell `(row, col)` of both, as in
    /// [`crate::KeyDef::matrix`].
    pub lock: Option<(u8, u8)>,
    /// The matrix cell of a held key that switches the keyboard to another profile when it is let go.
    pub profile: Option<(u8, u8)>,
}

/// What a keyboard did by itself on a press of the key at this matrix cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardEvent {
    /// It turned the key there off, or on again.
    Lock(u8, u8),
    /// It took the profile that the key stands for.
    Profile(u8, u8),
}

impl Usages {
    /// Stands for a held `Fn`, which is no usage of the keyboard page (this one is reserved there).
    pub const FN: u8 = 0xFF;

    pub fn insert(&mut self, usage: u8) {
        self.bits[usize::from(usage / 64)] |= 1 << (usage % 64);
    }

    pub fn remove(&mut self, usage: u8) {
        self.bits[usize::from(usage / 64)] &= !(1 << (usage % 64));
    }

    pub fn contains(&self, usage: u8) -> bool {
        self.bits[usize::from(usage / 64)] & (1 << (usage % 64)) != 0
    }

    /// What differs in `now`: `(usage, down)` for each key that went down or up. The cells are not among them.
    pub fn changes(self, now: Self) -> impl Iterator<Item = (u8, bool)> {
        (0..=u8::MAX)
            .filter(move |&u| self.contains(u) != now.contains(u))
            .map(move |u| (u, now.contains(u)))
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
