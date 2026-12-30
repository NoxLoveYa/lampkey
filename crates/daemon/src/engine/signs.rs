//! What lies over every look: the light of the Caps Lock key while Caps Lock is on, and the keys that the keyboard's key
//! lock turned off. Both are off until the settings turn them on.
//!
//! What is locked is what the input window says, by matrix place and by the board's USB ids: no keyboard can be asked.

use std::{
    borrow::Cow,
    collections::HashMap,
    time::{Duration, Instant},
};

use led_core::{Cells, Frame, KeyId, Rgb};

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
    /// The places whose keys are locked, by the USB ids of their board as its provider reports them. No empty set.
    locked: HashMap<(u16, u16), Cells>,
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

    /// The key at `at` of `board` is locked, or is not. Whether that is a change.
    pub fn set_lock(&mut self, board: (u16, u16), at: (u8, u8), locked: bool) -> bool {
        let cells = self.locked.entry(board).or_default();
        let was = *cells;
        if locked {
            cells.insert(at);
        } else {
            cells.remove(at);
        }
        let changed = *cells != was;
        if cells.is_empty() {
            self.locked.remove(&board);
        }
        changed
    }

    /// A board with these ids is gone: one that was unplugged has all its keys on.
    pub fn forget_board(&mut self, board: (u16, u16)) {
        self.locked.remove(&board);
    }

    pub fn forget_locks(&mut self) {
        self.locked.clear();
    }

    /// Whether some board has a locked key to show.
    pub fn locking(&self) -> bool {
        self.lock.is_some() && !self.locked.is_empty()
    }

    /// `frame` with the signs over it, and as it is while there are none. `keys` names its lights and `switches` gives
    /// the matrix place of each one's switch; `board` is whose locks it shows, `None` for none.
    pub fn over<'a>(
        &self,
        board: Option<(u16, u16)>,
        frame: &'a Frame,
        keys: &[KeyId],
        switches: &[(u8, u8)],
    ) -> Cow<'a, Frame> {
        let locked = self
            .lock
            .zip(board.and_then(|board| self.locked.get(&board)));
        if self.caps.is_none() && locked.is_none() {
            return Cow::Borrowed(frame);
        }
        let mut out = frame.clone();
        let lights = out.as_mut_slice().iter_mut().zip(keys).zip(switches);
        for ((light, key), at) in lights {
            if let Some(caps) = self.caps
                && *key == KeyId::CapsLock
            {
                *light = caps;
            }
            if let Some((lock, cells)) = locked
                && cells.contains(*at)
            {
                *light = lock;
            }
        }
        Cow::Owned(out)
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
    const PLACES: [(u8, u8); 3] = [(1, 1), (4, 2), (3, 0)];
    const GREEN: Rgb = Rgb::new(0, 255, 0);
    const BOARD: (u16, u16) = (0x31E3, 0x1320);

    fn over(signs: &Signs) -> Vec<Rgb> {
        let look = Frame::filled(3, Rgb::WHITE);
        let shown = signs.over(Some(BOARD), &look, &KEYS, &PLACES);
        shown.into_owned().into_vec()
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
    fn locked_places_show_over_their_own_board_and_only_while_the_light_is_on() {
        let mut signs = Signs::default();
        let look = Frame::filled(3, Rgb::WHITE);
        assert!(signs.set_lock(BOARD, PLACES[1], true));
        assert!(!signs.set_lock(BOARD, PLACES[1], true), "no change");
        let off = signs.over(Some(BOARD), &look, &KEYS, &PLACES);
        assert!(matches!(off, Cow::Borrowed(_)), "not even a copy");
        signs.show(None, Some(Rgb::BLACK));
        assert_eq!(over(&signs), [Rgb::WHITE, Rgb::BLACK, Rgb::WHITE]);
        signs.show(None, Some(GREEN));
        assert_eq!(over(&signs), [Rgb::WHITE, GREEN, Rgb::WHITE]);
        for other in [None, Some((0x31E3, 0x1400))] {
            let shown = signs.over(other, &look, &KEYS, &PLACES);
            assert_eq!(*shown, look, "{other:?}");
        }
        assert!(signs.set_lock(BOARD, PLACES[1], false));
        assert!(!signs.locking());
        assert_eq!(over(&signs), [Rgb::WHITE; 3]);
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
