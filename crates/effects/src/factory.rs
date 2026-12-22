//! Spec to effect.

use led_core::EffectSpec;

use crate::{
    Effect,
    builtin::{Breathing, Fade, Paint, Ripple, Spectrum, Static, Wave},
    scene,
};

/// A fresh effect instance for `spec` (its own state). The spec is not validated here: the caller
/// validates the profile first (`Profile::validate`).
pub fn build(spec: &EffectSpec) -> Box<dyn Effect> {
    match spec {
        EffectSpec::Static { colors, direction } => {
            Box::new(Static::new(colors.clone(), *direction))
        }
        EffectSpec::Paint { keys } => Box::new(Paint::new(keys.clone())),
        EffectSpec::Breathing { colors, speed } => Box::new(Breathing::new(colors.clone(), *speed)),
        EffectSpec::Wave {
            speed,
            direction,
            colors,
        } => Box::new(Wave::new(*speed, *direction, colors.clone())),
        EffectSpec::Spectrum { speed, colors } => Box::new(Spectrum::new(*speed, colors.clone())),
        EffectSpec::Ripple { colors, speed } => Box::new(Ripple::new(colors.clone(), *speed)),
        EffectSpec::Fade { colors, speed } => Box::new(Fade::new(colors.clone(), *speed)),
        EffectSpec::Scene {
            scene,
            colors,
            speed,
            direction,
        } => scene::build(*scene, colors.clone(), *speed, *direction),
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
