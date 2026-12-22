//! Fixed time steps for simulations, so a long or odd `dt` never blows one up.

use std::time::Duration;

pub(crate) struct Stepper {
    /// Seconds of scene time per step.
    step: f32,
    /// Most steps one call returns; time beyond that is dropped.
    max: u32,
    /// Steps not yet taken.
    due: f32,
}

impl Stepper {
    pub(crate) fn new(step: f32, max: u32) -> Self {
        Self {
            step,
            max,
            due: 0.0,
        }
    }

    /// How many steps to simulate for a frame `dt` after the last one. `speed` scales the time.
    pub(crate) fn steps(&mut self, dt: Duration, speed: f32) -> u32 {
        self.due += dt.as_secs_f32() * speed / self.step;
        if self.due >= self.max as f32 {
            self.due = 0.0;
            return self.max;
        }
        let n = self.due as u32;
        self.due -= n as f32;
        n
    }

    /// Forgets the part of a step that is due: for a simulation that starts again after a rest.
    pub(crate) fn reset(&mut self) {
        self.due = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_small_frames_and_caps_long_ones() {
        let mut s = Stepper::new(0.01, 8);
        assert_eq!(s.steps(Duration::ZERO, 1.0), 0);
        let total: u32 = (0..100)
            .map(|_| s.steps(Duration::from_millis(3), 1.0))
            .sum();
        assert!((29..=30).contains(&total), "{total}");
        assert_eq!(s.steps(Duration::from_secs(3600), 4.0), 8);
        // The rest of that hour is gone.
        assert_eq!(s.steps(Duration::ZERO, 4.0), 0);
        assert_eq!(s.steps(Duration::from_millis(21), 2.0), 4);
        s.reset();
        assert_eq!(s.steps(Duration::from_millis(9), 1.0), 0);
    }
}
