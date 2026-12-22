//! Layer presets: the inspector's Preset menu (`docs/LIGHTING.md` §3.8 and §4). A layer preset is an effect preset: one
//! layer's effect with its colors, speed and direction. This file has the rules as plain functions of entries and
//! layers (the menu's lists, what a pick does to the layer), and the glue that gives them to the window.

use led_core::{EffectKind, EffectSpec, Layer, ProfileId, Rgb, preset::Preset};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{App, layers::layer_kind, stage::to_color};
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

/// What the selected layer's menu offers: `Shown`'s lists in one piece, for the tests.
#[cfg(test)]
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Lists {
    /// The layer's effect, grouped Yours, Downloaded, Built in.
    pub here: Vec<Item>,
    /// The other effects ("Colors from other effects"), by effect.
    pub other: Vec<Item>,
    /// The index in `here` of the first preset the layer equals by value; `None` is "Custom".
    pub current: Option<usize>,
}

/// The lists the window shows now, and what they were built for (the layer's effect kind and the generation of the
/// files, `PresetsState::generation`). While both stay the same the lists are not built again, so a drag of a slider
/// only looks for `current`.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    built_for: (Option<EffectKind>, u64),
    here: Vec<Item>,
    other: Vec<Item>,
    /// The effect of each row of `here`: what `current` compares a layer with.
    effects: Vec<EffectSpec>,
    /// How many times the lists were built: the tests read it to see that a slider builds nothing.
    pub(crate) builds: usize,
}

impl Shown {
    /// Builds the lists for `kind` (`None`: no layer) unless they are those of `built_for`. Returns which of
    /// `here` and `other` differ from what the window shows.
    pub(super) fn refresh(
        &mut self,
        local: [&[Entry]; 3],
        kind: Option<EffectKind>,
        generation: u64,
    ) -> (bool, bool) {
        if self.built_for == (kind, generation) {
            return (false, false);
        }
        self.builds += 1;
        self.built_for = (kind, generation);
        let built = kind.map(|k| build(local, k)).unwrap_or_default();
        let changed = (self.here != built.here, self.other != built.other);
        (self.here, self.other, self.effects) = (built.here, built.other, built.effects);
        changed
    }

    /// The index in `here` of the first preset `effect` equals by value.
    fn current(&self, effect: &EffectSpec) -> Option<usize> {
        self.effects.iter().position(|e| e == effect)
    }

    /// Whether `name` is one a layer takes from a preset of its effect: it was not given by the person.
    fn is_preset_name(&self, name: &str) -> bool {
        self.here.iter().any(|i| i.name == name)
    }
}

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
#[cfg(test)]
pub(crate) fn lists(local: [&[Entry]; 3], layer: &Layer) -> Lists {
    let Built {
        here,
        other,
        effects,
    } = build(local, layer.effect.kind());
    let current = effects.iter().position(|e| *e == layer.effect);
    Lists {
        here,
        other,
        current,
    }
}

/// The rows of the menu for an effect of `kind`, and the effect of each row of `here`.
#[derive(Default)]
struct Built {
    here: Vec<Item>,
    other: Vec<Item>,
    effects: Vec<EffectSpec>,
}

fn build(local: [&[Entry]; 3], kind: EffectKind) -> Built {
    if kind == EffectKind::Paint {
        return Built::default();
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
    let effects = of(kind).map(|(_, _, l)| l.effect.clone()).collect();
    let other = EffectKind::ALL
        .into_iter()
        .filter(|&k| k != kind && k != EffectKind::Paint)
        .flat_map(|k| of(k).map(|&(_, e, l)| item(OTHER_EFFECT, e, l)))
        .collect();
    Built {
        here,
        other,
        effects,
    }
}

/// `layer` after picking `preset` (`docs/LIGHTING.md` §4.2): the effect is the preset's; the mask, the enabled flag,
/// the opacity and the brightness stay. The name becomes the preset's when it is empty or the name of a preset of
/// the layer's effect (`auto_named`, `Shown::is_preset_name`: the layer took it on an earlier pick, and the effect
/// may have been tweaked or another preset may have the same look since); a name the person gave stays. `None` when
/// the preset cannot be applied.
pub(crate) fn applied(layer: &Layer, preset: &Preset, auto_named: bool) -> Option<Layer> {
    let offer = offered(preset).filter(|_| layer.effect.kind() != EffectKind::Paint)?;
    let mut next = layer.clone();
    next.effect = offer.effect.clone();
    if layer.name.is_empty() || auto_named {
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

/// What the menu's rename says when another preset has the name.
const NAME_TAKEN: &str = "A preset with this name exists";

/// Whether a preset other than the one with `key` is named `name` (letters of any case are the same): a built-in
/// one, one of Yours or a downloaded one. The Save dialog does not ask this; a rename does, so the menu never lists
/// two rows a person cannot tell apart.
fn name_taken(local: [&[Entry]; 3], key: &str, name: &str) -> bool {
    let name = name.trim().to_lowercase();
    local
        .into_iter()
        .flatten()
        .any(|e| e.key != key && e.title.to_lowercase() == name)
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
        m.set_layer_group_counts(ModelRc::from(self.preset_models.group_counts.clone()));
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

    /// The selected layer, or the files, changed: the menu's lists and its current row follow. The lists are built
    /// again only for another effect or other files, and written only when they differ, so an edit that leaves the
    /// lists alone (a slider) only moves `current`.
    pub(crate) fn sync_layer_presets(&self) {
        let (here, other, current) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let layer = s.draft.as_ref().and_then(Draft::selected_layer);
            let changed = s.presets.refresh_layer_menu(layer.map(|l| l.effect.kind()));
            let shown = &s.presets.layer_menu;
            let current = layer.and_then(|l| shown.current(&l.effect));
            (
                changed.0.then(|| shown.here.clone()),
                changed.1.then(|| shown.other.clone()),
                current,
            )
        };
        if let Some(here) = here {
            let mut counts = [0; 3];
            for item in &here {
                counts[item.group as usize] += 1;
            }
            self.preset_models.group_counts.set_vec(counts.to_vec());
            self.preset_models
                .layer_presets
                .set_vec(here.iter().map(row_of).collect::<Vec<_>>());
        }
        if let Some(other) = other {
            self.preset_models
                .other_colors
                .set_vec(other.iter().map(row_of).collect::<Vec<_>>());
        }
        self.with_presets(|m| m.set_layer_preset_current(current.map_or(-1, |i| i as i32)));
    }

    /// A pick in the menu: the preset's whole effect, or only its colors (`colors_only`), goes into the selected
    /// layer like any edit. A toast offers Undo until the next edit.
    fn apply_layer_preset(&self, key: &str, colors_only: bool) {
        let picked = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            (|| {
                let preset = s.presets.entry(key)?.preset()?.clone();
                let draft = s.draft.as_ref()?;
                let (index, layer) = (draft.selected()?, draft.selected_layer()?.clone());
                s.presets.refresh_layer_menu(Some(layer.effect.kind()));
                let auto_named = s.presets.layer_menu.is_preset_name(&layer.name);
                let after = if colors_only {
                    recolored(&layer, &preset)?
                } else {
                    applied(&layer, &preset, auto_named)?
                };
                let profile = draft.profile().id.clone();
                (after != layer).then_some((profile, index, layer, after, preset.name))
            })()
        };
        let Some((profile, index, before, after, name)) = picked else {
            return;
        };
        let to = after.clone();
        if !self
            .with_draft(|d| d.edit_layer(index, |l| *l = to))
            .unwrap_or(false)
        {
            return;
        }
        self.state.borrow_mut().paint.color_index = 0;
        self.pull_picker_from_layer();
        self.edited(true);
        let text = if colors_only {
            format!("Applied colors of {name}")
        } else {
            format!("Applied {name}")
        };
        self.toast_undo_edit(&text, move |app| {
            app.undo_layer(&profile, index, before, &after);
        });
    }

    /// "Undo" of the toast: the layer gets back what it was, when the draft is still that of the profile and the
    /// layer is as the pick left it.
    pub(crate) fn undo_layer(
        &self,
        profile: &ProfileId,
        index: usize,
        before: Layer,
        after: &Layer,
    ) {
        let done = self
            .with_draft(|d| {
                d.profile().id == *profile
                    && d.profile().layers.get(index) == Some(after)
                    && d.edit_layer(index, |l| *l = before)
            })
            .unwrap_or(false);
        if done {
            self.state.borrow_mut().paint.color_index = 0;
            self.pull_picker_from_layer();
            self.edited(true);
        }
    }

    /// The menu's inline rename of a preset of Yours: `""` when it was renamed, else the text to show under the row.
    fn rename_preset(&self, key: &str, name: &str) -> String {
        let (entry, taken) = {
            let s = self.state.borrow();
            (
                s.presets
                    .entry(key)
                    .filter(|e| e.source == Source::Yours)
                    .cloned(),
                name_taken(s.presets.local(), key, name),
            )
        };
        let (Some(entry), Some(store)) = (entry, self.store()) else {
            return "Couldn't find that preset.".to_owned();
        };
        if taken {
            return NAME_TAKEN.to_owned();
        }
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
                self.toast_with(&format!("Deleted {}", preset.name), "Undo", move |app| {
                    app.undo_delete_preset(&preset);
                });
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
                self.toast(&format!("Restored {}", preset.name));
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
        let next = applied(&layer, &preset_of(&look, "Synthwave"), false).unwrap();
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
        assert_eq!(applied(&layer, &wave_look, false).unwrap().name, "Night");
        // The name of a preset of the effect: also taken.
        layer.name = "Rainbow".into();
        assert_eq!(applied(&layer, &wave_look, true).unwrap().name, "Night");
        // A name the person gave stays.
        layer.name = "Desk glow".into();
        assert_eq!(
            applied(&layer, &wave_look, false).unwrap().name,
            "Desk glow"
        );
        // Another effect's preset still replaces the effect.
        assert_eq!(
            applied(&layer, &look, false).unwrap().effect.kind(),
            EffectKind::Spectrum
        );
    }

    /// The layer's name counts as taken from a preset when any preset of its effect has it: with a Yours preset
    /// listed before the built-in one of the same look, and after a tweak of the speed (no preset equals the layer
    /// then, so `current` is `None`).
    #[test]
    fn an_auto_name_is_known_while_two_presets_match_or_after_a_tweak() {
        let built = builtin();
        let yours = [entry(
            Source::Yours,
            "yours/r.json",
            "My rainbow",
            &fresh(EffectKind::Wave),
        )];
        let ocean = built
            .iter()
            .find(|e| e.key == "builtin/effect/ocean-wave")
            .and_then(|e| e.preset())
            .unwrap();
        let mut shown = Shown::default();
        for tweak in [false, true] {
            let mut layer = fresh(EffectKind::Wave);
            layer.name = "Rainbow".into();
            if tweak {
                layer_view::set_speed(&mut layer.effect, 1.3);
            }
            shown.refresh([&built, &yours, &[]], Some(EffectKind::Wave), 1);
            assert_eq!(shown.current(&layer.effect).is_none(), tweak);
            let auto = shown.is_preset_name(&layer.name);
            assert!(auto, "tweak: {tweak}");
            assert_eq!(
                applied(&layer, ocean, auto).unwrap().name,
                "Ocean wave",
                "tweak: {tweak}"
            );
        }
        assert!(!shown.is_preset_name("Desk glow"));
        assert!(
            !shown.is_preset_name("Ember ripple"),
            "another effect's name is a name the person gave"
        );
    }

    #[test]
    fn the_lists_are_built_again_only_for_another_kind_or_other_files() {
        let built = builtin();
        let mut shown = Shown::default();
        let wave = Some(EffectKind::Wave);
        assert_eq!(shown.refresh([&built, &[], &[]], wave, 1), (true, true));
        assert_eq!(shown.builds, 1);
        let layer = fresh(EffectKind::Wave);
        // A slider moves: the same kind and files. Nothing is built, only `current` is looked for.
        for _ in 0..3 {
            assert_eq!(shown.refresh([&built, &[], &[]], wave, 1), (false, false));
            assert!(shown.current(&layer.effect).is_some());
        }
        assert_eq!(shown.builds, 1);
        // Another effect: both lists are built again; the files read again with the same rows change nothing.
        let static_kind = Some(EffectKind::Static);
        assert_eq!(
            shown.refresh([&built, &[], &[]], static_kind, 1),
            (true, true)
        );
        assert_eq!(
            shown.refresh([&built, &[], &[]], static_kind, 2),
            (false, false)
        );
        assert_eq!(shown.builds, 3);
        // No layer: empty lists.
        assert_eq!(shown.refresh([&built, &[], &[]], None, 2), (true, true));
        assert!(shown.here.is_empty() && shown.other.is_empty());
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

    #[test]
    fn a_name_is_taken_by_any_other_preset_of_any_case() {
        let built = builtin();
        let look = fresh(EffectKind::Wave);
        let yours = [
            entry(Source::Yours, "yours/a.json", "Alpha", &look),
            entry(Source::Yours, "yours/b.json", "Beta", &look),
        ];
        let local = [&built[..], &yours, &[]];
        assert!(
            name_taken(local, "yours/a.json", "beta"),
            "another of Yours"
        );
        assert!(name_taken(local, "yours/a.json", " RAINBOW "), "a built-in");
        assert!(!name_taken(local, "yours/a.json", "ALPHA"), "its own name");
        assert!(!name_taken(local, "yours/a.json", "Gamma"));
    }

    #[test]
    fn paint_and_masked_presets_and_paint_layers_are_not_applied() {
        let layer = fresh(EffectKind::Wave);
        let paint = preset_of(&Layer::new(EffectSpec::default_for(EffectKind::Paint)), "P");
        assert!(applied(&layer, &paint, false).is_none());
        assert!(recolored(&layer, &paint).is_none());
        let mut masked = fresh(EffectKind::Static);
        masked.mask = Some([led_core::KeyId::KeyW].into());
        assert!(applied(&layer, &preset_of(&masked, "M"), false).is_none());
        let paint_layer = Layer::new(EffectSpec::default_for(EffectKind::Paint));
        let plain = preset_of(&fresh(EffectKind::Wave), "W");
        assert!(applied(&paint_layer, &plain, false).is_none());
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
