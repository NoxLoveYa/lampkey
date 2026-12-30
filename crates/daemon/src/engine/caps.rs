//! The light of the Caps Lock key: over every look, while Caps Lock is on and the settings want it shown.

use std::time::{Duration, Instant};

use led_core::{Frame, Rgb};

/// Windows changes Caps Lock a moment after the key is heard: how long after it is asked, and asked again.
const CHECKS: [Duration; 3] = [
    Duration::from_millis(30),
    Duration::from_millis(120),
    Duration::from_millis(500),
];

#[derive(Default)]
pub struct CapsLight {
    /// The colour of the key while it is lit.
    colour: Option<Rgb>,
    /// When Windows is asked, the soonest last.
    checks: Vec<Instant>,
}

impl CapsLight {
    /// Sets what is shown; whether that is a change.
    pub fn show(&mut self, colour: Option<Rgb>) -> bool {
        std::mem::replace(&mut self.colour, colour) != colour
    }

    /// `frame` with the light over it; `at` is the place of the Caps Lock key in it, on a board that has one.
    pub fn over(&self, frame: &Frame, at: Option<usize>) -> Frame {
        let mut out = frame.clone();
        if let (Some(colour), Some(at)) = (self.colour, at)
            && let Some(light) = out.as_mut_slice().get_mut(at)
        {
            *light = colour;
        }
        out
    }

    /// Caps Lock may have changed.
    pub fn moved(&mut self) {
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
    pub fn cancel(&mut self) {
        self.checks.clear();
    }

    /// When Windows is asked next. `None`: nothing is armed.
    pub fn next_check(&self) -> Option<Instant> {
        self.checks.last().copied()
    }

    /// Whether a check is due; it is then done with.
    pub fn take_check(&mut self, now: Instant) -> bool {
        let before = self.checks.len();
        self.checks.retain(|&at| at > now);
        self.checks.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lights_one_key_and_leaves_the_others() {
        let look = Frame::from(vec![Rgb::new(1, 2, 3); 3]);
        let colour = Rgb::new(255, 0, 0);
        let mut caps = CapsLight::default();
        assert_eq!(caps.over(&look, Some(1)), look, "Caps Lock is off");
        assert!(caps.show(Some(colour)));
        assert!(!caps.show(Some(colour)), "no change");
        let mut lit = look.clone();
        lit.as_mut_slice()[1] = colour;
        assert_eq!(caps.over(&look, Some(1)), lit);
        assert_eq!(caps.over(&look, None), look, "a board without the key");
        assert!(caps.show(None));
        assert_eq!(caps.over(&look, Some(1)), look);
    }

    #[test]
    fn a_check_follows_the_latest_press_and_typing_piles_up_none() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut caps = CapsLight::default();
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
    fn windows_is_asked_a_few_times_and_then_no_more() {
        let mut caps = CapsLight::default();
        assert_eq!(caps.next_check(), None);
        caps.moved();
        for _ in CHECKS {
            let at = caps.next_check().expect("another check");
            assert!(!caps.take_check(at - Duration::from_millis(1)));
            assert!(caps.take_check(at));
        }
        assert_eq!(caps.next_check(), None);
    }
}
