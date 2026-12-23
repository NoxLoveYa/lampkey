//! The role of each layer of a preset, as the site and the fx-lab name it.

use led_core::{EffectKind, Layer, effect::Role};

/// What each layer does in its pile, the top one first as in the file. Only the lowest is the base: an
/// effect of that role lying higher adds its movement, or its colour when it is still, as the app words it.
pub(crate) fn roles(layers: &[Layer]) -> Vec<&'static str> {
    let lowest = layers.len().saturating_sub(1);
    layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let kind = layer.effect.kind();
            match kind.role() {
                Role::Base if i == lowest => "base",
                Role::Base if kind == EffectKind::Static => "colour",
                Role::Base | Role::Animated => "animated",
                Role::Reactive => "reactive",
                Role::Painted => "painted",
            }
        })
        .collect()
}
