//! Key presses as effects see them. Built by the daemon's Raw Input source; never sent over IPC,
//! never stored, never logged (the preview stream carries only the set of keys currently down).

use std::time::Duration;

use crate::key::KeyId;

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
