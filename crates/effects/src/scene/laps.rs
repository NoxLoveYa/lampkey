//! Time for the scenes of water, goo and patterns. In `f64` until the lap is taken out, so days of running
//! stay smooth.

use std::f64::consts::TAU;

/// The angle, in radians, of something that turns `rate` times a second.
pub(crate) fn turn(t: f64, rate: f64) -> f32 {
    ((t * rate).rem_euclid(1.0) * TAU) as f32
}

/// `f` of the way from `a` to `b`.
pub(crate) fn mix([a, b]: [f32; 2], f: f32) -> f32 {
    a + (b - a) * f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_stay_exact_for_days() {
        assert!((turn(1.0e6 + 0.25, 1.0) - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }
}
