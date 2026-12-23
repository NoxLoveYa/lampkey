//! Spec to effect.

use led_core::{Direction, EffectSpec, Rgb};

use crate::{
    Effect, Params,
    builtin::{Breathing, Fade, Paint, Ripple, Spectrum, Static, Wave},
    scene,
};

/// A fresh effect instance for `spec` (its own state). The spec is not validated here: the caller
/// validates the profile first (`Profile::validate`).
pub fn build(spec: &EffectSpec) -> Box<dyn Effect> {
    // Speed 1.0 and `Right` stand in where the spec has none.
    let params = |colors: &[Rgb], speed: f32, direction: Direction| Params {
        dials: spec.settings().cloned().unwrap_or_default(),
        ..Params::new(colors.to_vec(), speed, direction)
    };
    match spec {
        EffectSpec::Static {
            colors, direction, ..
        } => Box::new(Static::new(params(colors, 1.0, *direction))),
        EffectSpec::Paint { keys } => Box::new(Paint::new(keys.clone())),
        EffectSpec::Breathing { colors, speed, .. } => {
            Box::new(Breathing::new(params(colors, *speed, Direction::Right)))
        }
        EffectSpec::Wave {
            speed,
            direction,
            colors,
            ..
        } => Box::new(Wave::new(params(colors, *speed, *direction))),
        EffectSpec::Spectrum { speed, colors, .. } => {
            Box::new(Spectrum::new(params(colors, *speed, Direction::Right)))
        }
        EffectSpec::Ripple { colors, speed, .. } => {
            Box::new(Ripple::new(params(colors, *speed, Direction::Right)))
        }
        EffectSpec::Fade { colors, speed, .. } => {
            Box::new(Fade::new(params(colors, *speed, Direction::Right)))
        }
        EffectSpec::Scene {
            scene,
            colors,
            speed,
            direction,
            ..
        } => scene::build(*scene, params(colors, *speed, *direction)),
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
