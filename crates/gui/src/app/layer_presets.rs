//! Layer presets: the inspector's Preset menu (`docs/LIGHTING.md` §3.8 and §4). A layer preset is an effect preset: one
//! layer's effect with its colors, speed and direction. This file has the rules as plain functions of entries and
//! layers (the menu's lists, what a pick does to the layer), and the glue that gives them to the window.

use led_core::{EffectKind, EffectSpec, Layer, Rgb, preset::Preset};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{App, SnackAction, layers::layer_kind, lighting::to_color};
use crate::{
    LayerPresetRow, PresetsModel, StripStop, color_list,
    draft::Draft,
    layer_view::{self, Strip},
    presets::{Entry, Source},
};

/// `LayerPresetRow.group`.
const YOURS: i32 = 0;
const DOWNLOADED: i32 = 1;
const BUILT_IN: i32 = 2;
const OTHER_EFFECT: i32 = 3;

/// One preset of a menu list: plain data, so lists compare and are tested without a window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    pub key: String,
    pub name: String,
    pub group: i32,
    pub kind: EffectKind,
    pub strip: Vec<(Rgb, Rgb)>,
    pub yours: bool,
}

/// What the selected layer's menu offers.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Lists {
    /// The layer's effect, grouped Yours, Downloaded, Built in.
    pub here: Vec<Item>,
    /// The other effects ("Colors from other effects"), by effect.
    pub other: Vec<Item>,
    /// The index in `here` of the first preset the layer equals by value; `None` is "Custom".
    pub current: Option<usize>,
}

/// The lists the window shows now (`current` is cheap, so it is not kept): a drag of a slider writes no rows.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    here: Vec<Item>,
    other: Vec<Item>,
}

/// The one layer of `preset` when the inspector can offer it: an effect preset of a layer with colors and no mask. A
/// Paint preset or a masked one names keys, so only the gallery adds it, as a new layer.
fn offered(preset: &Preset) -> Option<&Layer> {
    if preset.kind != led_core::preset::Kind::Effect {
        return None;
    }
    let layer = preset.layers.first()?;
    (layer.effect.colors().is_some() && layer.mask.is_none()).then_some(layer)
}

/// The strip of a row: the colors as the inspector's own strip shows them (a loop for Wave and Spectrum).
fn strip_of(spec: &EffectSpec) -> Vec<(Rgb, Rgb)> {
    match spec.colors().unwrap_or_default() {
        [] => Vec::new(),
        [only] => vec![(*only, *only)],
        colors => color_list::strip_pairs(colors, layer_view::strip(spec).unwrap_or(Strip::Open)),
    }
}

/// The menu for `layer`, from the presets on this computer in the order `[built in, Yours, downloaded]`. Every group
/// goes by name, but the built-in ones keep their own order (Rainbow first). A preset this build cannot read is not
/// listed: its effect is not known.
pub(crate) fn lists(local: [&[Entry]; 3], layer: &Layer) -> Lists {
    let kind = layer.effect.kind();
    if kind == EffectKind::Paint {
        return Lists::default();
    }
    let [builtin, yours, downloaded] = local;
    let mut all: Vec<(i32, &Entry, &Layer)> = Vec::new();
    for (entries, group) in [
        (yours, YOURS),
        (downloaded, DOWNLOADED),
        (builtin, BUILT_IN),
    ] {
        let mut offers: Vec<(&Entry, &Layer)> = entries
            .iter()
            .filter_map(|e| Some((e, offered(e.preset()?)?)))
            .collect();
        if group != BUILT_IN {
            offers.sort_by_cached_key(|(e, _)| e.title.to_lowercase());
        }
        all.extend(offers.into_iter().map(|(e, l)| (group, e, l)));
    }
    let item = |group: i32, entry: &Entry, offer: &Layer| Item {
        key: entry.key.clone(),
        name: entry.title.clone(),
        group,
        kind: offer.effect.kind(),
        strip: strip_of(&offer.effect),
        yours: entry.source == Source::Yours,
    };
    let of = |k: EffectKind| all.iter().filter(move |(_, _, l)| l.effect.kind() == k);
    let here: Vec<Item> = of(kind).map(|&(g, e, l)| item(g, e, l)).collect();
    let current = of(kind).position(|(_, _, l)| l.effect == layer.effect);
    let other = EffectKind::ALL
        .into_iter()
        .filter(|&k| k != kind && k != EffectKind::Paint)
        .flat_map(|k| of(k).map(|&(_, e, l)| item(OTHER_EFFECT, e, l)))
        .collect();
    Lists {
        here,
        other,
        current,
    }
}

/// `layer` after picking `preset` (`docs/LIGHTING.md` §4.2): the effect is the preset's; the mask, the enabled flag,
/// the opacity and the brightness stay. The name becomes the preset's when it is empty or the name of the preset the
/// layer matched before (`matched`); a name the person gave stays. `None` when the preset cannot be applied.
pub(crate) fn applied(layer: &Layer, preset: &Preset, matched: Option<&str>) -> Option<Layer> {
    let offer = offered(preset).filter(|_| layer.effect.kind() != EffectKind::Paint)?;
    let mut next = layer.clone();
    next.effect = offer.effect.clone();
    if layer.name.is_empty() || matched == Some(layer.name.as_str()) {
        next.name = preset.name.clone();
    }
    Some(next)
}

/// `layer` with only the color list of `preset`: the effect, speed, direction and name stay. `None` when the list is
/// the same already, or the layer or the preset has no colors.
pub(crate) fn recolored(layer: &Layer, preset: &Preset) -> Option<Layer> {
    let colors = offered(preset)?.effect.colors()?;
    let mut next = layer.clone();
    let list = next.effect.colors_mut()?;
    if list.as_slice() == colors {
        return None;
    }
    *list = colors.to_vec();
    Some(next)
}

fn row_of(item: &Item) -> LayerPresetRow {
    let strip = item
        .strip
        .iter()
        .map(|&(a, b)| StripStop {
            a: to_color(a),
            b: to_color(b),
        })
        .collect::<Vec<_>>();
    LayerPresetRow {
        key: item.key.as_str().into(),
        name: item.name.as_str().into(),
        group: item.group,
        kind: layer_kind(item.kind),
        strip: ModelRc::new(VecModel::from(strip)),
        yours: item.yours,
    }
}

impl App {
    /// Gives the menu its models, answers its callbacks, and fills it. Called once, after `presets_init`.
    pub(crate) fn layer_presets_init(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let m = window.global::<PresetsModel>();
        m.set_layer_presets(ModelRc::from(self.preset_models.layer_presets.clone()));
        m.set_other_color_presets(ModelRc::from(self.preset_models.other_colors.clone()));
        let weak = self.me.clone();
        m.on_apply_layer_preset({
            let weak = weak.clone();
            move |key| {
                if let Some(a) = weak.upgrade() {
                    a.apply_layer_preset(&key, false);
                }
            }
        });
        m.on_apply_layer_colors({
            let weak = weak.clone();
            move |key| {
                if let Some(a) = weak.upgrade() {
                    a.apply_layer_preset(&key, true);
                }
            }
        });
        m.on_rename_preset({
            let weak = weak.clone();
            move |key, name| {
                weak.upgrade()
                    .map(|a| a.rename_preset(&key, &name))
                    .unwrap_or_default()
                    .into()
            }
        });
        m.on_delete_preset({
            let weak = weak.clone();
            move |key| {
                if let Some(a) = weak.upgrade() {
                    a.delete_preset(&key);
                }
            }
        });
        m.on_compact_changed(move || {
            if let Some(a) = weak.upgrade() {
                a.sync_add_options();
            }
        });
        self.sync_layer_presets();
    }

    /// The selected layer, or the files, changed: the menu's lists and its current row follow. The rows are written
    /// only when they differ, so an edit that leaves the lists alone (a slider) only moves `current`.
    pub(crate) fn sync_layer_presets(&self) {
        let (lists, changed) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let lists = s
                .draft
                .as_ref()
                .and_then(Draft::selected_layer)
                .map(|layer| lists(s.presets.local(), layer))
                .unwrap_or_default();
            let shown = &mut s.presets.layer_menu;
            let changed = (shown.here != lists.here, shown.other != lists.other);
            if changed.0 {
                shown.here.clone_from(&lists.here);
            }
            if changed.1 {
                shown.other.clone_from(&lists.other);
            }
            (lists, changed)
        };
        if changed.0 {
            self.preset_models
                .layer_presets
                .set_vec(lists.here.iter().map(row_of).collect::<Vec<_>>());
        }
        if changed.1 {
            self.preset_models
                .other_colors
                .set_vec(lists.other.iter().map(row_of).collect::<Vec<_>>());
        }
        self.with_presets(|m| m.set_layer_preset_current(lists.current.map_or(-1, |i| i as i32)));
    }

    /// A pick in the menu: the preset's whole effect, or only its colors (`colors_only`), goes into the selected
    /// layer like any edit. A toast offers Undo until the next edit.
    fn apply_layer_preset(&self, key: &str, colors_only: bool) {
        let picked = {
            let s = self.state.borrow();
            (|| {
                let preset = s.presets.entry(key)?.preset()?.clone();
                let draft = s.draft.as_ref()?;
                let (index, layer) = (draft.selected()?, draft.selected_layer()?.clone());
                let menu = lists(s.presets.local(), &layer);
                let matched = menu.current.map(|i| menu.here[i].name.clone());
                let after = if colors_only {
                    recolored(&layer, &preset)?
                } else {
                    applied(&layer, &preset, matched.as_deref())?
                };
                (after != layer).then_some((index, layer, after, preset.name))
            })()
        };
        let Some((index, before, after, name)) = picked else {
            return;
        };
        let to = after.clone();
        if !self
            .with_draft(|d| d.edit_layer(index, |l| *l = to))
            .unwrap_or(false)
        {
            return;
        }
        self.state.borrow_mut().color_index = 0;
        self.pull_picker_from_layer();
        self.edited(true);
        let text = if colors_only {
            format!("Applied colors of {name}")
        } else {
            format!("Applied {name}")
        };
        self.show_snack_action(
            &text,
            SnackAction::UndoLayer {
                index,
                before: Box::new(before),
                after: Box::new(after),
            },
        );
    }

    /// "Undo" of the toast: the layer gets back what it was, when it is still as the pick left it.
    pub(crate) fn undo_layer(&self, index: usize, before: Layer, after: &Layer) {
        let done = self
            .with_draft(|d| {
                d.profile().layers.get(index) == Some(after) && d.edit_layer(index, |l| *l = before)
            })
            .unwrap_or(false);
        if done {
            self.state.borrow_mut().color_index = 0;
            self.pull_picker_from_layer();
            self.edited(true);
        }
        self.with_model(|m| m.set_snack_open(false));
    }

    /// The menu's inline rename of a preset of Yours: `""` when it was renamed, else the text to show under the row.
    fn rename_preset(&self, key: &str, name: &str) -> String {
        let entry = self
            .state
            .borrow()
            .presets
            .entry(key)
            .filter(|e| e.source == Source::Yours)
            .cloned();
        let (Some(entry), Some(store)) = (entry, self.store()) else {
            return "Couldn't find that preset.".to_owned();
        };
        match store.rename(&entry, name) {
            Ok(_) => {
                self.reload_yours();
                self.sync_presets_ui();
                String::new()
            }
            Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => e.to_string(),
            Err(e) => format!("Couldn't rename: {e}"),
        }
    }

    /// The menu's delete of a preset of Yours: no question, the toast's Undo saves it again. Layers made from it keep
    /// their effect, since a profile holds values.
    fn delete_preset(&self, key: &str) {
        let entry = self
            .state
            .borrow()
            .presets
            .entry(key)
            .filter(|e| e.source == Source::Yours)
            .cloned();
        let (Some(entry), Some(store)) = (entry, self.store()) else {
            return;
        };
        let Some(preset) = entry.preset().cloned() else {
            return;
        };
        match store.delete(&entry) {
            Ok(()) => {
                self.stop_try();
                self.reload_yours();
                self.sync_presets_ui();
                self.show_snack_action(
                    &format!("Deleted {}", preset.name),
                    SnackAction::UndoDeletePreset(Box::new(preset)),
                );
            }
            Err(e) => self.show_error(&format!("Couldn't delete {}: {e}", entry.title)),
        }
    }

    /// "Undo" of the toast: the preset is saved again (its file may get a `-2` suffix when the name was taken).
    pub(crate) fn undo_delete_preset(&self, preset: &Preset) {
        let Some(store) = self.store() else {
            return;
        };
        match store.save(preset) {
            Ok(_) => {
                self.reload_yours();
                self.sync_presets_ui();
                self.show_snack(&format!("Restored {}", preset.name));
            }
            Err(e) => self.show_error(&format!("Couldn't restore {}: {e}", preset.name)),
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{Direction, preset::Meta};

    use super::*;
    use crate::presets::builtin;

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

    fn wave(speed: f32, direction: Direction, colors: &[&str]) -> Layer {
        Layer::new(EffectSpec::Wave {
            speed,
            direction,
            colors: colors.iter().map(|c| c.parse().unwrap()).collect(),
        })
    }

    fn names(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.name.as_str()).collect()
    }

    fn fresh(kind: EffectKind) -> Layer {
        Layer::new(EffectSpec::default_for(kind))
    }

    #[test]
    fn a_fresh_wave_matches_rainbow_and_a_fresh_spectrum_matches_spectrum() {
        let built = builtin();
        for (kind, name) in [
            (EffectKind::Wave, "Rainbow"),
            (EffectKind::Spectrum, "Spectrum"),
        ] {
            let menu = lists([&built, &[], &[]], &fresh(kind));
            let current = menu.current.unwrap_or_else(|| panic!("{kind:?} is Custom"));
            assert_eq!(menu.here[current].name, name);
        }
        let menu = lists([&built, &[], &[]], &fresh(EffectKind::Static));
        assert_eq!(menu.current, None, "no built-in is a lone orange");
    }

    #[test]
    fn an_edited_color_or_speed_gives_custom() {
        let built = builtin();
        let mut layer = fresh(EffectKind::Wave);
        layer.effect.colors_mut().unwrap()[0] = Rgb::new(1, 2, 3);
        assert_eq!(lists([&built, &[], &[]], &layer).current, None);
        let mut layer = fresh(EffectKind::Wave);
        layer_view::set_speed(&mut layer.effect, 1.3);
        assert_eq!(lists([&built, &[], &[]], &layer).current, None);
        // The name, opacity and the like are not the look.
        let mut layer = fresh(EffectKind::Wave);
        layer.name = "Mine".into();
        layer.opacity = 0.5;
        assert!(lists([&built, &[], &[]], &layer).current.is_some());
    }

    #[test]
    fn the_menu_goes_yours_then_downloaded_then_built_in() {
        let built = builtin();
        let look = wave(1.0, Direction::Right, &["#010203", "#040506"]);
        let yours = [
            entry(Source::Yours, "yours/b.json", "beta", &look),
            entry(Source::Yours, "yours/a.json", "Alpha", &look),
        ];
        let downloaded = [
            entry(Source::Online, "online/z", "Zed", &look),
            entry(Source::Online, "online/c", "cee", &look),
        ];
        let menu = lists([&built, &yours, &downloaded], &fresh(EffectKind::Wave));
        let groups: Vec<i32> = menu.here.iter().map(|i| i.group).collect();
        assert_eq!(
            &groups[..6],
            &[YOURS, YOURS, DOWNLOADED, DOWNLOADED, BUILT_IN, BUILT_IN]
        );
        assert!(groups[4..].iter().all(|&g| g == BUILT_IN));
        assert_eq!(
            names(&menu.here)[..6],
            ["Alpha", "beta", "cee", "Zed", "Rainbow", "Ocean wave"],
            "by name, except the built-in ones: their own order"
        );
        assert_eq!(menu.here.len(), 4 + 8, "8 built-in Wave presets");
        assert!(menu.here.iter().all(|i| i.kind == EffectKind::Wave));
        assert_eq!(
            menu.here.iter().filter(|i| i.yours).count(),
            2,
            "only Yours can be renamed or deleted"
        );
        assert_eq!(menu.here[0].key, "yours/a.json");
        assert_eq!(
            menu.here[0].strip.len(),
            2,
            "a loop of 2 colors has 2 pieces"
        );
    }

    #[test]
    fn other_effects_come_by_effect_without_paint_masks_or_the_layers_own_kind() {
        let built = builtin();
        let mut masked = Layer::new(EffectSpec::solid(Rgb::new(9, 9, 9)));
        masked.mask = Some([led_core::KeyId::KeyW].into());
        let yours = [
            entry(Source::Yours, "yours/m.json", "Masked", &masked),
            entry(
                Source::Yours,
                "yours/s.json",
                "Mine",
                &Layer::new(EffectSpec::solid(Rgb::new(1, 1, 1))),
            ),
        ];
        let menu = lists([&built, &yours, &[]], &fresh(EffectKind::Wave));
        assert!(menu.other.iter().all(|i| i.group == OTHER_EFFECT));
        let kinds: Vec<EffectKind> = menu.other.iter().map(|i| i.kind).collect();
        let mut seen: Vec<EffectKind> = Vec::new();
        for k in &kinds {
            if seen.last() != Some(k) {
                assert!(!seen.contains(k), "{k:?} is in one run");
                seen.push(*k);
            }
        }
        assert_eq!(
            seen,
            [
                EffectKind::Static,
                EffectKind::Breathing,
                EffectKind::Spectrum,
                EffectKind::Ripple,
                EffectKind::Fade
            ]
        );
        // 6 Static built-ins + 4 + 4 + 4 + 4 = 22, and Mine; not Masked, not the paint preset, not Wave.
        assert_eq!(menu.other.len(), 23);
        assert_eq!(menu.other[0].name, "Mine", "Yours first in a group");
        assert!(menu.other.iter().all(|i| i.name != "Masked"));
        assert!(menu.other.iter().all(|i| i.name != "Movement keys"));
    }

    #[test]
    fn a_paint_layer_has_no_menu_and_unreadable_files_are_not_listed() {
        let built = builtin();
        let paint = Layer::new(EffectSpec::default_for(EffectKind::Paint));
        assert_eq!(lists([&built, &[], &[]], &paint), Lists::default());
        let broken = Entry {
            item: Err(crate::presets::Unreadable {
                why: "Needs a newer led-setter".into(),
                newer: true,
            }),
            ..entry(Source::Yours, "yours/x.json", "X", &fresh(EffectKind::Wave))
        };
        let menu = lists([&[], &[broken], &[]], &fresh(EffectKind::Wave));
        assert!(menu.here.is_empty() && menu.other.is_empty());
    }

    fn preset_of(layer: &Layer, name: &str) -> Preset {
        Preset::from_layer(layer, name, Meta::default(), None)
    }

    #[test]
    fn applying_keeps_the_mask_the_flag_the_opacity_and_the_brightness() {
        let mut layer = wave(2.0, Direction::Left, &["#111111"]);
        layer.mask = Some([led_core::KeyId::KeyW, led_core::KeyId::KeyA].into());
        layer.enabled = false;
        layer.opacity = 0.4;
        layer.brightness = 0.7;
        layer.name = "Mine".into();
        let mut look = wave(0.8, Direction::Up, &["#ff2fb3", "#7a2cff", "#00e5ff"]);
        look.opacity = 0.1;
        look.brightness = 0.2;
        look.mask = None;
        let next = applied(&layer, &preset_of(&look, "Synthwave"), None).unwrap();
        assert_eq!(
            next.effect, look.effect,
            "type, colors, speed and direction"
        );
        assert_eq!(next.mask, layer.mask);
        assert!(!next.enabled);
        assert_eq!((next.opacity, next.brightness), (0.4, 0.7));
    }

    #[test]
    fn the_layer_takes_the_presets_name_unless_the_person_renamed_it() {
        let look = preset_of(&fresh(EffectKind::Spectrum), "Spectrum");
        let mut layer = fresh(EffectKind::Wave);
        let wave_look = preset_of(&wave(0.8, Direction::Up, &["#010101"]), "Night");
        // No name: it takes the preset's.
        assert_eq!(applied(&layer, &wave_look, None).unwrap().name, "Night");
        // The name of the preset it matched before: also taken.
        layer.name = "Rainbow".into();
        assert_eq!(
            applied(&layer, &wave_look, Some("Rainbow")).unwrap().name,
            "Night"
        );
        // A name the person gave stays, also when it looks like a preset's.
        layer.name = "Rainbow".into();
        assert_eq!(applied(&layer, &wave_look, None).unwrap().name, "Rainbow");
        layer.name = "Desk glow".into();
        assert_eq!(
            applied(&layer, &wave_look, Some("Rainbow")).unwrap().name,
            "Desk glow"
        );
        // Another effect's preset still replaces the effect.
        assert_eq!(
            applied(&layer, &look, None).unwrap().effect.kind(),
            EffectKind::Spectrum
        );
    }

    #[test]
    fn paint_and_masked_presets_and_paint_layers_are_not_applied() {
        let layer = fresh(EffectKind::Wave);
        let paint = preset_of(&Layer::new(EffectSpec::default_for(EffectKind::Paint)), "P");
        assert!(applied(&layer, &paint, None).is_none());
        assert!(recolored(&layer, &paint).is_none());
        let mut masked = fresh(EffectKind::Static);
        masked.mask = Some([led_core::KeyId::KeyW].into());
        assert!(applied(&layer, &preset_of(&masked, "M"), None).is_none());
        let paint_layer = Layer::new(EffectSpec::default_for(EffectKind::Paint));
        let plain = preset_of(&fresh(EffectKind::Wave), "W");
        assert!(applied(&paint_layer, &plain, None).is_none());
        assert!(recolored(&paint_layer, &plain).is_none());
    }

    #[test]
    fn colors_only_keeps_the_effect_speed_direction_and_name() {
        let mut layer = wave(1.7, Direction::Down, &["#111111", "#222222"]);
        layer.name = "Mine".into();
        let ripple = preset_of(
            &Layer::new(EffectSpec::Ripple {
                colors: vec![Rgb::new(1, 2, 3), Rgb::new(4, 5, 6), Rgb::new(7, 8, 9)],
                speed: 0.3,
            }),
            "Ice ripple",
        );
        let next = recolored(&layer, &ripple).unwrap();
        assert_eq!(
            next.effect,
            EffectSpec::Wave {
                speed: 1.7,
                direction: Direction::Down,
                colors: vec![Rgb::new(1, 2, 3), Rgb::new(4, 5, 6), Rgb::new(7, 8, 9)],
            }
        );
        assert_eq!(next.name, "Mine");
        // The same list again changes nothing.
        assert!(recolored(&next, &ripple).is_none());
    }

    #[test]
    fn rainbow_from_the_built_ins_is_the_old_rainbow_button() {
        let built = builtin();
        let rainbow = built
            .iter()
            .find(|e| e.key == "builtin/effect/rainbow")
            .and_then(|e| e.preset())
            .unwrap();
        let mut layer = wave(1.0, Direction::Right, &["#010203"]);
        layer.name = "Keep".into();
        let next = recolored(&layer, rainbow).unwrap();
        assert_eq!(
            next.effect.colors().unwrap(),
            led_core::effect::rainbow_palette().as_slice()
        );
        assert_eq!(next.name, "Keep");
    }
}
