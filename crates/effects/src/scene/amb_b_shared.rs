//! Time for the scenes of water, goo and patterns. In `f64` until the lap is taken out, so days of running
//! stay smooth.

use std::f64::consts::TAU;

/// The angle, in radians, of something that turns `rate` times a second.
pub(crate) fn turn(t: f64, rate: f64) -> f32 {
    ((t * rate).rem_euclid(1.0) * TAU) as f32
}

/// Something that repeats every `period` seconds, `offset` laps ahead: which lap it is in and how far, `0.0..1.0`.
pub(crate) fn lap(t: f64, period: f32, offset: f32) -> (i64, f32) {
    let laps = t / f64::from(period) + f64::from(offset);
    (laps.floor() as i64, (laps - laps.floor()) as f32)
}

/// `f` of the way from `a` to `b`.
pub(crate) fn mix([a, b]: [f32; 2], f: f32) -> f32 {
    a + (b - a) * f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laps_and_turns_stay_exact_for_days() {
        assert_eq!(lap(7.0, 2.0, 0.0), (3, 0.5));
        assert_eq!(lap(1.0e6, 4.0, 0.25), (250_000, 0.25));
        assert!((turn(1.0e6 + 0.25, 1.0) - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }
}
