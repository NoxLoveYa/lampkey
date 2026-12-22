//! Layers: the pile of layers of the look, one card each, the top one first. A drag edits the draft at every place it
//! passes, so the keyboard shows the new order while the card is still held.

use std::{collections::BTreeSet, rc::Rc};

use led_core::{EffectKind, KeyId, Layer, Layout, ProfileId, effect::MAX_LAYERS, preset::Preset};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App,
    area::{Area, on},
    covers::{Art, CoverSpec},
    stage::{Source, StageView},
    sync_model,
};
use crate::{
    CoverGroup, Icons, LayerKind, LayersCard, LayersUi, MainWindow, MenuRow, Model, Screen,
    draft::Draft,
    draw::{Crop, Framing},
    effect_list, layer_view,
    presets::{self, Form, Subject},
    stack, thumbs,
};

/// The area `layers`: `ui/layers`.
pub(crate) struct Layers;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct LayersState {
    cards: Rc<VecModel<LayersCard>>,
    rows: Rc<VecModel<MenuRow>>,
    look_rows: Rc<VecModel<MenuRow>>,
    title_rows: Rc<VecModel<MenuRow>>,
    drag: Option<Drag>,
    paused: bool,
    /// The layer the rename dialog asks about.
    renaming: Option<usize>,
    /// The layer the save dialog was opened on, and the preset made of it while the window asks whether it may replace
    /// another one.
    saving: Option<(Layer, Option<Preset>)>,
}

/// A layer that is held: where it was, and where it is now.
#[derive(Debug, Clone, PartialEq)]
struct Drag {
    look: ProfileId,
    layers: usize,
    from: usize,
    at: usize,
}

/// The rows of the menu of a layer.
const RENAME: i32 = 0;
const DUPLICATE: i32 = 1;
const SAVE: i32 = 2;
const DELETE: i32 = 3;

pub(super) const FULL: &str = "A look has at most 16 layers";
const LAST: &str = "A look needs one layer";

impl Area for Layers {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_select_layer, |a, i| a
            .select_layer(i as usize));
        on!(app, model, on_toggle_layer, |a, i| a
            .toggle_layer(i as usize));
        on!(app, model, on_move_layer, |a, i, up| a
            .move_layer(i as usize, up));
        on!(app, model, on_delete_layer, |a, i| a
            .delete_layer(i as usize));
        on!(app, model, on_move_layer_to, |a, from, to| a
            .move_layer_to(from as usize, to as usize));
        on!(app, model, on_rename_layer, |a, i, name| a
            .rename_layer(i as usize, &name));
        model.on_drop_index(|from, dy, pitch, len| {
            stack::drop_index(from.max(0) as usize, dy, pitch, len.max(0) as usize) as i32
        });
        model.on_row_shift(|row, from, target| {
            stack::make_room(
                row.max(0) as usize,
                from.max(0) as usize,
                target.max(0) as usize,
            )
        });
        app.layer_presets_init();
        app.wire_layers(window);
    }

    fn opened(&self, app: &App, _: Screen) {
        app.state.borrow_mut().layers.paused = false;
        app.sync_layers(true);
        let chosen = app.with_draft(|d| d.selected()).flatten();
        app.with_layers(|ui| ui.set_stop(chosen.unwrap_or(0) as i32));
    }

    fn closed(&self, app: &App, _: Screen) {
        app.end_layer_drag(false);
        app.state.borrow_mut().layers.paused = false;
    }

    fn escape(&self, app: &App) -> bool {
        app.end_layer_drag(false)
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Customise)
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        let s = app.state.borrow();
        let view = StageView {
            paused: s.layers.paused,
            ..StageView::live()
        };
        match (&s.draft, &s.layout) {
            // The keyboard keeps the saved look; this picture shows the edits.
            (Some(draft), Some(layout)) if !s.apply_live => StageView {
                source: Source::Layers {
                    layout: Rc::new(layout.clone()),
                    layers: draft.profile().layers.clone(),
                },
                ..view
            },
            _ => view,
        }
    }

    fn draft_changed(&self, app: &App, sliders: bool) {
        app.sync_layers(sliders);
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_layers(true);
    }

    fn layout_changed(&self, app: &App) {
        app.sync_layers(true);
    }
}

/// "All keys", or "12 of 61 keys". The lights under one space bar are one key.
fn keys_text(layer: &Layer, layout: Option<&Layout>) -> String {
    let count = |keys: &mut dyn Iterator<Item = KeyId>| {
        keys.map(KeyId::base).collect::<BTreeSet<_>>().len()
    };
    match (&layer.mask, layout) {
        (None, _) => "All keys".to_owned(),
        (Some(mask), None) => presets::count(count(&mut mask.iter().copied()), "key", "keys"),
        (Some(mask), Some(layout)) => {
            let all: BTreeSet<KeyId> = layout.keys.iter().map(|k| k.id.base()).collect();
            let on = mask.iter().map(|k| k.base()).filter(|k| all.contains(k));
            format!("{} of {} keys", count(&mut on.into_iter()), all.len())
        }
    }
}

/// Up to this many layers the cards are high enough for a close-up; `Pile.many` in `card.slint` says the same.
const HIGH_CARDS: usize = 6;

/// The picture of a layer: the layer alone, at full strength, also while it is hidden. `whole`: never from close up.
pub(super) fn cover_of(layer: &Layer, whole: bool) -> CoverSpec {
    let mut shown = layer.clone();
    shown.enabled = true;
    shown.opacity = 1.0;
    shown.name.clear();
    let card = effect_list::card(&layer.effect);
    if let Some(speed) = card.speed {
        layer_view::set_speed(&mut shown.effect, speed);
    }
    CoverSpec {
        layout: None,
        art: Art::Layers(vec![shown]),
        // Its own keys can be anywhere.
        framing: if card.close && !whole && layer.mask.is_none() {
            Framing::CloseUp(Crop::Letters)
        } else {
            Framing::Full
        },
    }
}
fn cards(draft: &Draft) -> Vec<LayersCard> {
    let layers = &draft.profile().layers;
    let covered = stack::covered_by(layers);
    layers
        .iter()
        .zip(covered)
        .enumerate()
        .map(|(i, (layer, by))| LayersCard {
            name: layer_view::title(layer).into(),
            hidden: !layer.enabled,
            chosen: draft.selected() == Some(i),
            under: by
                .map(|by| format!("Hidden under {}", layer_view::title(&layers[by])))
                .unwrap_or_default()
                .into(),
        })
        .collect()
}

/// Gives the draft these layers, in this order. For "Undo" of an edit that no other edit followed.
fn put_layers(draft: &mut Draft, layers: &[Layer], selected: Option<usize>) {
    while draft.remove_layer(0) {}
    for (i, layer) in layers.iter().enumerate() {
        // It goes where a new layer goes, then to its place.
        if draft.add_preset_layer(layer.clone())
            && let Some(at) = draft.selected()
        {
            draft.move_to(at, i);
        }
    }
    if let Some(i) = selected {
        draft.select(i);
    }
}

/// The layers of a look before an edit, for its "Undo".
pub(super) struct Before {
    look: ProfileId,
    layers: Vec<Layer>,
    pub(super) selected: Option<usize>,
}

pub fn layer_kind(kind: EffectKind) -> LayerKind {
    match kind {
        EffectKind::Static => LayerKind::StaticColor,
        EffectKind::Paint => LayerKind::Paint,
        EffectKind::Breathing => LayerKind::Breathing,
        EffectKind::Wave => LayerKind::Wave,
        EffectKind::Spectrum => LayerKind::Spectrum,
        EffectKind::Ripple => LayerKind::Ripple,
        EffectKind::Fade => LayerKind::Fade,
        EffectKind::Scene(_) => LayerKind::Scene,
    }
}

impl App {
    fn with_layers<R>(&self, f: impl FnOnce(&LayersUi<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        Some(f(&window.global::<LayersUi<'_>>()))
    }

    fn wire_layers(&self, window: &MainWindow) {
        let ui = window.global::<LayersUi<'_>>();
        {
            let s = self.state.borrow();
            ui.set_cards(ModelRc::from(s.layers.cards.clone()));
            ui.set_rows(ModelRc::from(s.layers.rows.clone()));
            ui.set_look_rows(ModelRc::from(s.layers.look_rows.clone()));
            ui.set_title_rows(ModelRc::from(s.layers.title_rows.clone()));
        }
        ui.set_pictures(self.cover_pictures(CoverGroup::Layers));
        ui.on_aside(|i, from, to| {
            let at = |i: i32| i.max(0) as usize;
            stack::make_room(at(i), at(from), at(to))
        });
        on!(self, ui, on_choose, |a, i| a.choose_layer(i as usize));
        on!(self, ui, on_eye, |a, i| a.toggle_layer(i as usize));
        on!(self, ui, on_strength_edited, |a, v| a
            .edit_selected(false, |l| l.opacity = v.clamp(0.0, 1.0)));
        on!(self, ui, on_strength_released, |a| a.sync_layers(true));
        on!(self, ui, on_picked, |a, row| a.layer_menu_picked(row));
        on!(self, ui, on_look_picked, |a, row| a.head_menu_picked(row));
        on!(self, ui, on_title_picked, |a, row| a.look_menu_picked(row));
        on!(self, ui, on_add, |a| a.ask_new_layer());
        on!(self, ui, on_edit, |a| a.go(Screen::Customise));
        on!(self, ui, on_choose_keys, |a| a.go(Screen::Keys));
        on!(self, ui, on_pause, |a| a.pause_layers());
        on!(self, ui, on_shift, |a, i, by| a
            .shift_layer(i as usize, by as isize));
        on!(self, ui, on_delete, |a, i| a
            .delete_layer_with_undo(i as usize));
        on!(self, ui, on_lift, |a, i| a.lift_layer(i as usize));
        on!(self, ui, on_drag_to, |a, x, y, columns| a
            .drag_layer((x, y), columns.max(1) as usize));
        on!(self, ui, on_drop, |a| {
            a.end_layer_drag(true);
        });
        on!(self, ui, on_rename, |a| a.rename_asked_layer());
        on!(self, ui, on_rename_cancel, |a| a.close_layer_rename());
        on!(self, ui, on_save, |a| a.save_asked_layer());
        on!(self, ui, on_save_cancel, |a| a.close_layer_save());
        on!(self, ui, on_replace, |a| a.replace_preset());
        on!(self, ui, on_replace_cancel, |a| a.keep_old_preset());
    }

    /// Writes the draft into the Layers screen while it is on show. During a drag the cards stay as they were: they
    /// only stand aside.
    fn sync_layers(&self, write_sliders: bool) {
        if self.state.borrow().screen != Screen::Layers {
            return;
        }
        self.check_layer_drag();
        let title_rows = self.look_menu_rows();
        sync_model(&self.state.borrow().layers.title_rows, title_rows);
        let Some(moves) = self.with_draft(|d| thumbs::moves(&d.profile().layers)) else {
            self.with_layers(|ui| {
                ui.set_ready(false);
                ui.set_title(self.look_name().into());
                ui.set_sub(SharedString::new());
                ui.set_moves(false);
            });
            sync_model(&self.state.borrow().layers.cards, Vec::new());
            sync_model(&self.state.borrow().layers.look_rows, Vec::new());
            return;
        };
        let title = self.look_name();
        let (cards, specs, chosen, n) = {
            let s = self.state.borrow();
            let draft = s.draft.as_ref().expect("asked above");
            let layers = &draft.profile().layers;
            let at = draft.selected().unwrap_or(0);
            let chosen = draft.selected_layer().map(|l| {
                (
                    format!(
                        "{}, layer {} of {}",
                        layer_view::title(l),
                        at + 1,
                        layers.len()
                    ),
                    l.opacity,
                    keys_text(l, s.layout.as_ref()),
                    layer_view::title(l),
                )
            });
            let held = s.layers.drag.is_some();
            let cards = (!held).then(|| cards(draft));
            let whole = layers.len() > HIGH_CARDS;
            let specs = layers
                .iter()
                .map(|l| cover_of(l, whole))
                .collect::<Vec<_>>();
            (cards, (!held).then_some(specs), chosen, layers.len())
        };
        let window = self.window.upgrade();
        if let Some(window) = &window {
            self.sync_layer_menus(window, n);
        }
        self.with_layers(|ui| {
            ui.set_ready(true);
            ui.set_title(title.into());
            ui.set_moves(moves);
            ui.set_can_add(n < MAX_LAYERS);
            ui.set_add_tip(if n < MAX_LAYERS { "" } else { FULL }.into());
            let (sub, strength, keys, name) = chosen.unwrap_or_default();
            ui.set_sub(sub.into());
            ui.set_strength_text(layer_view::percent(strength).into());
            if write_sliders {
                ui.set_strength(strength);
            }
            ui.set_keys(keys.into());
            ui.set_more_tip(format!("More for {name}").into());
            if ui.get_stop() >= n as i32 {
                ui.set_stop(0);
            }
        });
        if let Some(cards) = cards {
            let model = self.state.borrow().layers.cards.clone();
            sync_model(&model, cards);
        }
        if let Some(specs) = specs {
            self.set_covers(CoverGroup::Layers, specs);
        }
    }

    fn sync_layer_menus(&self, window: &MainWindow, layers: usize) {
        let icons = window.global::<Icons<'_>>();
        let (full, last) = (layers >= MAX_LAYERS, layers < 2);
        let rows = vec![
            MenuRow {
                text: "Rename".into(),
                icon: icons.get_edit(),
                ..MenuRow::default()
            },
            MenuRow {
                text: "Duplicate".into(),
                icon: icons.get_copy(),
                disabled: full,
                tip: if full { FULL } else { "" }.into(),
                ..MenuRow::default()
            },
            MenuRow {
                text: "Save as a preset".into(),
                icon: icons.get_presets(),
                ..MenuRow::default()
            },
            MenuRow {
                text: "Delete".into(),
                icon: icons.get_trash(),
                gap: true,
                disabled: last,
                tip: if last { LAST } else { "" }.into(),
                ..MenuRow::default()
            },
        ];
        let s = self.state.borrow();
        let live = s.apply_live;
        let dirty = s.draft.as_ref().is_some_and(Draft::is_dirty);
        let look = vec![
            MenuRow {
                text: "Show changes on the keyboard".into(),
                sub: if live {
                    "As you make them"
                } else {
                    "Off: the keyboard keeps the saved look"
                }
                .into(),
                icon: icons.get_kbd(),
                checked: live,
                ..MenuRow::default()
            },
            MenuRow {
                text: "Undo changes".into(),
                sub: "Back to the saved look".into(),
                icon: icons.get_undo(),
                disabled: !dirty,
                gap: true,
                ..MenuRow::default()
            },
        ];
        sync_model(&s.layers.rows, rows);
        sync_model(&s.layers.look_rows, look);
    }

    /// The name of the look in use.
    pub(super) fn look_name(&self) -> String {
        let s = self.state.borrow();
        let listed = || {
            let active = s.active.as_ref()?;
            let look = s.profiles.iter().find(|p| &p.id == active)?;
            Some(look.name.clone())
        };
        s.draft
            .as_ref()
            .map(|d| d.profile().name.clone())
            .or_else(listed)
            .unwrap_or_default()
    }

    fn head_menu_picked(&self, row: i32) {
        if row == 0 {
            let live = !self.state.borrow().apply_live;
            self.set_apply_live(live);
            self.sync_layers(true);
            self.refresh_stage();
        } else {
            self.revert_profile();
        }
    }

    fn pause_layers(&self) {
        let paused = {
            let mut s = self.state.borrow_mut();
            s.layers.paused = !s.layers.paused;
            s.layers.paused
        };
        self.with_layers(|ui| ui.set_paused(paused));
        self.refresh_stage();
    }

    // ---- One layer ----

    /// A click on a card chooses it; on the chosen one it opens the layer in Customise.
    fn choose_layer(&self, i: usize) {
        if self.with_draft(|d| d.selected()).flatten() == Some(i) {
            self.go(Screen::Customise);
        } else {
            self.select_layer(i);
        }
    }

    fn layer_menu_picked(&self, row: i32) {
        let Some(i) = self.with_draft(|d| d.selected()).flatten() else {
            return;
        };
        match row {
            RENAME => self.ask_rename_layer(i),
            DUPLICATE => self.duplicate_layer(i),
            SAVE => self.ask_save_layer_preset(i),
            DELETE => self.delete_layer_with_undo(i),
            _ => {}
        }
    }

    /// The layers as they are now, for [`App::undo_layers`].
    pub(super) fn layers_before(&self) -> Option<Before> {
        self.with_draft(|d| Before {
            look: d.profile().id.clone(),
            layers: d.profile().layers.clone(),
            selected: d.selected(),
        })
    }

    /// "Undo" of a toast: the look has the layers of `before` again, unless another look is in use by now.
    pub(super) fn undo_layers(&self, before: &Before) {
        let same = self.with_draft(|d| {
            let same = d.profile().id == before.look;
            if same {
                put_layers(d, &before.layers, before.selected);
            }
            same
        });
        if same == Some(true) {
            self.layers_edited();
            self.call_layer(before.selected);
        }
    }

    /// Other layers, or another one is chosen: what hangs on the chosen one follows.
    pub(super) fn layers_edited(&self) {
        self.state.borrow_mut().paint.color_index = 0;
        self.pull_picker_from_layer();
        self.edited(true);
    }

    /// The card of layer `i` has the focus.
    fn call_layer(&self, i: Option<usize>) {
        if let Some(i) = i
            && self.state.borrow().screen == Screen::Layers
        {
            self.with_layers(|ui| ui.set_called(i as i32));
        }
    }

    /// Alt and an arrow.
    fn shift_layer(&self, i: usize, by: isize) {
        if let Some(to) = i.checked_add_signed(by)
            && self.with_draft(|d| d.move_to(i, to)).unwrap_or(false)
        {
            self.edited(true);
            self.call_layer(Some(to));
        }
    }

    fn duplicate_layer(&self, i: usize) {
        let copied = self.with_draft(|d| {
            let Some(layer) = d.profile().layers.get(i).cloned() else {
                return false;
            };
            if !d.add_preset_layer(layer) {
                return false;
            }
            if let Some(at) = d.selected() {
                d.move_to(at, i);
            }
            true
        });
        if copied == Some(true) {
            self.layers_edited();
        }
    }

    fn delete_layer_with_undo(&self, i: usize) {
        let Some(before) = self.layers_before() else {
            return;
        };
        let Some(layer) = before.layers.get(i) else {
            return;
        };
        if before.layers.len() < 2 {
            self.toast(LAST);
            return;
        }
        let name = layer_view::title(layer);
        self.with_draft(|d| d.remove_layer(i));
        self.layers_edited();
        self.call_layer(Some(i.min(before.layers.len() - 2)));
        self.toast_undo_edit(&format!("{name} deleted"), move |app| {
            app.undo_layers(&before);
        });
    }

    // ---- A drag ----

    fn lift_layer(&self, i: usize) {
        let drag = self.with_draft(|d| Drag {
            look: d.profile().id.clone(),
            layers: d.profile().layers.len(),
            from: i,
            at: i,
        });
        if let Some(drag) = drag.filter(|d| d.layers > 1 && i < d.layers) {
            self.state.borrow_mut().layers.drag = Some(drag);
            self.with_layers(|ui| {
                ui.set_target(i as i32);
                ui.set_lifted(i as i32);
            });
        }
    }

    /// The held card is at `place`, counted in cards from the first one.
    fn drag_layer(&self, place: (f32, f32), columns: usize) {
        let Some(drag) = self.state.borrow().layers.drag.clone() else {
            return;
        };
        let to = stack::pile_index(place, columns, drag.layers).unwrap_or(drag.from);
        self.move_held(&drag, to);
    }

    fn move_held(&self, drag: &Drag, to: usize) {
        if to == drag.at {
            return;
        }
        if self.with_draft(|d| d.move_to(drag.at, to)).unwrap_or(false) {
            if let Some(drag) = &mut self.state.borrow_mut().layers.drag {
                drag.at = to;
            }
            self.with_layers(|ui| ui.set_target(to as i32));
            self.edited(true);
        }
    }

    /// Ends the drag: the layer stays where it is held (`keep`), or goes back. False without a drag.
    fn end_layer_drag(&self, keep: bool) -> bool {
        let Some(drag) = self.state.borrow().layers.drag.clone() else {
            return false;
        };
        if !keep {
            self.move_held(&drag, drag.from);
        }
        self.state.borrow_mut().layers.drag = None;
        self.with_layers(|ui| {
            ui.set_lifted(-1);
            ui.set_target(-1);
        });
        self.sync_layers(true);
        self.call_layer(Some(if keep { drag.at } else { drag.from }));
        true
    }

    /// Another look came, or a layer is gone: there is nothing to hold any more.
    fn check_layer_drag(&self) {
        let gone = {
            let s = self.state.borrow();
            s.layers.drag.as_ref().is_some_and(|drag| {
                s.draft.as_ref().is_none_or(|d| {
                    d.profile().id != drag.look || d.profile().layers.len() != drag.layers
                })
            })
        };
        if gone {
            self.state.borrow_mut().layers.drag = None;
            self.with_layers(|ui| {
                ui.set_lifted(-1);
                ui.set_target(-1);
            });
        }
    }

    // ---- Dialogs ----

    /// "Rename layer" for layer `i` of the draft, over the screen on show.
    pub(crate) fn ask_rename_layer(&self, i: usize) {
        let asked = self
            .with_draft(|d| {
                let layer = d.profile().layers.get(i)?;
                Some((layer_view::title(layer), layer_view::effect_name(layer)))
            })
            .flatten();
        if let Some((name, effect)) = asked {
            self.state.borrow_mut().layers.renaming = Some(i);
            self.with_layers(|ui| {
                ui.set_rename_text(name.into());
                ui.set_rename_hint(effect.into());
                ui.set_rename_open(true);
            });
        }
    }

    fn rename_asked_layer(&self) {
        let name = self.with_layers(|ui| ui.get_rename_text().to_string());
        let i = self.state.borrow().layers.renaming;
        self.close_layer_rename();
        if let (Some(i), Some(name)) = (i, name) {
            // The name of its effect is what it has without a name.
            let own = self
                .with_draft(|d| d.profile().layers.get(i).map(layer_view::effect_name))
                .flatten();
            let name = if own.as_deref() == Some(name.trim()) {
                ""
            } else {
                &name
            };
            self.rename_layer(i, name);
        }
    }

    fn close_layer_rename(&self) {
        self.state.borrow_mut().layers.renaming = None;
        self.with_layers(|ui| ui.set_rename_open(false));
    }

    /// "Save this layer as a preset" for layer `i` of the draft, over the screen on show.
    pub(crate) fn ask_save_layer_preset(&self, i: usize) {
        let layer = self
            .with_draft(|d| d.profile().layers.get(i).cloned())
            .flatten();
        if let Some(layer) = layer {
            let name = layer_view::title(&layer);
            self.state.borrow_mut().layers.saving = Some((layer, None));
            self.with_layers(|ui| {
                ui.set_save_text(name.into());
                ui.set_save_error(SharedString::new());
                ui.set_save_open(true);
            });
        }
    }

    fn save_asked_layer(&self) {
        let name = self.with_layers(|ui| ui.get_save_text().to_string());
        let layer = self
            .state
            .borrow()
            .layers
            .saving
            .as_ref()
            .map(|s| s.0.clone());
        let (Some(name), Some(layer)) = (name, layer) else {
            return;
        };
        let form = Form {
            name: name.trim().to_owned(),
            author: self.store().map(|s| s.author()).unwrap_or_default(),
            ..Form::default()
        };
        let built = {
            let s = self.state.borrow();
            presets::build(Subject::Layer(&layer), &form, s.layout.as_ref())
        };
        let preset = match built {
            Ok(preset) => preset,
            Err((_, why)) => {
                let why = if form.name.is_empty() {
                    "Give it a name"
                } else {
                    &why
                };
                self.with_layers(|ui| ui.set_save_error(why.into()));
                return;
            }
        };
        if self.same_named(&preset.name).is_empty() {
            self.write_layer_preset(&preset);
        } else {
            let title = format!("Replace {}?", preset.name);
            self.state.borrow_mut().layers.saving = Some((layer, Some(preset)));
            self.with_layers(|ui| {
                ui.set_save_open(false);
                ui.set_replace_title(title.into());
                ui.set_replace_open(true);
            });
        }
    }

    /// The presets of Yours with this name, in letters of any case.
    fn same_named(&self, name: &str) -> Vec<presets::Entry> {
        let s = self.state.borrow();
        let [_, yours, _] = s.presets.local();
        let is = |e: &&presets::Entry| e.title.to_lowercase() == name.to_lowercase();
        yours.iter().filter(is).cloned().collect()
    }

    /// Saves the new one before the old ones go, so a full disk loses nothing.
    fn write_layer_preset(&self, preset: &Preset) {
        let fail = |why: String| {
            self.with_layers(|ui| {
                ui.set_replace_open(false);
                ui.set_save_error(why.into());
                ui.set_save_open(true);
            });
        };
        let Some(store) = self.store() else {
            fail("There is no folder for presets.".to_owned());
            return;
        };
        let old = self.same_named(&preset.name);
        if let Err(e) = store.save(preset) {
            fail(format!("It couldn't be saved: {e}"));
            return;
        }
        for entry in &old {
            if let Err(e) = store.delete(entry) {
                log::warn!("the replaced preset {} stays: {e}", entry.key);
            }
        }
        self.with_layers(|ui| ui.set_replace_open(false));
        self.close_layer_save();
        self.reload_yours();
        self.sync_presets_ui();
        self.toast(&format!("{} is in your presets", preset.name));
    }

    fn replace_preset(&self) {
        let preset = self
            .state
            .borrow()
            .layers
            .saving
            .as_ref()
            .and_then(|s| s.1.clone());
        if let Some(preset) = preset {
            self.write_layer_preset(&preset);
        }
    }

    /// Back to the name, to give it another one.
    fn keep_old_preset(&self) {
        self.with_layers(|ui| {
            ui.set_replace_open(false);
            ui.set_save_open(true);
        });
    }

    fn close_layer_save(&self) {
        self.state.borrow_mut().layers.saving = None;
        self.with_layers(|ui| ui.set_save_open(false));
    }

    // ---- The screens from before v3 ----

    /// Moves the keyboard focus to row `i` of the layer list, once the list holds it.
    pub(crate) fn focus_layer_row(&self, i: usize) {
        self.with_model(|m| {
            m.set_focus_row(i as i32);
            m.set_focus_row_tick(m.get_focus_row_tick() + 1);
        });
    }

    pub(crate) fn select_layer(&self, i: usize) {
        let Some(before) = self.with_draft(|d| {
            let before = d.selected();
            d.select(i);
            before
        }) else {
            return;
        };
        if before != Some(i) {
            self.state.borrow_mut().paint.color_index = 0;
        }
        self.pull_picker_from_layer();
        self.draft_changed(true);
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

    /// Drag and drop: layer `from` goes to row `to`.
    pub(crate) fn move_layer_to(&self, from: usize, to: usize) {
        if self.with_draft(|d| d.move_to(from, to)).unwrap_or(false) {
            self.edited(true);
        }
    }

    pub(crate) fn rename_layer(&self, i: usize, name: &str) {
        if self
            .with_draft(|d| d.rename_layer(i, name))
            .unwrap_or(false)
        {
            self.edited(true);
        }
    }

    /// Removes layer `i` (down to none: the gallery is then the side panel). The focus goes to the row that took
    /// its place.
    pub(crate) fn delete_layer(&self, i: usize) {
        if self.with_draft(|d| d.remove_layer(i)).unwrap_or(false) {
            self.state.borrow_mut().paint.color_index = 0;
            self.pull_picker_from_layer();
            self.edited(true);
            if let Some(next) = self.with_draft(|d| d.selected()).flatten() {
                self.focus_layer_row(next);
            }
        }
    }
}
