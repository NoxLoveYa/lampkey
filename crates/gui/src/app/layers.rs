//! Layers: the pile of layers of the look, one card each, the top one first. A drag edits the draft at every place it
//! passes, so the keyboard shows the new order while the card is still held.

mod mix;

use std::rc::Rc;

use led_core::{
    BlendMode, EffectSpec, Layer, ProfileId, Rgb, Role, effect::MAX_LAYERS, preset::Preset,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App, CoverGroup,
    area::{Area, on},
    covers::{Art, CoverSpec},
    stage::{Source, StageView},
    sync_model,
};
use crate::{
    Icons, LayersCard, LayersUi, LedIcons, MainWindow, MenuRow, Screen, Tokens,
    draft::Draft,
    draw::{Crop, Framing},
    effect_list, layer_view,
    presets::{self, Subject},
    roles,
    sample::with_layout,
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
    mix_rows: Rc<VecModel<MenuRow>>,
    /// The mode the stage tries on the chosen layer, while its row in the menu is pointed at. The draft knows nothing
    /// of it, so it can't stay behind.
    tried: Option<BlendMode>,
    drag: Option<Drag>,
    paused: bool,
    /// The look and the layer the rename dialog asks about.
    renaming: Option<(ProfileId, usize)>,
    /// The layer the save dialog was opened on, and the preset made of it while the window asks whether it may replace
    /// another one.
    saving: Option<(Layer, Option<Preset>)>,
}

impl LayersState {
    /// A layer is being dragged.
    pub(super) fn held(&self) -> bool {
        self.drag.is_some()
    }
}

/// A layer that is held: where it was, and where it is now.
#[derive(Debug, Clone, PartialEq)]
struct Drag {
    look: ProfileId,
    layers: usize,
    from: usize,
    at: usize,
}

/// What the menu of a layer can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LayerAction {
    Edit,
    Effect,
    Keys,
    Eye,
    Rename,
    Duplicate,
    Save,
    Up,
    Down,
    Delete,
}

/// The menu of a layer: "..." for the chosen one, a right click for any.
const OF_A_LAYER: [LayerAction; 10] = [
    LayerAction::Edit,
    LayerAction::Effect,
    LayerAction::Keys,
    LayerAction::Eye,
    LayerAction::Rename,
    LayerAction::Duplicate,
    LayerAction::Save,
    LayerAction::Up,
    LayerAction::Down,
    LayerAction::Delete,
];

pub(super) const FULL: &str = "A look has at most 16 layers";
const LAST: &str = "A look needs one layer";

impl Area for Layers {
    fn wire(&self, app: &App, window: &MainWindow) {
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
        let mut s = app.state.borrow_mut();
        s.layers.paused = false;
        s.layers.tried = None;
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
            // The keyboard keeps the saved look, or the look without what is tried; this picture shows it.
            (Some(draft), Some(layout)) if !s.apply_live || s.layers.tried.is_some() => {
                let mut layers = draft.profile().layers.clone();
                if let (Some(mode), Some(i)) = (s.layers.tried, draft.selected()) {
                    layers[i].blend = mode;
                }
                StageView {
                    source: Source::Layers {
                        layout: Rc::new(layout.clone()),
                        layers,
                    },
                    ..view
                }
            }
            _ => view,
        }
    }

    fn draft_changed(&self, app: &App, sliders: bool) {
        app.drop_stale_rename();
        app.sync_layers(sliders);
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_layers(true);
    }

    fn layout_changed(&self, app: &App) {
        app.sync_layers(true);
    }
}

/// What a layer that lies on a base has under it in its picture: light enough to be keys that are on, and no colour of
/// its own.
const GROUND: Rgb = Rgb::new(44, 44, 48);

pub(super) fn ground() -> Layer {
    Layer::new(EffectSpec::solid(GROUND))
}

/// The picture of a layer: the layer alone, at full strength, also while it is hidden. `whole`: never from close up.
/// `over`: it lies on a base, which is there as a dim ground, so that it does not pass for all of the light.
pub(super) fn cover_of(layer: &Layer, whole: bool, over: bool) -> CoverSpec {
    let mut shown = layer.clone();
    shown.enabled = true;
    shown.opacity = 1.0;
    shown.blend = shown.effect.default_blend();
    shown.name.clear();
    let card = effect_list::card(&layer.effect);
    if let Some(speed) = card.speed {
        layer_view::set_speed(&mut shown.effect, speed);
    }
    CoverSpec {
        layout: None,
        art: Art::Layers(std::iter::once(shown).chain(over.then(ground)).collect()),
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
    layers
        .iter()
        .zip(roles::in_place(layers))
        .enumerate()
        .map(|(i, (layer, role))| LayersCard {
            name: layer_view::title(layer).into(),
            hidden: !layer.enabled,
            chosen: draft.selected() == Some(i),
            role: roles::marked(role),
            mix: if !layer.blend.is_default() && mix::can(layers, i) {
                mix::name(layer.blend)
            } else {
                ""
            }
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
    pub(super) layers: Vec<Layer>,
    pub(super) selected: Option<usize>,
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
            ui.set_mix_rows(ModelRc::from(s.layers.mix_rows.clone()));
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
        on!(self, ui, on_mix_opening, |a, w, h| a
            .list_mixes((w.max(1) as u32, h.max(1) as u32)));
        on!(self, ui, on_mix_pointed, |a, row| a.try_mix(row));
        on!(self, ui, on_mix_picked, |a, row| a.mix_picked(row));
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
                ui.set_no_base(false);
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
                    layer_view::keys_text(l, s.layout.as_ref(), true),
                    layer_view::title(l),
                    (l.blend, mix::can(layers, at)),
                )
            });
            let held = s.layers.drag.is_some();
            let cards = (!held).then(|| cards(draft));
            // Side by side they are one stack, so all show the same keyboard.
            let specs = layers
                .iter()
                .map(|l| cover_of(l, true, l.effect.kind().role() != Role::Base))
                .collect::<Vec<_>>();
            let no_base = !layers.is_empty() && !roles::has_base(layers);
            let cards = cards.map(|cards| (cards, no_base));
            (cards, (!held).then_some(specs), chosen, layers.len())
        };
        let window = self.window.upgrade();
        if let Some(window) = &window {
            self.sync_layer_menus(window);
        }
        self.with_layers(|ui| {
            ui.set_ready(true);
            ui.set_title(title.into());
            ui.set_moves(moves);
            ui.set_can_add(n < MAX_LAYERS);
            ui.set_add_tip(if n < MAX_LAYERS { "" } else { FULL }.into());
            let (sub, strength, keys, name, (mode, can_mix)) = chosen.unwrap_or_else(|| {
                let none = String::new;
                (
                    "No layers yet".into(),
                    0.0,
                    none(),
                    none(),
                    (BlendMode::default(), false),
                )
            });
            ui.set_mix(mix::name(mode).into());
            ui.set_mix_at(mix::row_of(mode));
            ui.set_can_mix(can_mix);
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
        if let Some((cards, no_base)) = cards {
            self.with_layers(|ui| ui.set_no_base(no_base));
            let model = self.state.borrow().layers.cards.clone();
            sync_model(&model, cards);
        }
        if let Some(specs) = specs {
            self.set_covers(CoverGroup::Layers, specs);
        }
    }

    // ---- Mix ----

    /// Fills the menu "Mix", with pictures of `size` physical pixels: the chosen layer over those below it.
    fn list_mixes(&self, size: (u32, u32)) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let dark = window.global::<Tokens<'_>>().get_dark();
        let scale = window.window().scale_factor();
        let s = self.state.borrow();
        let Some((draft, i)) = s.draft.as_ref().and_then(|d| Some((d, d.selected()?))) else {
            return;
        };
        let rows = with_layout(s.layout.as_ref(), |layout| {
            mix::rows(layout, &draft.profile().layers[i..], size, dark, scale)
        });
        sync_model(&s.layers.mix_rows, rows);
    }

    /// The stage shows the look with the mode of `row`; -1: as it is.
    fn try_mix(&self, row: i32) {
        let mode = mix::at(row);
        if std::mem::replace(&mut self.state.borrow_mut().layers.tried, mode) != mode {
            self.refresh_stage();
        }
    }

    fn mix_picked(&self, row: i32) {
        if let Some(mode) = mix::at(row) {
            self.edit_selected(true, |l| l.blend = mode);
        }
    }

    /// The menu of layer `i`: what each row does, and the row.
    pub(super) fn layer_rows(&self, i: usize) -> Vec<(LayerAction, MenuRow)> {
        let facts = self.with_draft(|d| {
            let layers = &d.profile().layers;
            Some((layers.get(i)?.enabled, layers.len()))
        });
        let (Some((shown, n)), Some(window)) = (facts.flatten(), self.window.upgrade()) else {
            return Vec::new();
        };
        let icons = window.global::<Icons<'_>>();
        let own = window.global::<LedIcons<'_>>();
        let row = |what: LayerAction| {
            let (text, icon) = match what {
                LayerAction::Edit => ("Edit layer", icons.get_sliders()),
                LayerAction::Effect => ("Change effect", own.get_role_animated()),
                LayerAction::Keys => ("Keys of this layer", own.get_kbd()),
                LayerAction::Eye if shown => ("Hide", icons.get_eye_off()),
                LayerAction::Eye => ("Show", icons.get_eye()),
                LayerAction::Rename => ("Rename", icons.get_edit()),
                LayerAction::Duplicate => ("Duplicate", icons.get_copy()),
                LayerAction::Save => ("Save as a preset", icons.get_presets()),
                LayerAction::Up => ("Move up", icons.get_up()),
                LayerAction::Down => ("Move down", icons.get_down()),
                LayerAction::Delete => ("Delete", icons.get_trash()),
            };
            let why_not = match what {
                LayerAction::Duplicate if n >= MAX_LAYERS => FULL,
                LayerAction::Up if i == 0 => "It lies on top already",
                LayerAction::Down if i + 1 == n => "It is the lowest already",
                LayerAction::Delete if n < 2 => LAST,
                _ => "",
            };
            // The cards lie side by side, the first one on top.
            let keys = match what {
                LayerAction::Up => "Alt+Left",
                LayerAction::Down => "Alt+Right",
                LayerAction::Delete => "Del",
                _ => "",
            };
            let row = MenuRow {
                text: text.into(),
                icon,
                keys: keys.into(),
                gap: matches!(
                    what,
                    LayerAction::Eye | LayerAction::Up | LayerAction::Delete
                ),
                disabled: !why_not.is_empty(),
                tip: why_not.into(),
                ..MenuRow::default()
            };
            (what, row)
        };
        OF_A_LAYER.map(row).into()
    }

    fn sync_layer_menus(&self, window: &MainWindow) {
        let chosen = self.with_draft(|d| d.selected()).flatten();
        let rows = chosen.map(|i| self.layer_rows(i)).unwrap_or_default();
        let rows = rows.into_iter().map(|(_, row)| row).collect();
        let icons = window.global::<Icons<'_>>();
        let own = window.global::<LedIcons<'_>>();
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
                icon: own.get_kbd(),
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
        let action = usize::try_from(row).ok().and_then(|r| OF_A_LAYER.get(r));
        if let Some(&action) = action {
            self.layer_action(action, i);
        }
    }

    pub(super) fn layer_action(&self, what: LayerAction, i: usize) {
        // These screens are about the chosen layer.
        let open = |screen| {
            self.select_layer(i);
            self.go(screen);
        };
        match what {
            LayerAction::Edit => open(Screen::Customise),
            LayerAction::Effect => open(Screen::Picker),
            LayerAction::Keys => open(Screen::Keys),
            LayerAction::Eye => self.toggle_layer(i),
            LayerAction::Rename => self.ask_rename_layer(i),
            LayerAction::Duplicate => self.duplicate_layer(i),
            LayerAction::Save => self.ask_save_layer_preset(i),
            LayerAction::Up => self.shift_layer(i, -1),
            LayerAction::Down => self.shift_layer(i, 1),
            LayerAction::Delete => self.delete_layer_with_undo(i),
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
        {
            let mut s = self.state.borrow_mut();
            s.paint.color_index = s.customise.open.unwrap_or(0);
        }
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
                let names = (layer_view::title(layer), layer_view::effect_name(layer));
                Some((d.profile().id.clone(), names))
            })
            .flatten();
        if let Some((look, (name, effect))) = asked {
            self.state.borrow_mut().layers.renaming = Some((look, i));
            self.with_layers(|ui| {
                ui.set_rename_text(name.into());
                ui.set_rename_hint(effect.into());
                ui.set_rename_open(true);
            });
        }
    }

    fn rename_asked_layer(&self) {
        let name = self.with_layers(|ui| ui.get_rename_text().to_string());
        let asked = self.state.borrow().layers.renaming.clone();
        self.close_layer_rename();
        if let (Some((look, i)), Some(name)) = (asked, name)
            && self.with_draft(|d| d.profile().id == look) == Some(true)
        {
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

    /// Another look took over (the tray, a second window): the dialog asks about a layer that is not on screen.
    fn drop_stale_rename(&self) {
        let stale = {
            let s = self.state.borrow();
            let look = s.draft.as_ref().map(|d| &d.profile().id);
            s.layers
                .renaming
                .as_ref()
                .is_some_and(|(asked, _)| Some(asked) != look)
        };
        if stale {
            self.close_layer_rename();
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
        let name = name.trim();
        let author = self.store().map(|s| s.author()).unwrap_or_default();
        let built = {
            let s = self.state.borrow();
            presets::build(Subject::Layer(&layer), name, &author, s.layout.as_ref())
        };
        let preset = match built {
            Ok(preset) => preset,
            Err(why) => {
                let why = if name.is_empty() {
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
        let saved = match store.save(preset) {
            Ok(saved) => saved,
            Err(e) => return fail(format!("It couldn't be saved: {e}")),
        };
        for entry in &old {
            match store.delete(entry) {
                Ok(()) => self.yours_removed(&entry.key),
                Err(e) => log::warn!("the replaced preset {} stays: {e}", entry.key),
            }
        }
        self.with_layers(|ui| ui.set_replace_open(false));
        self.close_layer_save();
        self.yours_saved(saved);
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

    pub(crate) fn rename_layer(&self, i: usize, name: &str) {
        if self
            .with_draft(|d| d.rename_layer(i, name))
            .unwrap_or(false)
        {
            self.edited(true);
        }
    }
}
