//! How a preset moves, for the filters of the preset list: still, moves, or reacts to typing.

use serde::{Deserialize, Serialize};

use crate::effect::{EffectKind, Layer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    /// Plain colours and painted keys only.
    Still,
    /// Moves by itself and does not answer key presses.
    Moves,
    /// Answers key presses, whether or not something else in it moves too.
    Reacts,
}

/// Hidden and fully transparent layers do not count.
pub fn motion(layers: &[Layer]) -> Motion {
    let mut active = layers.iter().filter(|l| l.is_active());
    if active.clone().any(|l| l.effect.needs_input()) {
        Motion::Reacts
    } else if active.any(|l| !matches!(l.effect.kind(), EffectKind::Static | EffectKind::Paint)) {
        Motion::Moves
    } else {
        Motion::Still
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::EffectSpec;

    #[test]
    fn typing_wins_over_movement_and_hidden_layers_do_not_count() {
        use EffectKind::*;
        let layer = |kind| Layer::new(EffectSpec::default_for(kind));
        let hidden = |kind| Layer {
            enabled: false,
            ..layer(kind)
        };
        let clear = |kind| Layer {
            opacity: 0.0,
            ..layer(kind)
        };
        for (layers, want) in [
            (vec![layer(Static), layer(Paint)], Motion::Still),
            (vec![layer(Wave)], Motion::Moves),
            (
                vec![layer(Scene(crate::Scene::Fireflies)), layer(Static)],
                Motion::Moves,
            ),
            (vec![layer(Wave), layer(Ripple)], Motion::Reacts),
            (vec![layer(Fade), layer(Static)], Motion::Reacts),
            (
                vec![hidden(Ripple), clear(Wave), layer(Static)],
                Motion::Still,
            ),
        ] {
            assert_eq!(motion(&layers), want, "{layers:?}");
        }
    }
}
