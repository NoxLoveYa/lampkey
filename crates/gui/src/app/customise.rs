//! Customise: the effect, the colours and the motion of one layer. The colour editor and the tools of a painted layer are
//! in `paint`, the settings an effect has of its own in `settings`.

mod blends;
mod settings;

use std::rc::Rc;

use led_core::{Dial, EffectSpec, Layer, ProfileId, Rgb, ipc::Response};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App,
    area::{Area, on},
    covers::{Art, CoverSpec},
    paint,
    stage::{Source, StageInput, StageView, hex, to_color},
    sync_model,
};
use crate::{
    CoverGroup, CustomiseBlend, CustomiseSettingNow, CustomiseTool, CustomiseUi, MainWindow,
    MenuRow, Screen, color_list,
    draft::Draft,
    draw::Framing,
    layer_view::{self, DIRECTIONS},
    picker, roles,
};

/// The area `customise`: `ui/customise`.
pub(crate) struct Customise;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct CustomiseState {
    /// The colour the editor shows; `PaintState::color_index` is the same one then. A painted layer has the editor
    /// open always, for the colour of the brush.
    pub open: Option<usize>,
    pub tool: CustomiseTool,
    /// The look and the layer on show.
    layer: Option<(ProfileId, usize)>,
    /// The layers when the picture was paused: it stands still until they are edited.
    still: Option<Vec<Layer>>,
    colours: Rc<VecModel<slint::Color>>,
    codes: Rc<VecModel<SharedString>>,
    title_rows: Rc<VecModel<MenuRow>>,
    /// The settings that `ui.settings` has rows for.
    dials: &'static [Dial],
    settings_now: Rc<VecModel<CustomiseSettingNow>>,
}

impl CustomiseState {
    /// The look on show, `from`, is called `to` now: it is still the same one, so nothing on it closes.
    pub(super) fn renamed(&mut self, from: &str, to: &ProfileId) {
        if let Some((look, _)) = &mut self.layer
            && look.as_str() == from
        {
            *look = to.clone();
        }
    }
}

impl Area for Customise {
    fn wire(&self, app: &App, window: &MainWindow) {
        let ui = window.global::<CustomiseUi<'_>>();
        {
            let s = app.state.borrow();
            ui.set_colours(ModelRc::from(s.customise.colours.clone()));
            ui.set_codes(ModelRc::from(s.customise.codes.clone()));
            ui.set_title_rows(ModelRc::from(s.customise.title_rows.clone()));
            ui.set_settings_now(ModelRc::from(s.customise.settings_now.clone()));
        }
        ui.set_covers(app.cover_pictures(CoverGroup::Effect));
        let blends: Vec<CustomiseBlend> = blends::BLENDS.iter().map(blends::row).collect();
        ui.set_blends(blends.as_slice().into());

        on!(app, ui, on_title_picked, |a, i| a.look_menu_picked(i));
        on!(app, ui, on_pause, |a| a.pause_picture());
        on!(app, ui, on_set_live, |a, on| a.show_on_keyboard(on));
        on!(app, ui, on_undo_changes, |a| a.revert_profile());
        on!(app, ui, on_save, |a| a.save_profile());
        on!(app, ui, on_save_as_preset, |a| a.save_layer_as_preset());
        on!(app, ui, on_rename, |a| a.ask_layer_name());

        on!(app, ui, on_colour_clicked, |a, i| a
            .colour_clicked(i as usize));
        on!(app, ui, on_close_colour, |a| a.close_colour());
        on!(app, ui, on_add_colour, |a| a.add_colour());
        on!(app, ui, on_remove_colour, |a, i| a
            .remove_colour(i as usize));
        on!(app, ui, on_move_colour, |a, from, to| a
            .move_colour(from as usize, to as usize));
        on!(app, ui, on_blend_clicked, |a, i| a
            .blend_clicked(i as usize));
        on!(app, ui, on_blends_opening, |a| a.list_blends());
        on!(app, ui, on_colour_edited, |a, h, s, v| {
            a.colour_edited(picker::Hsv { h, s, v });
        });
        on!(app, ui, on_code_edited, |a, text| a.code_edited(&text));
        on!(app, ui, on_code_accepted, |a, text| a.code_accepted(&text));
        on!(app, ui, on_code_left, |a| a.code_left());

        on!(app, ui, on_speed_edited, |a, v| a.set_speed(v));
        on!(app, ui, on_direction_picked, |a, i| a
            .set_direction(i as usize));
        on!(app, ui, on_brightness_edited, |a, v| a
            .set_layer_brightness(v));

        on!(app, ui, on_setting_edited, |a, i, v| a
            .set_dial(i as usize, v));
        on!(app, ui, on_setting_reset, |a, i| a.reset_dial(i as usize));
        on!(app, ui, on_settings_reset, |a| a.reset_dials());

        on!(app, ui, on_tool_picked, |a, tool| a.tool_picked(tool));
        on!(app, ui, on_clear, |a| a.clear_or_select_none());
    }

    fn opened(&self, app: &App, from: Screen) {
        // Coming back from what a layer leads to, it is still the one to edit.
        if !matches!(from, Screen::Keys | Screen::Layers | Screen::Picker) {
            app.state.borrow_mut().customise.layer = None;
            app.follow_layer();
        }
        if app.state.borrow().preview_paused {
            app.keep_still();
        }
        app.draft_changed(true);
    }

    fn closed(&self, app: &App, _: Screen) {
        app.close_dials();
        let (live, device) = {
            let mut s = app.state.borrow_mut();
            s.customise.open = None;
            s.selection.clear();
            s.paint.stroke = None;
            (s.apply_live, s.selected.clone())
        };
        app.sync_select_box();
        // What was drawn here is not on the keyboard.
        if let (false, Some(device)) = (live, device) {
            app.request_frame(&device);
        }
    }

    fn escape(&self, app: &App) -> bool {
        if !app.state.borrow().selection.keys().is_empty() {
            app.select_none();
            return true;
        }
        if app.close_dials() {
            return true;
        }
        let open = app.state.borrow().customise.open.is_some();
        if open {
            app.close_colour();
        }
        open
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Lighting)
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        let mut view = app.layer_stage();
        let s = app.state.borrow();
        if paint::can_paint(&s) {
            view.interactive = true;
            view.selected = s
                .layout
                .as_ref()
                .map(|l| paint::lights(l, s.selection.keys()))
                .unwrap_or_default();
            view.name = format!("Keyboard. {}", paint::hint(s.customise.tool));
            // The brush paints a single light of the space bar, so it says which.
            view.one_light = s.customise.tool == CustomiseTool::Brush;
        }
        view
    }

    fn stage_input(&self, app: &App, input: StageInput) {
        app.tool_input(input);
    }

    fn draft_changed(&self, app: &App, sliders: bool) {
        app.follow_layer();
        app.sync_customise(sliders);
        if app.state.borrow().screen == Screen::Customise {
            app.refresh_stage();
        }
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_customise(false);
    }

    fn layout_changed(&self, app: &App) {
        app.sync_customise(false);
    }

    /// The saved look is asked for only while the keyboard keeps it: [`App::show_on_keyboard`].
    fn replied(&self, app: &App, _: u64, answer: Result<Response, String>) {
        if let Err(why) = answer {
            app.show_error(&format!("Couldn't show the saved look: {why}"));
        }
    }
}

/// The colour `t` (0 to 1) of the way from `a` to `b`.
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Rgb::new(part(a.r, b.r), part(a.g, b.g), part(a.b, b.b))
}

/// The layer a look is mostly made of: the first one on show that is neither painted nor waits for a key.
fn main_layer(layers: &[Layer]) -> usize {
    let covers =
        |l: &Layer| !matches!(l.effect, EffectSpec::Paint { .. }) && !l.effect.needs_input();
    layers
        .iter()
        .position(|l| l.enabled && covers(l))
        .or_else(|| layers.iter().position(|l| l.enabled))
        .unwrap_or(0)
}

/// The most colours a scene shows; the other effects take as many as a layer may have.
const SCENE_COLOURS: usize = 6;

fn can_add(effect: &EffectSpec) -> bool {
    let most = match effect {
        EffectSpec::Scene { .. } => SCENE_COLOURS,
        _ => usize::MAX,
    };
    effect
        .colors()
        .is_some_and(|c| c.len() < most && color_list::can_add(c))
}

impl App {
    /// The keyboard behind the settings of a layer. It is the one in use, unless that does not show the edits: then the
    /// window plays them itself.
    pub(super) fn layer_stage(&self) -> StageView {
        let s = self.state.borrow();
        let layers = s.draft.as_ref().map(|d| &d.profile().layers);
        let edited = s
            .customise
            .still
            .as_ref()
            .is_some_and(|l| Some(l) != layers);
        let source = match (&s.layout, layers) {
            (Some(layout), Some(layers)) if !s.apply_live || edited => Source::Layers {
                layout: Rc::new(layout.clone()),
                layers: layers.clone(),
            },
            _ => Source::Live,
        };
        StageView {
            source,
            paused: s.preview_paused,
            ..StageView::default()
        }
    }

    /// Another look, or another layer of it, is on show: nothing of the last one stays open. A look that comes while
    /// the screen is open begins with its main layer.
    fn follow_layer(&self) {
        let moved = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let here = matches!(s.screen, Screen::Customise | Screen::Keys);
            let Some(draft) = &mut s.draft else { return };
            let id = draft.profile().id.clone();
            let known = s.customise.layer.as_ref();
            if here && known.is_none_or(|(look, _)| *look != id) {
                draft.select(main_layer(&draft.profile().layers));
            }
            let now = draft.selected().map(|i| (id, i));
            let moved = s.customise.layer != now;
            if moved {
                s.customise.layer = now;
                s.customise.open = None;
                s.customise.tool = CustomiseTool::Brush;
                s.paint.color_index = 0;
                s.selection.clear();
                s.paint.stroke = None;
                paint::brush_of_layer(s);
            }
            let colours = s
                .draft
                .as_ref()
                .and_then(Draft::selected_layer)
                .and_then(|l| l.effect.colors())
                .map_or(0, <[Rgb]>::len);
            if s.customise.open.is_some_and(|i| i >= colours) {
                s.customise.open = None;
            }
            moved
        };
        if moved {
            self.close_dials();
            self.pull_picker_from_layer();
            self.sync_picker_color();
        }
    }

    /// Writes what the screen shows of the layer. `sliders` is false while one is dragged.
    pub(super) fn sync_customise(&self, sliders: bool) {
        // Opening the screen writes it all.
        if self.state.borrow().screen != Screen::Customise {
            return;
        }
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<CustomiseUi<'_>>();
        let title_rows = self.look_menu_rows();
        sync_model(&self.state.borrow().customise.title_rows, title_rows);
        let (colours, open, cover) = {
            let s = self.state.borrow();
            ui.set_paused(s.preview_paused);
            ui.set_live(s.apply_live);
            ui.set_tool(s.customise.tool);
            let Some(draft) = &s.draft else {
                ui.set_ready(false);
                ui.set_paints(false);
                ui.set_edited(false);
                ui.set_can_add_layer(false);
                ui.set_look(SharedString::new());
                ui.set_sub(SharedString::new());
                ui.set_sub_rest(SharedString::new());
                ui.set_missing("One moment...".into());
                ui.set_settings_open(false);
                return;
            };
            let layers = &draft.profile().layers;
            ui.set_look(draft.profile().name.as_str().into());
            ui.set_edited(draft.is_dirty());
            ui.set_layers(layers.len() as i32);
            let Some((i, layer)) = draft.selected().zip(draft.selected_layer()) else {
                ui.set_ready(false);
                ui.set_paints(false);
                ui.set_can_add_layer(true);
                ui.set_sub("No layers yet".into());
                ui.set_sub_rest(SharedString::new());
                ui.set_missing("This look has no layers yet. An effect is a good start.".into());
                return;
            };
            ui.set_ready(true);
            let unsaved = if draft.is_dirty() {
                ". Not saved yet"
            } else {
                ""
            };
            ui.set_sub(layer_view::title(layer).into());
            ui.set_sub_rest(format!(", layer {} of {}{unsaved}", i + 1, layers.len()).into());
            let effect = &layer.effect;
            ui.set_effect(layer_view::effect_name(layer).into());
            ui.set_role(roles::marked(roles::in_place(layers)[i]));

            // Motion.
            let speed = layer_view::speed(effect);
            ui.set_has_speed(speed.is_some());
            ui.set_speed_text(speed.map(layer_view::speed_text).unwrap_or_default().into());
            let direction =
                layer_view::direction(effect).and_then(|d| DIRECTIONS.iter().position(|&x| x == d));
            ui.set_direction(direction.map_or(-1, |i| i as i32));
            ui.set_brightness_text(layer_view::percent(layer.brightness).into());
            if sliders {
                ui.set_speed(speed.unwrap_or(1.0));
                ui.set_brightness(layer.brightness);
            }
            ui.set_keys_text(layer_view::keys_text(layer, s.layout.as_ref(), false).into());

            // Colours.
            let paints = matches!(effect, EffectSpec::Paint { .. });
            ui.set_paints(paints);
            paint::sync_tools(&s, layer, &ui);
            let (colours, open) = match effect {
                EffectSpec::Paint { keys } => {
                    let brush = s.paint.hsv.to_rgb();
                    let colours = paint::painted_colours(keys, brush);
                    let open = colours.iter().position(|&c| c == brush);
                    (colours, open)
                }
                _ => (
                    effect.colors().map(<[Rgb]>::to_vec).unwrap_or_default(),
                    s.customise.open,
                ),
            };
            ui.set_can_add(can_add(effect));
            ui.set_can_remove(!paints && color_list::can_remove(&colours));
            let mut shown = layer.clone();
            shown.enabled = true;
            (colours, open, shown)
        };
        self.sync_dials(&ui);
        ui.set_open(open.map_or(-1, |i| i as i32));
        let (colour_rows, code_rows) = {
            let s = self.state.borrow();
            (s.customise.colours.clone(), s.customise.codes.clone())
        };
        sync_model(&code_rows, colours.iter().map(|&c| hex(c).into()).collect());
        sync_model(&colour_rows, colours.into_iter().map(to_color).collect());
        self.set_covers(
            CoverGroup::Effect,
            vec![CoverSpec {
                layout: None,
                art: Art::Layers(vec![cover]),
                framing: Framing::Full,
            }],
        );
        // Now, not with the next tick: an edited cover is empty until then, and would flicker under a slider.
        self.tick_covers();
        self.update_motion();
    }

    // ---- The head ----

    fn keep_still(&self) {
        let mut s = self.state.borrow_mut();
        let s = &mut *s;
        s.customise.still = (s.preview_paused)
            .then(|| s.draft.as_ref().map(|d| d.profile().layers.clone()))
            .flatten();
    }

    fn pause_picture(&self) {
        self.toggle_preview();
        self.keep_still();
        self.sync_customise(false);
        self.refresh_stage();
    }

    /// "Show changes on the keyboard". Off: the keyboard goes back to the saved look and only the window shows the
    /// edits.
    fn show_on_keyboard(&self, on: bool) {
        self.set_apply_live(on);
        if on {
            self.toast("Changes show on your keyboard");
        } else {
            self.toast("Your keyboard keeps the saved look");
        }
        self.sync_customise(false);
        self.refresh_stage();
    }

    /// Asks the name of a preset made of the selected layer.
    pub(crate) fn save_layer_as_preset(&self) {
        if let Some(i) = self.with_draft(|d| d.selected()).flatten() {
            self.ask_save_layer_preset(i);
        }
    }

    /// Opens "Rename layer".
    fn ask_layer_name(&self) {
        if let Some(i) = self.with_draft(|d| d.selected()).flatten() {
            self.ask_rename_layer(i);
        }
    }

    // ---- The colours ----

    /// The open colour, or the first, goes into the editor.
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

    /// Edits the colours of the selected layer and which of them is open. `edit` says whether it changed anything.
    fn recolour(&self, edit: impl FnOnce(&mut Vec<Rgb>, &mut Option<usize>) -> bool) -> bool {
        let colours = self
            .with_draft(|d| Some(d.selected_layer()?.effect.colors()?.to_vec()))
            .flatten();
        let Some(mut colours) = colours else {
            return false;
        };
        let mut open = self.state.borrow().customise.open;
        if !edit(&mut colours, &mut open) {
            return false;
        }
        {
            let mut s = self.state.borrow_mut();
            s.customise.open = open;
            s.paint.color_index = open.unwrap_or(0);
        }
        self.edit_selected(true, |l| {
            if let Some(held) = l.effect.colors_mut() {
                *held = colours;
            }
        });
        self.pull_picker_from_layer();
        true
    }

    /// A press on a colour opens its editor, a second one closes it. For a painted layer it is the colour to paint with.
    fn colour_clicked(&self, i: usize) {
        if self.paints() {
            self.painted_colour_clicked(i);
            return;
        }
        {
            let mut s = self.state.borrow_mut();
            if s.customise.open == Some(i) {
                s.customise.open = None;
            } else {
                s.customise.open = Some(i);
                s.paint.color_index = i;
            }
        }
        self.pull_picker_from_layer();
        self.sync_customise(false);
    }

    fn close_colour(&self) {
        self.state.borrow_mut().customise.open = None;
        self.sync_customise(false);
    }

    /// "+": a colour between the open (or the last) one and the next, open to be edited.
    fn add_colour(&self) {
        let room = self.with_draft(|d| d.selected_layer().is_some_and(|l| can_add(&l.effect)));
        if room != Some(true) {
            return;
        }
        self.recolour(|colours, open| {
            let new = color_list::insert_after(colours, open.unwrap_or(usize::MAX));
            *open = new.or(*open);
            new.is_some()
        });
    }

    fn remove_colour(&self, i: usize) {
        self.recolour(|colours, open| match color_list::remove(colours, i) {
            Some(next) => {
                *open = open.map(|o| if o == i { next } else { o - usize::from(o > i) });
                true
            }
            None => false,
        });
    }

    fn move_colour(&self, from: usize, to: usize) {
        self.recolour(|colours, open| {
            let moved = color_list::move_to(colours, from, to);
            if moved {
                *open = open.map(|o| color_list::follow(o, from, to));
            }
            moved
        });
    }

    /// The rows of "More": a heading, then the blends. The one the layer has is checked.
    fn list_blends(&self) {
        let colours = self
            .with_draft(|d| Some(d.selected_layer()?.effect.colors()?.to_vec()))
            .flatten();
        let heading = MenuRow {
            text: "Changes the colours only".into(),
            heading: true,
            ..MenuRow::default()
        };
        let rows = blends::BLENDS.iter().map(|&(name, blend)| MenuRow {
            text: name.into(),
            picture: blends::picture(blend),
            checked: colours.as_deref() == Some(blend),
            ..MenuRow::default()
        });
        let rows: Vec<MenuRow> = std::iter::once(heading).chain(rows).collect();
        if let Some(window) = self.window.upgrade() {
            let ui = window.global::<CustomiseUi<'_>>();
            ui.set_blend_rows(rows.as_slice().into());
        }
    }

    fn blend_clicked(&self, i: usize) {
        let Some(&(name, blend)) = blends::BLENDS.get(i) else {
            return;
        };
        self.edit_with_undo(&format!("Colours of {name}"), |a| {
            a.recolour(|colours, open| {
                let changes = colours != blend;
                *colours = blend.to_vec();
                *open = None;
                changes
            });
        });
    }

    /// Runs an `edit` of the selected layer that replaces work done by hand, and offers to undo it. Nothing is said
    /// when it changed nothing.
    pub(super) fn edit_with_undo(&self, text: &str, edit: impl FnOnce(&App)) {
        let layer = || {
            self.with_draft(|d| {
                let at = d.selected()?;
                Some((d.profile().id.clone(), at, d.selected_layer()?.clone()))
            })
            .flatten()
        };
        let Some((look, at, before)) = layer() else {
            return;
        };
        edit(self);
        if let Some((_, _, after)) = layer()
            && after != before
        {
            self.toast_undo_edit(text, move |a| a.undo_layer(&look, at, before, &after));
        }
    }

    /// "Undo" of the toast: the layer gets back what it was, when the draft is still that of the look and the layer
    /// is as the change left it.
    fn undo_layer(&self, look: &ProfileId, index: usize, before: Layer, after: &Layer) {
        let done = self
            .with_draft(|d| {
                d.profile().id == *look
                    && d.profile().layers.get(index) == Some(after)
                    && d.edit_layer(index, |l| *l = before)
            })
            .unwrap_or(false);
        if done {
            {
                let mut s = self.state.borrow_mut();
                s.paint.color_index = s.customise.open.unwrap_or(0);
            }
            self.pull_picker_from_layer();
            self.edited(true);
        }
    }

    // ---- The motion ----

    pub(super) fn set_speed(&self, speed: f32) {
        self.edit_selected(false, |l| {
            layer_view::set_speed(&mut l.effect, speed);
        });
    }

    pub(super) fn set_direction(&self, i: usize) {
        let Some(&direction) = DIRECTIONS.get(i) else {
            return;
        };
        self.edit_selected(true, |l| {
            layer_view::set_direction(&mut l.effect, direction);
        });
    }

    pub(super) fn set_layer_brightness(&self, v: f32) {
        self.edit_selected(false, |l| l.brightness = v.clamp(0.0, 1.0));
    }
}

#[cfg(test)]
mod tests {
    use led_core::EffectKind;

    use super::*;

    fn layer(kind: EffectKind, enabled: bool) -> Layer {
        let mut layer = Layer::new(EffectSpec::default_for(kind));
        layer.enabled = enabled;
        layer
    }

    #[test]
    fn a_look_opens_on_the_layer_it_is_mostly_made_of() {
        use EffectKind::*;
        let at = |layers: &[(EffectKind, bool)]| {
            let layers: Vec<Layer> = layers.iter().map(|&(k, on)| layer(k, on)).collect();
            main_layer(&layers)
        };
        assert_eq!(
            at(&[(Paint, true), (Ripple, true), (Wave, true), (Static, true)]),
            2
        );
        assert_eq!(
            at(&[(Wave, false), (Static, true)]),
            1,
            "a hidden one is not seen"
        );
        assert_eq!(at(&[(Wave, false), (Paint, true)]), 1);
        assert_eq!(at(&[(Wave, false)]), 0);
        assert_eq!(at(&[]), 0);
    }
}
