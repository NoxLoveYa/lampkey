//! What the effect picker reads from a preset of one layer.

use led_core::{Layer, preset::Preset};

use crate::{layer_view, presets::Entry};

/// The layer of a preset of one layer, of any effect: what the effect picker offers.
pub(super) fn layer_of(preset: &Preset) -> Option<&Layer> {
    match preset.layers.as_slice() {
        [layer] if preset.kind == led_core::preset::Kind::Effect => Some(layer),
        _ => None,
    }
}

/// The name of `layer` came with its effect or with a preset of it, so the next choice may take it away. Also after
/// the effect was tweaked, and when a name the user typed happens to be the same.
pub(super) fn named_by_choice(local: [&[Entry]; 3], layer: &Layer) -> bool {
    let kind = layer.effect.kind();
    let of_preset = |e: &Entry| {
        e.title == layer.name
            && e.preset()
                .and_then(layer_of)
                .is_some_and(|l| l.effect.kind() == kind)
    };
    layer.name == kind.label()
        || layer.name == layer_view::effect_name(layer)
        || local.into_iter().flatten().any(of_preset)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec, preset::Meta};

    use super::*;
    use crate::presets::{Source, builtin};

    fn fresh(kind: EffectKind) -> Layer {
        Layer::new(EffectSpec::default_for(kind))
    }

    fn entry(source: Source, key: &str, name: &str, layer: &Layer) -> Entry {
        let preset = Preset::from_layer(layer, name, Meta::default(), None);
        Entry {
            key: key.into(),
            source,
            file: None,
            title: name.into(),
            item: Ok(preset),
            online: None,
        }
    }

    #[test]
    fn a_name_that_came_with_a_choice_is_known_for_every_effect() {
        let built = builtin();
        let mut scene = crate::thumbs::demo_layer(EffectKind::Scene(led_core::Scene::ALL[0]));
        let yours = [entry(Source::Yours, "yours/a.json", "Mine", &scene)];
        let local = [&built[..], &yours, &[]];
        scene.name = "Mine".into();
        assert!(named_by_choice(local, &scene));
        layer_view::set_speed(&mut scene.effect, 1.3);
        assert!(named_by_choice(local, &scene), "after a tweak");
        scene.name = "Desk glow".into();
        assert!(!named_by_choice(local, &scene), "the user typed it");
        let mut wave = fresh(EffectKind::Wave);
        for (name, by_choice) in [("Rainbow", true), ("Wave", true), ("Mine", false)] {
            wave.name = name.into();
            assert_eq!(named_by_choice(local, &wave), by_choice, "{name}");
        }
    }
}
