//! Colour and brightness. The palette lookups are the gradient helper the other effects use:
//! `looped(colors, p)` blends the last colour back into the first (any `p`), `open(colors, p)` runs from the
//! first at 0 to the last at 1. `alpha` turns a `0.0..=1.0` coverage into a byte.

pub(crate) use crate::{
    builtin::{alpha, gradient},
    compositor::scale as dim,
};

/// 0 below `from`, 1 above `to`, an S curve between: the way to push values apart, down to true black.
pub(crate) fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothstep_clamps_and_eases() {
        assert_eq!(smoothstep(0.2, 0.6, 0.1), 0.0);
        assert_eq!(smoothstep(0.2, 0.6, 0.9), 1.0);
        assert!((smoothstep(0.2, 0.6, 0.4) - 0.5).abs() < 1e-6);
        assert!(smoothstep(0.2, 0.6, 0.3) < 0.25);
    }
}
