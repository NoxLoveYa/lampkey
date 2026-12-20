//! Spec to effect.

use led_core::EffectSpec;

use crate::{
    Effect,
    builtin::{Breathing, Fade, Paint, Ripple, Spectrum, Static, Wave},
};

/// A fresh effect instance for `spec` (its own state). The spec is not validated here: the caller
/// validates the profile first (`Profile::validate`).
pub fn build(spec: &EffectSpec) -> Box<dyn Effect> {
    match spec {
        EffectSpec::Static { color } => Box::new(Static::new(*color)),
        EffectSpec::Paint { keys } => Box::new(Paint::new(keys.clone())),
        EffectSpec::Breathing { color, speed } => Box::new(Breathing::new(*color, *speed)),
        EffectSpec::Wave {
            speed,
            direction,
            palette,
        } => Box::new(Wave::new(*speed, *direction, palette.clone())),
        EffectSpec::Spectrum { speed } => Box::new(Spectrum::new(*speed)),
        EffectSpec::Ripple { color, speed } => Box::new(Ripple::new(*color, *speed)),
        EffectSpec::Fade { color, speed } => Box::new(Fade::new(*color, *speed)),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::{EffectKind, Layout};

    use super::*;
    use crate::{KeyGrid, Rgba};

    #[test]
    fn every_kind_builds_and_fills_a_frame_without_panicking() {
        let grid = KeyGrid::from_layout(&Layout::generic_grid(3, 4));
        let ctx = grid.ctx(Duration::from_secs(1), Duration::from_millis(33), &[]);
        for kind in EffectKind::ALL {
            let mut effect = build(&EffectSpec::default_for(kind));
            assert_eq!(effect.needs_input(), kind.needs_input(), "{kind:?}");
            let mut out = vec![Rgba::CLEAR; grid.len()];
            effect.render(&ctx, &mut out);
        }
    }
}
