//! When an animating effect wants its next frame. The engine caps the rate at the profile's fps, so
//! these only say "no sooner than this"; a slow animation asks less often than a fast one.

use std::time::Duration;

use crate::Next;

const MIN_STEP: Duration = Duration::from_millis(1);
const FRAME_STEP: Duration = Duration::from_millis(16);

/// The next frame at the earliest sensible time for something changing `levels_per_s` color levels
/// per second on its fastest channel: one level apart, never sooner than 1 ms.
pub(crate) fn after_level_change(t: Duration, levels_per_s: f32) -> Next {
    let step = Duration::from_secs_f32(1.0 / levels_per_s.max(1.0));
    Next::At(t + step.max(MIN_STEP))
}

/// The next frame of a reactive animation: 16 ms on, just under 60 fps, which is what the engine runs a
/// scene at while one animates. Asking for 1 ms would only wake the engine ahead of every frame slot.
pub(crate) fn next_frame(t: Duration) -> Next {
    Next::At(t + FRAME_STEP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_is_one_level_and_at_least_one_ms() {
        let t = Duration::from_secs(5);
        assert_eq!(
            after_level_change(t, 100.0),
            Next::At(t + Duration::from_millis(10))
        );
        assert_eq!(
            after_level_change(t, 1.0e9),
            Next::At(t + Duration::from_millis(1))
        );
        assert_eq!(
            after_level_change(t, 0.0),
            Next::At(t + Duration::from_secs(1))
        );
        assert_eq!(next_frame(t), Next::At(t + Duration::from_millis(16)));
    }
}
