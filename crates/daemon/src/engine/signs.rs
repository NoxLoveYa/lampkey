//! What lies over every look: the light of the Caps Lock key while Caps Lock is on, and the keys that the keyboard's key
//! lock turned off. Both are off until the settings turn them on.
//!
//! No keyboard can be asked which keys are locked. Each turn of the lock is heard, and a locked key that types after
//! all was not locked: that puts right what was missed.

use std::{
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};

use led_core::{DeviceId, Frame, KeyId, Rgb};

/// Windows changes Caps Lock a moment after the key is heard: how long after it is asked, and asked again.
const CHECKS: [Duration; 3] = [
    Duration::from_millis(30),
    Duration::from_millis(120),
    Duration::from_millis(500),
];

#[derive(Default)]
pub struct Signs {
    /// The colour of the Caps Lock key while it is lit.
    caps: Option<Rgb>,
    /// What the locked keys are lit in, while they are shown.
    lock: Option<Rgb>,
    locked: HashMap<DeviceId, BTreeSet<KeyId>>,
    /// When Windows is asked about Caps Lock, the soonest last.
    checks: Vec<Instant>,
}

impl Signs {
    /// Sets what is shown; whether that is a change.
    pub fn show(&mut self, caps: Option<Rgb>, lock: Option<Rgb>) -> bool {
        let was = (self.caps, self.lock);
        (self.caps, self.lock) = (caps, lock);
        was != (caps, lock)
    }

    /// The key lock of `board` was turned for `key`.
    pub fn lock_turned(&mut self, board: &DeviceId, key: KeyId) {
        let locked = self.locked.entry(board.clone()).or_default();
        if !locked.remove(&key) {
            locked.insert(key);
        }
    }

    /// `key` typed, so it is not locked. Whether it was thought to be.
    pub fn works(&mut self, key: KeyId) -> bool {
        let mut was = false;
        for locked in self.locked.values_mut() {
            was |= locked.remove(&key);
        }
        was
    }

    /// Forgets the locks of the boards that are not to be kept.
    pub fn keep_locks(&mut self, keep: impl Fn(&DeviceId) -> bool) {
        self.locked.retain(|board, _| keep(board));
    }

    /// `frame` of `board` with the signs over it; `keys` names its lights.
    pub fn over(&self, board: &DeviceId, frame: &Frame, keys: &[KeyId]) -> Frame {
        let mut out = frame.clone();
        let locked = self.locked.get(board).filter(|l| !l.is_empty());
        for (light, key) in out.as_mut_slice().iter_mut().zip(keys) {
            if let Some(caps) = self.caps
                && *key == KeyId::CapsLock
            {
                *light = caps;
            }
            if let (Some(lock), Some(locked)) = (self.lock, locked)
                && locked.contains(key)
            {
                *light = lock;
            }
        }
        out
    }

    /// Caps Lock may have changed.
    pub fn caps_moved(&mut self) {
        let now = Instant::now();
        self.checks = CHECKS.iter().rev().map(|d| now + *d).collect();
    }

    /// Another key was pressed at `now`. Windows can be set to end Caps Lock with Shift, and is as late with that, so
    /// a check follows the latest press: one due late enough already, or one more at the end. Further presses move that
    /// end one back and never the next one due, so fast typing piles up no checks and puts none off for ever.
    pub fn pressed(&mut self, now: Instant) {
        let due = now + CHECKS[1];
        if self.checks.first().is_some_and(|&last| last >= due) {
            return;
        }
        if self.checks.len() > 1 {
            self.checks.remove(0);
        }
        self.checks.insert(0, due);
    }

    /// No board can show the light: nothing is asked any more.
    pub fn cancel_checks(&mut self) {
        self.checks.clear();
    }

    /// When Windows is asked next. `None`: nothing is armed.
    pub fn next_check(&self) -> Option<Instant> {
        self.checks.last().copied()
    }

    /// Whether a check of Caps Lock is due; it is then done with.
    pub fn take_check(&mut self, now: Instant) -> bool {
        let before = self.checks.len();
        self.checks.retain(|&at| at > now);
        self.checks.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [KeyId; 3] = [KeyId::Digit1, KeyId::KeyZ, KeyId::CapsLock];
    const GREEN: Rgb = Rgb::new(0, 255, 0);

    fn board() -> DeviceId {
        DeviceId("fake:A".into())
    }

    fn over(signs: &Signs) -> Vec<Rgb> {
        let look = Frame::filled(3, Rgb::WHITE);
        signs.over(&board(), &look, &KEYS).into_vec()
    }

    #[test]
    fn a_check_follows_the_latest_press_and_typing_piles_up_none() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut caps = Signs::default();
        caps.pressed(at(0));
        caps.pressed(at(100)); // Shift, just before the queued check
        assert!(caps.take_check(at(120)));
        assert_eq!(
            caps.next_check(),
            Some(at(220)),
            "the press at 100 has its own"
        );

        let mut checked = 0;
        for press in 0..1000 {
            let now = at(300 + press * 10);
            checked += u32::from(caps.take_check(now));
            caps.pressed(now);
            assert!(caps.checks.len() <= 2, "{:?}", caps.checks.len());
        }
        assert!(checked >= 70, "typing puts them off: {checked}");
        let last = at(300 + 999 * 10);
        assert_eq!(caps.checks.first(), Some(&(last + CHECKS[1])));
    }

    #[test]
    fn caps_lock_lights_its_own_key_and_leaves_the_others() {
        let mut signs = Signs::default();
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "Caps Lock is off");
        assert!(signs.show(Some(GREEN), None));
        assert!(!signs.show(Some(GREEN), None), "no change");
        assert_eq!(over(&signs), [Rgb::WHITE, Rgb::WHITE, GREEN]);
        assert!(signs.show(Some(Rgb::BLACK), None), "another colour");
        assert!(signs.show(None, None));
        assert_eq!(over(&signs), [Rgb::WHITE; 3]);
    }

    #[test]
    fn a_locked_key_shows_until_it_is_turned_on_or_types() {
        let mut signs = Signs::default();
        signs.lock_turned(&board(), KeyId::KeyZ);
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "not turned on");
        signs.show(None, Some(Rgb::BLACK));
        assert_eq!(over(&signs), [Rgb::WHITE, Rgb::BLACK, Rgb::WHITE]);
        signs.show(None, Some(GREEN));
        assert_eq!(over(&signs), [Rgb::WHITE, GREEN, Rgb::WHITE]);

        signs.lock_turned(&board(), KeyId::KeyZ);
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "on again");
        signs.lock_turned(&board(), KeyId::KeyZ);
        assert!(!signs.works(KeyId::Digit1));
        assert!(signs.works(KeyId::KeyZ), "a turn was missed");
        assert_eq!(over(&signs), [Rgb::WHITE; 3]);

        signs.lock_turned(&board(), KeyId::KeyZ);
        signs.keep_locks(|_| false);
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "unplugged");
    }

    #[test]
    fn windows_is_asked_a_few_times_and_then_no_more() {
        let mut signs = Signs::default();
        assert_eq!(signs.next_check(), None);
        signs.caps_moved();
        for _ in CHECKS {
            let at = signs.next_check().expect("another check");
            assert!(!signs.take_check(at - Duration::from_millis(1)));
            assert!(signs.take_check(at));
        }
        assert_eq!(signs.next_check(), None);
    }
}
