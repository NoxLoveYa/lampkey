//! Customise: the settings of the selected layer, and the edits that go into the draft.

use led_core::{EffectSpec, Rgb};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App,
    area::{Area, on},
    layers::layer_kind,
    stage::{StageView, to_color},
    sync_model,
};
use crate::{
    LayerKind, LayerRow, MainWindow, Model, Screen, StripStop, color_list,
    draft::Draft,
    layer_view::{self, DIRECTIONS},
    picker, stack,
};

/// The area `customise`: `ui/customise`.
pub(crate) struct Customise;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct CustomiseState {}

impl Area for Customise {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_color_edited, |a| a.color_edited());
        on!(app, model, on_hex_edited, |a, text| a.hex_edited(&text));
        on!(app, model, on_swatch_clicked, |a, i| a
            .swatch_clicked(i as usize));
        on!(app, model, on_set_speed, |a, v| a.set_speed(v));
        on!(app, model, on_set_direction, |a, i| a
            .set_direction(i as usize));
        on!(app, model, on_select_color, |a, i| a
            .select_color(i as usize));
        on!(app, model, on_add_color, |a| a.add_color());
        on!(app, model, on_remove_color, |a, i| a
            .remove_color(i as usize));
        on!(app, model, on_move_color, |a, from, to| a
            .move_color(from as usize, to as usize));
        on!(app, model, on_set_layer_brightness, |a, v| a
            .set_layer_brightness(v));
        on!(app, model, on_set_layer_opacity, |a, v| a
            .set_layer_opacity(v));
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Lighting)
    }

    fn stage(&self, _: &App, _: Screen) -> StageView {
        StageView::live()
    }

    fn draft_changed(&self, app: &App, sliders: bool) {
        app.sync_draft_ui(sliders);
    }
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

/// What the inspector shows for the selected layer.
struct Inspector {
    name: String,
    /// The effect's name, when the layer has a name of its own.
    sub: String,
    paint_text: String,
    covered_note: String,
    kind: LayerKind,
    stops: Vec<Rgb>,
    picker: bool,
    color_title: String,
    /// The effect's color list (none for a paint layer) and the selected swatch.
    colors: Option<Vec<Rgb>>,
    swatch: usize,
    strip: Vec<(Rgb, Rgb)>,
    paint: bool,
    reactive: bool,
    speed: Option<f32>,
    direction: Option<usize>,
    brightness: f32,
    opacity: f32,
}

/// Everything the Lighting screen shows of the draft.
struct DraftUi {
    profile_name: String,
    unsaved: bool,
    rows: Vec<LayerRow>,
    count_text: String,
    layers: usize,
    selected: i32,
    can_add: bool,
    /// The brush has a layer to draw into (the toolbar's note says which).
    has_paint: bool,
    react_hint: bool,
    inspector: Option<Inspector>,
}

fn draft_ui(draft: &Draft, selected_keys: usize, color_index: usize) -> DraftUi {
    let profile = draft.profile();
    let selected = draft.selected();
    let n = profile.layers.len();
    let covered = stack::covered_by(&profile.layers);
    let cover_name = |i: usize| layer_view::title(&profile.layers[i]);
    let rows = profile
        .layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let title = layer_view::title(layer);
            let label = layer.effect.kind().label();
            let hidden_by = covered[i].map(cover_name);
            LayerRow {
                kind: layer_kind(layer.effect.kind()),
                sub: match &hidden_by {
                    Some(by) => format!("Hidden by {by}"),
                    None if title != label => label.to_owned(),
                    None => String::new(),
                }
                .into(),
                covered: hidden_by.is_some(),
                name: title.into(),
                colors: colors_model(&thumb_stops(layer)),
                enabled: layer.enabled,
                selected: selected == Some(i),
                opacity_text: if layer.opacity >= 1.0 {
                    SharedString::new()
                } else {
                    layer_view::percent(layer.opacity).into()
                },
                can_up: draft.can_move(i, true),
                can_down: draft.can_move(i, false),
            }
        })
        .collect();
    let inspector = draft.selected_layer().map(|layer| {
        let spec = &layer.effect;
        let paint = matches!(spec, EffectSpec::Paint { .. });
        let colors = spec.colors().map(<[Rgb]>::to_vec);
        let swatch = color_list::clamp_selected(color_index, colors.as_ref().map_or(0, Vec::len));
        let title = layer_view::title(layer);
        let label = spec.kind().label();
        Inspector {
            sub: if title == label {
                String::new()
            } else {
                label.to_owned()
            },
            name: title,
            paint_text: draft
                .painted_keys()
                .map(stack::painted_text)
                .unwrap_or_default(),
            covered_note: draft
                .selected()
                .and_then(|i| covered[i])
                .map(|by| stack::covered_note(&cover_name(by)))
                .unwrap_or_default(),
            kind: layer_kind(spec.kind()),
            stops: thumb_stops(layer),
            picker: paint || colors.is_some(),
            color_title: match (paint, selected_keys) {
                (false, _) => "Color".to_owned(),
                (true, 0) => "Brush color".to_owned(),
                (true, 1) => "Color of 1 selected key".to_owned(),
                (true, n) => format!("Color of {n} selected keys"),
            },
            paint,
            reactive: spec.needs_input(),
            speed: layer_view::speed(spec),
            direction: layer_view::direction(spec)
                .and_then(|d| DIRECTIONS.iter().position(|&x| x == d)),
            strip: match (layer_view::strip(spec), &colors) {
                (Some(shape), Some(colors)) => color_list::strip_pairs(colors, shape),
                _ => Vec::new(),
            },
            colors,
            swatch,
            brightness: layer.brightness,
            opacity: layer.opacity,
        }
    });
    DraftUi {
        profile_name: profile.name.clone(),
        unsaved: draft.is_dirty(),
        rows,
        count_text: stack::layer_count(n),
        layers: n,
        selected: selected.map_or(-1, |i| i as i32),
        can_add: draft.can_add(),
        has_paint: draft.has_paint_layer(),
        react_hint: profile.needs_input(),
        inspector,
    }
}

impl App {
    /// Writes the draft into the Lighting screen's models.
    pub(crate) fn sync_draft_ui(&self, write_sliders: bool) {
        let ui = {
            let s = self.state.borrow();
            s.draft
                .as_ref()
                .map(|d| draft_ui(d, s.selection.keys().len(), s.paint.color_index))
        };
        let Some(ui) = ui else {
            self.with_model(|m| {
                m.set_has_layer(false);
                m.set_insp_paint(false);
                m.set_has_paint_layer(false);
                m.set_selected_layer(-1);
                m.set_unsaved(false);
                m.set_layer_count_text(SharedString::new());
                // No draft yet is not "no layers": the gallery waits for the profile.
                m.set_gallery_shown(false);
            });
            sync_model(&self.layers_model, Vec::new());
            self.with_presets(|m| m.set_gallery_count_text(SharedString::new()));
            self.sync_layer_presets();
            self.update_anim();
            return;
        };
        self.with_model(|m| {
            m.set_profile_name(ui.profile_name.as_str().into());
            m.set_unsaved(ui.unsaved);
            m.set_layer_count_text(ui.count_text.as_str().into());
            m.set_can_add_layer(ui.can_add);
            m.set_react_hint(ui.react_hint);
            m.set_selected_layer(ui.selected);
            m.set_has_paint_layer(ui.has_paint);
            m.set_gallery_shown(stack::gallery_shown(m.get_gallery_open(), ui.layers));
            let Some(i) = &ui.inspector else {
                m.set_has_layer(false);
                m.set_insp_paint(false);
                m.set_insp_picker(false);
                m.set_insp_reactive(false);
                m.set_insp_covered_note(SharedString::new());
                return;
            };
            m.set_has_layer(true);
            m.set_insp_name(i.name.as_str().into());
            m.set_insp_sub(i.sub.as_str().into());
            m.set_insp_paint_text(i.paint_text.as_str().into());
            m.set_insp_covered_note(i.covered_note.as_str().into());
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
            m.set_insp_has_colors(i.colors.is_some());
            m.set_insp_swatch(i.swatch as i32);
            m.set_insp_can_add_color(i.colors.as_deref().is_some_and(color_list::can_add));
            m.set_insp_can_remove_color(i.colors.as_deref().is_some_and(color_list::can_remove));
            m.set_insp_has_strip(!i.strip.is_empty());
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
            self.swatches_model.set_vec(
                i.colors
                    .iter()
                    .flatten()
                    .map(|&c| to_color(c))
                    .collect::<Vec<_>>(),
            );
            sync_model(
                &self.strip_model,
                i.strip
                    .iter()
                    .map(|&(a, b)| StripStop {
                        a: to_color(a),
                        b: to_color(b),
                    })
                    .collect(),
            );
        }
        sync_model(&self.layers_model, ui.rows);
        self.with_presets(|m| {
            m.set_gallery_count_text(format!("{} layers", ui.count_text).into());
        });
        self.sync_layer_presets();
        self.update_anim();
    }

    /// A layer with colors puts the selected one in the picker.
    pub(crate) fn pull_picker_from_layer(&self) {
        let color = {
            let s = self.state.borrow();
            s.draft
                .as_ref()
                .and_then(Draft::selected_layer)
                .and_then(|l| {
                    let colors = l.effect.colors()?;
                    colors.get(color_list::clamp_selected(
                        s.paint.color_index,
                        colors.len(),
                    ))
                })
                .copied()
        };
        if let Some(color) = color {
            {
                let mut s = self.state.borrow_mut();
                s.paint.hsv = picker::Hsv::from_rgb(color, s.paint.hsv.h);
            }
            self.sync_picker_color();
        }
    }

    /// "Paint keys": the toolbar's button selects the brush layer, or adds one on top.
    pub(crate) fn show_paint_layer(&self) {
        let result = self.with_draft(|d| {
            let before = d.profile().layers.len();
            d.show_paint_layer()
                .map(|()| d.profile().layers.len() != before)
        });
        let added = match result {
            None => return,
            Some(Err(e)) => {
                self.show_error(e.text());
                return;
            }
            Some(Ok(added)) => added,
        };
        self.with_model(|m| m.set_tool(crate::Tool::Brush));
        self.pull_picker_from_layer();
        if added {
            self.edited(true);
        } else {
            self.draft_changed(true);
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
            layer_view::set_direction(&mut l.effect, direction);
        });
    }

    /// Edits the color list of the selected layer, then points the picker at the selected swatch.
    /// `edit` returns the swatch to select, or `None` when nothing changed.
    fn edit_colors(&self, edit: impl FnOnce(&mut Vec<Rgb>) -> Option<usize>) {
        let mut next = None;
        self.edit_selected(true, |l| {
            if let Some(colors) = l.effect.colors_mut() {
                next = edit(colors);
            }
        });
        if let Some(i) = next {
            self.state.borrow_mut().paint.color_index = i;
            self.pull_picker_from_layer();
            self.draft_changed(true);
        }
    }

    /// Selects swatch `i`: the picker edits it from now on.
    pub(crate) fn select_color(&self, i: usize) {
        let len = self
            .with_draft(|d| {
                d.selected_layer()
                    .and_then(|l| l.effect.colors().map(<[Rgb]>::len))
            })
            .flatten()
            .unwrap_or(0);
        if i >= len {
            return;
        }
        self.state.borrow_mut().paint.color_index = i;
        self.pull_picker_from_layer();
        self.draft_changed(true);
    }

    pub(crate) fn add_color(&self) {
        self.edit_colors(color_list::add);
    }

    pub(crate) fn remove_color(&self, i: usize) {
        self.edit_colors(|colors| color_list::remove(colors, i));
    }

    /// Swatch `from` moves to `to`; the selection follows the one that was selected.
    pub(crate) fn move_color(&self, from: usize, to: usize) {
        let selected = self.state.borrow().paint.color_index;
        self.edit_colors(|colors| {
            color_list::move_to(colors, from, to).then(|| color_list::follow(selected, from, to))
        });
    }

    pub(crate) fn set_layer_brightness(&self, v: f32) {
        self.edit_selected(false, |l| l.brightness = v.clamp(0.0, 1.0));
    }

    pub(crate) fn set_layer_opacity(&self, v: f32) {
        self.edit_selected(false, |l| l.opacity = v.clamp(0.0, 1.0));
    }
}
