//! Layers: the layer list, the inspector of the selected layer, and the edits that go into the draft.

use led_core::{EffectKind, EffectSpec, Rgb};
use slint::{ModelRc, SharedString, VecModel};

use super::{App, lighting::to_color, sync_model};
use crate::{
    AddOption, LayerKind, LayerRow, PaletteOption,
    draft::Draft,
    layer_view::{self, DIRECTIONS},
    palette, picker,
};

pub fn layer_kind(kind: EffectKind) -> LayerKind {
    match kind {
        EffectKind::Static => LayerKind::StaticColor,
        EffectKind::Paint => LayerKind::Paint,
        EffectKind::Breathing => LayerKind::Breathing,
        EffectKind::Wave => LayerKind::Wave,
        EffectKind::Spectrum => LayerKind::Spectrum,
        EffectKind::Ripple => LayerKind::Ripple,
        EffectKind::Fade => LayerKind::Fade,
    }
}

fn effect_kind(kind: LayerKind) -> EffectKind {
    match kind {
        LayerKind::StaticColor => EffectKind::Static,
        LayerKind::Paint => EffectKind::Paint,
        LayerKind::Breathing => EffectKind::Breathing,
        LayerKind::Wave => EffectKind::Wave,
        LayerKind::Spectrum => EffectKind::Spectrum,
        LayerKind::Ripple => EffectKind::Ripple,
        LayerKind::Fade => EffectKind::Fade,
    }
}

/// The add-layer menu: every effect, with a note on those that listen to key presses.
pub fn add_options() -> Vec<AddOption> {
    EffectKind::ALL
        .iter()
        .map(|&kind| AddOption {
            kind: layer_kind(kind),
            label: kind.label().into(),
            note: if kind.needs_input() {
                "Listens to key presses, stores nothing".into()
            } else {
                SharedString::new()
            },
        })
        .collect()
}

pub fn colors_model(colors: &[Rgb]) -> ModelRc<slint::Color> {
    ModelRc::new(VecModel::from(
        colors.iter().map(|&c| to_color(c)).collect::<Vec<_>>(),
    ))
}

/// Stops of a thumbnail gradient: none (the effect's icon shows instead) or three.
fn thumb_stops(layer: &led_core::Layer) -> Vec<Rgb> {
    layer_view::resample(&layer_view::thumb(layer), 3)
}

fn layer_count_text(n: usize) -> String {
    match n {
        0 => "No layers".to_owned(),
        1 => "1 layer".to_owned(),
        n => format!("{n} layers"),
    }
}

/// What the inspector shows for the selected layer.
struct Inspector {
    name: String,
    kind_label: &'static str,
    kind: LayerKind,
    stops: Vec<Rgb>,
    picker: bool,
    color_title: String,
    paint: bool,
    reactive: bool,
    speed: Option<f32>,
    direction: Option<usize>,
    palettes: Option<Vec<PaletteOption>>,
    brightness: f32,
    opacity: f32,
}

/// Everything the Lighting screen shows of the draft.
struct DraftUi {
    profile_name: String,
    unsaved: bool,
    rows: Vec<LayerRow>,
    count_text: String,
    can_add: bool,
    react_hint: bool,
    inspector: Option<Inspector>,
}

fn palette_options(current: &[Rgb]) -> Vec<PaletteOption> {
    let on = palette::preset_of(current);
    palette::NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| PaletteOption {
            name: (*name).into(),
            colors: colors_model(&layer_view::resample(&palette::colors(i), 6)),
            current: on == Some(i),
        })
        .collect()
}

fn draft_ui(draft: &Draft, selected_keys: usize) -> DraftUi {
    let profile = draft.profile();
    let selected = draft.selected();
    let n = profile.layers.len();
    let rows = profile
        .layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let title = layer_view::title(layer);
            let label = layer.effect.kind().label();
            LayerRow {
                kind: layer_kind(layer.effect.kind()),
                kind_label: if title == label { "" } else { label }.into(),
                name: title.into(),
                colors: colors_model(&thumb_stops(layer)),
                enabled: layer.enabled,
                selected: selected == Some(i),
                opacity_text: layer_view::percent(layer.opacity).into(),
                can_up: draft.can_move(i, true),
                can_down: draft.can_move(i, false),
            }
        })
        .collect();
    let inspector = draft.selected_layer().map(|layer| {
        let spec = &layer.effect;
        let paint = matches!(spec, EffectSpec::Paint { .. });
        let has_color = layer_view::color(spec).is_some();
        Inspector {
            name: layer_view::title(layer),
            kind_label: spec.kind().label(),
            kind: layer_kind(spec.kind()),
            stops: thumb_stops(layer),
            picker: paint || has_color,
            color_title: match (paint, selected_keys) {
                (false, _) => "Layer color".to_owned(),
                (true, 0) => "Brush color".to_owned(),
                (true, 1) => "Color of 1 selected key".to_owned(),
                (true, n) => format!("Color of {n} selected keys"),
            },
            paint,
            reactive: spec.needs_input(),
            speed: layer_view::speed(spec),
            direction: layer_view::direction(spec)
                .and_then(|d| DIRECTIONS.iter().position(|&x| x == d)),
            palettes: layer_view::palette(spec).map(palette_options),
            brightness: layer.brightness,
            opacity: layer.opacity,
        }
    });
    DraftUi {
        profile_name: profile.name.clone(),
        unsaved: draft.is_dirty(),
        rows,
        count_text: layer_count_text(n),
        can_add: draft.can_add(),
        react_hint: profile.needs_input(),
        inspector,
    }
}

impl App {
    /// Runs `f` on the draft; `None` while the active profile is not loaded yet.
    pub(crate) fn with_draft<R>(&self, f: impl FnOnce(&mut Draft) -> R) -> Option<R> {
        self.state.borrow_mut().draft.as_mut().map(f)
    }

    /// The draft changed: redraw the layer list and inspector, and send it to the daemon when Apply live is on.
    /// `write_sliders` is false while a slider of the inspector is being dragged, so it isn't moved under the pointer.
    pub(crate) fn edited(&self, write_sliders: bool) {
        self.state.borrow_mut().paint_gen += 1;
        self.sync_draft_ui(write_sliders);
        self.schedule_preview();
    }

    /// Writes the draft into the Lighting screen's models.
    pub(crate) fn sync_draft_ui(&self, write_sliders: bool) {
        let ui = {
            let s = self.state.borrow();
            s.draft
                .as_ref()
                .map(|d| draft_ui(d, s.selection.keys().len()))
        };
        let Some(ui) = ui else {
            self.with_model(|m| {
                m.set_has_layer(false);
                m.set_unsaved(false);
                m.set_layer_count_text(SharedString::new());
            });
            sync_model(&self.layers_model, Vec::new());
            return;
        };
        self.with_model(|m| {
            m.set_profile_name(ui.profile_name.as_str().into());
            m.set_unsaved(ui.unsaved);
            m.set_layer_count_text(ui.count_text.as_str().into());
            m.set_can_add_layer(ui.can_add);
            m.set_react_hint(ui.react_hint);
            let Some(i) = &ui.inspector else {
                m.set_has_layer(false);
                return;
            };
            m.set_has_layer(true);
            m.set_insp_name(i.name.as_str().into());
            m.set_insp_kind_label(i.kind_label.into());
            m.set_insp_kind(i.kind);
            m.set_insp_picker(i.picker);
            m.set_color_title(i.color_title.as_str().into());
            m.set_insp_paint(i.paint);
            m.set_insp_reactive(i.reactive);
            m.set_insp_has_speed(i.speed.is_some());
            if let Some(speed) = i.speed {
                m.set_insp_speed_text(layer_view::speed_text(speed).into());
                if write_sliders {
                    m.set_insp_speed(layer_view::speed_to_slider(speed));
                }
            }
            m.set_insp_has_direction(i.direction.is_some());
            m.set_insp_direction(i.direction.unwrap_or(0) as i32);
            m.set_insp_has_palette(i.palettes.is_some());
            m.set_insp_brightness_text(layer_view::percent(i.brightness).into());
            m.set_insp_opacity_text(layer_view::percent(i.opacity).into());
            if write_sliders {
                m.set_insp_brightness(i.brightness);
                m.set_insp_opacity(i.opacity);
            }
        });
        if let Some(i) = ui.inspector {
            self.insp_colors_model
                .set_vec(i.stops.iter().map(|&c| to_color(c)).collect::<Vec<_>>());
            self.palettes_model.set_vec(i.palettes.unwrap_or_default());
        }
        sync_model(&self.layers_model, ui.rows);
    }

    /// A layer with a color of its own puts that color in the picker.
    pub(crate) fn pull_picker_from_layer(&self) {
        let color = {
            let s = self.state.borrow();
            s.draft
                .as_ref()
                .and_then(Draft::selected_layer)
                .and_then(|l| layer_view::color(&l.effect))
        };
        if let Some(color) = color {
            {
                let mut s = self.state.borrow_mut();
                s.hsv = picker::Hsv::from_rgb(color, s.hsv.h);
            }
            self.sync_picker_color();
        }
    }

    pub(crate) fn select_layer(&self, i: usize) {
        if self.with_draft(|d| d.select(i)).is_none() {
            return;
        }
        self.pull_picker_from_layer();
        self.sync_draft_ui(true);
    }

    pub(crate) fn toggle_layer(&self, i: usize) {
        if self
            .with_draft(|d| d.edit_layer(i, |l| l.enabled = !l.enabled))
            .unwrap_or(false)
        {
            self.edited(true);
        }
    }

    pub(crate) fn move_layer(&self, i: usize, up: bool) {
        if self.with_draft(|d| d.move_layer(i, up)).unwrap_or(false) {
            self.edited(true);
        }
    }

    pub(crate) fn delete_layer(&self, i: usize) {
        if self.with_draft(|d| d.remove_layer(i)).unwrap_or(false) {
            self.pull_picker_from_layer();
            self.edited(true);
        }
    }

    pub(crate) fn add_layer(&self, kind: LayerKind) {
        let kind = effect_kind(kind);
        if self.with_draft(|d| d.add_layer(kind)).unwrap_or(false) {
            self.pull_picker_from_layer();
            self.edited(true);
        } else {
            self.show_error("A profile has at most 16 layers. Remove one to add another.");
        }
    }

    /// Runs `edit` on the selected layer and sends the change.
    pub(crate) fn edit_selected(
        &self,
        write_sliders: bool,
        edit: impl FnOnce(&mut led_core::Layer),
    ) {
        let done = self
            .with_draft(|d| match d.selected() {
                Some(i) => d.edit_layer(i, edit),
                None => false,
            })
            .unwrap_or(false);
        if done {
            self.edited(write_sliders);
        }
    }

    pub(crate) fn set_speed(&self, slider: f32) {
        let speed = layer_view::slider_to_speed(slider);
        self.edit_selected(false, |l| {
            layer_view::set_speed(&mut l.effect, speed);
        });
    }

    pub(crate) fn set_direction(&self, i: usize) {
        let Some(&direction) = DIRECTIONS.get(i) else {
            return;
        };
        self.edit_selected(true, |l| {
            if let EffectSpec::Wave { direction: d, .. } = &mut l.effect {
                *d = direction;
            }
        });
    }

    pub(crate) fn pick_palette(&self, i: usize) {
        if i >= palette::NAMES.len() {
            return;
        }
        self.edit_selected(true, |l| {
            if let EffectSpec::Wave { palette: p, .. } = &mut l.effect {
                *p = palette::colors(i);
            }
        });
    }

    pub(crate) fn set_layer_brightness(&self, v: f32) {
        self.edit_selected(false, |l| l.brightness = v.clamp(0.0, 1.0));
    }

    pub(crate) fn set_layer_opacity(&self, v: f32) {
        self.edit_selected(false, |l| l.opacity = v.clamp(0.0, 1.0));
    }

    /// For tests: the draft as the daemon would be sent it.
    #[doc(hidden)]
    pub fn draft_profile(&self) -> Option<led_core::Profile> {
        self.state
            .borrow()
            .draft
            .as_ref()
            .map(|d| d.profile().clone())
    }
}
