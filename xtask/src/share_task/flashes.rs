//! A shared preset flashes no more than WCAG 2.3.1 allows before anyone is asked to approve it: a stranger's preset
//! must not flash a keyboard in a way that can trigger seizures. It is played as `effects::flash` does, on every
//! layout the app ships and the preset's own, with its painted keys and masks placed as the app places them.

use std::{collections::BTreeSet, time::Duration};

use effects::flash::{Scope, Verdict, check};
use led_core::{
    Layer, Layout,
    preset::{Preset, ResolveOptions, apply_map, resolve},
};
use provider_wooting::models;

use crate::presets_task::layouts::{self, REFERENCE_LAYOUT};

/// How long one preset may be played: four cores of a GitHub runner play the shipped ones in seconds.
const LIMIT: Duration = Duration::from_secs(5 * 60);

/// The ids of the layouts the app ships.
fn shipped() -> impl Iterator<Item = String> {
    models::all()
        .iter()
        .flat_map(|m| m.variants.iter().map(move |&v| models::layout_id(m, v)))
}

/// `preset` as the app shows it on `target`: see `gui::presets::mapped`.
fn placed(preset: &Preset, target: &Layout) -> Vec<Layer> {
    if !preset.needs_mapping() {
        return preset.layers.clone();
    }
    let made_on = preset.layout.as_ref().map(|l| l.id.as_str());
    let source = made_on.and_then(layouts::load).unwrap_or_else(|| Layout {
        keys: Vec::new(),
        ..target.clone()
    });
    let plan = resolve(
        &source,
        target,
        &preset.used_keys(),
        ResolveOptions::default(),
    );
    apply_map(&preset.layers, &plan.initial_map(), &BTreeSet::new())
        .unwrap_or_else(|_| preset.layers.clone())
}

/// The layouts `preset` is played on: its own first, then the one the thumbnails use, then all the others.
fn stages(preset: &Preset) -> Vec<(Layout, Vec<Layer>)> {
    let own = preset.layout.as_ref().map(|l| l.id.clone());
    let mut ids: Vec<String> = own
        .into_iter()
        .chain([REFERENCE_LAYOUT.to_owned()])
        .collect();
    ids.extend(shipped());
    let mut seen = BTreeSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    ids.iter()
        .filter_map(|id| layouts::load(id))
        .map(|layout| {
            let layers = placed(preset, &layout);
            (layout, layers)
        })
        .collect()
}

/// `Some` says why `preset` does not pass.
pub fn flashes(preset: &Preset) -> Option<String> {
    said(check(&stages(preset), Scope::SHARED, LIMIT))
}

fn said(verdict: Verdict) -> Option<String> {
    match verdict {
        Verdict::Passes => None,
        Verdict::Flashes(flash) => Some(format!(
            "It flashes more often than the guideline WCAG 2.3.1 allows, which can trigger seizures: {flash}. Slow it \
             down, calm its colours, or take out the layer that flickers."
        )),
        Verdict::TooLong => Some(format!(
            "It could not be checked for flashing within {} minutes: use fewer layers.",
            LIMIT.as_secs() / 60
        )),
    }
}

#[cfg(test)]
mod tests {
    use led_core::{EffectSpec, KeyId, Rgb, preset::ONLINE_PRESET_LIMIT};

    use super::*;

    fn preset(json: &str) -> Preset {
        Preset::parse(json, ONLINE_PRESET_LIMIT).unwrap()
    }

    #[test]
    fn every_shipped_layout_and_the_presets_own_are_played() {
        let painted = preset(
            r##"{"schema":2,"name":"x","brightness":1,"layout":{"id":"generic-3x3"},
                "layers":[{"effect":{"type":"paint","keys":{"Grid4":"#ffffff"}}}]}"##,
        );
        let ids: Vec<_> = stages(&painted).iter().map(|s| s.0.id.clone()).collect();
        assert_eq!(ids[0], "generic-3x3");
        for id in shipped() {
            assert!(ids.contains(&id), "{id}");
        }
        assert_eq!(ids.len(), shipped().count() + 1);
    }

    /// A mask on a key that another layout names differently still covers it there.
    #[test]
    fn masks_and_painted_keys_are_placed_as_the_app_places_them() {
        let painted = preset(
            r##"{"schema":2,"name":"x","brightness":1,"layout":{"id":"wooting/60he-ansi"},
                "layers":[{"mask":["Space"],"effect":{"type":"paint","keys":{"Space":"#ff0000"}}}]}"##,
        );
        let split = layouts::load("wooting/60he-v2-ansi-split").unwrap();
        let layers = placed(&painted, &split);
        let EffectSpec::Paint { keys } = &layers[0].effect else {
            panic!("paint")
        };
        assert_eq!(keys.get(&KeyId::SpaceLeft), Some(&Rgb::new(255, 0, 0)));
        assert!(
            layers[0]
                .mask
                .as_ref()
                .unwrap()
                .contains(&KeyId::SpaceRight)
        );
    }

    #[test]
    fn a_strobe_is_told_and_a_calm_preset_is_not() {
        let strobe = preset(
            r##"{"schema":2,"kind":"effect","name":"x","brightness":1,"layers":[{"effect":{"type":"spectrum","speed":4,
                "colors":["#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff",
                          "#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff"]}}]}"##,
        );
        let why = flashes(&strobe).unwrap();
        assert!(why.contains("seizures"), "{why}");
        let calm = preset(
            r##"{"schema":2,"kind":"effect","name":"y","brightness":1,
                "layers":[{"effect":{"type":"static","colors":["#10203f","#3f1020"]}}]}"##,
        );
        assert_eq!(flashes(&calm), None);
        assert!(said(Verdict::TooLong).unwrap().contains("fewer layers"));
    }
}
