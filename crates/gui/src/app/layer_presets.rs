//! What the effect picker reads from the presets: a preset of one layer, and the layers that lie on the base of a larger
//! one ("Ember ripple" over its glow).

use led_core::{Layer, Role, preset::Preset};

use crate::presets::{Entry, Source};

/// The [`layers_of`] of `entry` that are offered as effects and to "Add as a layer". Of a shared preset only those
/// that give light as they are ([`Layer::is_lit`]): the others are on none of its pictures.
pub(super) fn offered(entry: &Entry) -> Vec<(&str, &Layer)> {
    let mut layers = entry.preset().map(layers_of).unwrap_or_default();
    layers.retain(|(_, layer)| entry.source != Source::Online || layer.is_lit());
    layers
}

/// The layers of `preset` a look can take one by one, with their names. The base of several stays with them: alone it
/// would be half a preset.
pub(super) fn layers_of(preset: &Preset) -> Vec<(&str, &Layer)> {
    let alone = preset.layers.len() == 1;
    let layers = preset.layers.iter();
    layers
        .filter(|l| alone || l.effect.kind().role() != Role::Base)
        .map(|l| {
            let own = !alone && !l.name.is_empty();
            (
                if own {
                    l.name.as_str()
                } else {
                    preset.name.as_str()
                },
                l,
            )
        })
        .collect()
}

/// The name of `layer` came with its effect or with a preset of it, so the next choice may take it away. Also after
/// the effect was tweaked, and when a name the user typed happens to be the same.
pub(super) fn named_by_choice(local: [&[Entry]; 3], layer: &Layer) -> bool {
    let kind = layer.effect.kind();
    let mut presets = local.into_iter().flatten().filter_map(Entry::preset);
    layer.name == kind.label()
        || presets.any(|preset| {
            let mut layers = layers_of(preset).into_iter();
            layers.any(|(name, l)| name == layer.name && l.effect.kind() == kind)
        })
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec, preset::Meta};

    use super::*;
    use crate::{
        layer_view,
        presets::{Source, builtin},
    };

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
            item: Ok(std::sync::Arc::new(preset)),
            online: None,
            day: None,
        }
    }

    #[test]
    fn a_stack_offers_what_lies_on_its_base() {
        let mut ripple = fresh(EffectKind::Ripple);
        ripple.name = "Ember ripple".into();
        let mut preset =
            Preset::from_layer(&fresh(EffectKind::Wave), "Embers", Meta::default(), None);
        assert_eq!(
            layers_of(&preset)[0].0,
            "Embers",
            "alone, a base is offered too"
        );
        preset.layers.insert(0, fresh(EffectKind::Fade));
        preset.layers.insert(0, ripple);
        let names: Vec<&str> = layers_of(&preset).iter().map(|l| l.0).collect();
        assert_eq!(names, ["Ember ripple", "Embers"]);
    }

    #[test]
    fn a_layer_of_a_shared_preset_that_gives_no_light_is_not_offered() {
        let darken: [fn(&mut Layer); 3] = [
            |l| l.enabled = false,
            |l| l.brightness = 0.0,
            |l| l.opacity = 0.0,
        ];
        for darken in darken {
            let mut hidden = fresh(EffectKind::Ripple);
            darken(&mut hidden);
            let shared = entry(Source::Online, "online/effect/x", "X", &hidden);
            assert!(offered(&shared).is_empty(), "{hidden:?}");
            // The person's own is theirs to turn up.
            let own = entry(Source::Yours, "yours/x.json", "X", &hidden);
            assert_eq!(offered(&own).len(), 1, "{hidden:?}");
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
