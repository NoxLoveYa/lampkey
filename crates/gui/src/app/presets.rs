//! Presets: the Presets view (Built in and Yours), Add, Try on keyboard, Save as preset, Import and Export, and the
//! gallery's Presets tab (`docs/PRESETS.md` §4). What a preset is and how it is stored is in `crate::presets`; this
//! file is the screen's behaviour. Nothing here asks the daemon for a preset: files are the GUI's, and a profile
//! preset reaches the daemon as a plain profile (`ImportProfile`), an effect preset as a layer of the draft.

mod detail;
mod files;
mod list;
mod save;

pub(super) use list::sync_row;

use std::rc::Rc;

use self::{list::RowArt, save::SaveCtx};
use led_core::{
    DeviceId, EffectKind, Layout, Profile,
    ipc::Request,
    preset::{Kind, Preset},
};
use slint::{ComponentHandle, Model as _, ModelRc, SharedString, VecModel};

use super::{
    App, MapRequest, MapTarget, Tag,
    anim::with_layout,
    area::Area,
    layer_presets,
    looks::unique_name,
    online::{Intent, OnlineState},
};
use crate::{
    LayerPresetRow, MainWindow, PresetRow, PresetsModel, Screen,
    presets::{self, Entry, Filter, Store},
    reference_layout,
};

#[derive(Default)]
pub(crate) struct Models {
    rows: Rc<VecModel<PresetRow>>,
    gallery: Rc<VecModel<PresetRow>>,
    tag_options: Rc<VecModel<SharedString>>,
    tags: Rc<VecModel<SharedString>>,
    save_tags: Rc<VecModel<SharedString>>,
    /// The inspector's Preset menu (`layer_presets`).
    pub(super) layer_presets: Rc<VecModel<LayerPresetRow>>,
    pub(super) other_colors: Rc<VecModel<LayerPresetRow>>,
    /// How many rows of `layer_presets` each group has (Yours, Downloaded, Built in).
    pub(super) group_counts: Rc<VecModel<i32>>,
}

#[derive(Default)]
pub(crate) struct PresetsState {
    builtin: Vec<Entry>,
    yours: Vec<Entry>,
    /// The key of the preset the detail shows; always one of the rows when there are any.
    pub(super) selected: Option<String>,
    filter: Filter,
    /// "Any tag" first, then every tag of the presets.
    tag_options: Vec<String>,
    pub(crate) paused: bool,
    /// The entry of Yours the delete prompt asks about.
    deleting: Option<String>,
    save: Option<SaveCtx>,
    /// The Online group: the list, and where each file is.
    pub(super) online: OnlineState,
    art: RowArt,
    /// What the inspector's Preset menu lists now, so a slider drag does not build or write the same rows again.
    pub(super) layer_menu: layer_presets::Shown,
    /// How many times Yours was read from its folder.
    yours_reads: u64,
}

impl PresetsState {
    /// The presets on this computer: built in, Yours and downloaded.
    pub(super) fn local(&self) -> [&[Entry]; 3] {
        [&self.builtin, &self.yours, &self.online.entries]
    }

    /// Counts up whenever the files behind `local` are read or rebuilt again.
    fn generation(&self) -> u64 {
        self.yours_reads + self.online.generation()
    }

    /// The Preset menu's lists for an effect of `kind`: built again only for another kind or other files. Returns
    /// which of the two lists changed.
    pub(super) fn refresh_layer_menu(&mut self, kind: Option<EffectKind>) -> (bool, bool) {
        let generation = self.generation();
        let local = [&self.builtin[..], &self.yours, &self.online.entries];
        self.layer_menu.refresh(local, kind, generation)
    }

    pub(super) fn entry(&self, key: &str) -> Option<&Entry> {
        self.builtin
            .iter()
            .chain(&self.yours)
            .chain(&self.online.entries)
            .find(|e| e.key == key)
    }
}

/// The area `presets`: `ui/presets`.
pub(crate) struct Presets;

/// The area `preset`, one preset opened: `ui/preset`.
pub(crate) struct PresetPage;

impl Area for Presets {
    fn wire(&self, app: &App, _: &MainWindow) {
        app.presets_init();
    }

    fn opened(&self, app: &App, from: Screen) {
        if !from.shows_presets() {
            app.presets_opened();
        }
    }

    fn closed(&self, app: &App, to: Screen) {
        if !to.shows_presets() {
            app.presets_left();
        }
    }

    fn profiles_changed(&self, app: &App) {
        app.profile_state_changed();
    }
}

impl Area for PresetPage {
    fn opened(&self, app: &App, from: Screen) {
        Presets.opened(app, from);
    }

    fn closed(&self, app: &App, to: Screen) {
        Presets.closed(app, to);
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Presets)
    }
}

/// `preset` with its keys placed on the keyboard shown (the sample keyboard when there is none).
pub(super) fn on_keyboard(preset: &Preset, layout: Option<&Layout>) -> Preset {
    with_layout(layout, |l| {
        presets::mapped(preset, l).unwrap_or_else(|_| preset.clone())
    })
}

impl App {
    pub(super) fn with_presets<R>(&self, f: impl FnOnce(&PresetsModel<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        let model = window.global::<PresetsModel>();
        Some(f(&model))
    }

    pub(super) fn store(&self) -> Option<Store> {
        self.host.presets_dir().map(Store::new)
    }

    /// The presets folder is read, the models are handed to the screens, and the callbacks are wired.
    pub(crate) fn presets_init(&self) {
        {
            let mut s = self.state.borrow_mut();
            s.presets.builtin = presets::builtin();
            s.presets.online = OnlineState::new(presets::builtin_ids());
        }
        self.reload_yours();
        self.with_presets(|m| {
            m.set_rows(ModelRc::from(self.preset_models.rows.clone()));
            m.set_gallery_rows(ModelRc::from(self.preset_models.gallery.clone()));
            m.set_tag_options(ModelRc::from(self.preset_models.tag_options.clone()));
            m.set_tags(ModelRc::from(self.preset_models.tags.clone()));
            m.set_save_tags(ModelRc::from(self.preset_models.save_tags.clone()));
        });
        self.wire_presets();
        self.sync_presets_ui();
    }

    pub(super) fn reload_yours(&self) {
        let yours = self.store().map(|s| s.load()).unwrap_or_default();
        let mut s = self.state.borrow_mut();
        s.presets.yours = yours;
        s.presets.yours_reads += 1;
        s.presets.art.forget_yours();
    }

    /// The folder is read again when the presets open.
    fn presets_opened(&self) {
        self.reload_yours();
        // Shows the list: with the Online group's list, or alone when there is none.
        self.online_opened();
    }

    fn presets_left(&self) {
        self.online_left();
    }

    /// The looks or the draft changed (another look, a rename, an edit): what Add says follows.
    pub(crate) fn profile_state_changed(&self) {
        if self.state.borrow().screen.shows_presets() {
            self.sync_presets_ui();
        }
    }

    // ---- The toolbar and the list ----

    /// "Add" of the detail card, or "Keep" of the banner.
    pub(super) fn add_selected(&self) {
        if self.online_gate(Intent::Add) {
            return;
        }
        let Some((_, preset)) = self.selected_preset() else {
            return;
        };
        // Try ends after the add, not before: a revert that is still on its way would replace a draft the add changed.
        self.add_preset(preset);
        self.stop_try();
    }

    /// "Review key mapping…" of the detail card: the mapping window for the selected preset on the keyboard shown,
    /// also when every key has a place already. Apply adds the preset as fitted.
    fn review_selected(&self) {
        let Some((_, preset)) = self.selected_preset() else {
            return;
        };
        self.stop_try();
        let device = self.state.borrow().selected.clone();
        self.start_mapping(preset, device);
    }

    /// A preset of the gallery's tab: one layer into the draft.
    fn gallery_pick(&self, key: &str) {
        let preset = {
            let s = self.state.borrow();
            s.presets.entry(key).and_then(Entry::preset).cloned()
        };
        if let Some(preset) = preset {
            self.add_preset(preset);
        }
    }

    /// Adds `preset` for the selected keyboard: through the mapping window when keys need a place, else at once.
    pub(crate) fn add_preset(&self, preset: Preset) {
        let (layout, device) = {
            let s = self.state.borrow();
            (s.layout.clone(), s.selected.clone())
        };
        let Some(layout) = layout else {
            return self.finish_add(preset);
        };
        if presets::to_map(&preset, &layout) > 0 {
            return self.start_mapping(preset, device);
        }
        match presets::mapped(&preset, &layout) {
            Ok(mapped) => self.finish_add(mapped),
            Err(e) => self.show_error(&format!("Couldn't add the preset: {e}")),
        }
    }

    /// Opens the key mapping window for `preset`: it was made on its own layout, and the person places the keys the
    /// keyboards lack. The source is the keyboard shown when it has that layout, else the layout as data; the targets
    /// are the connected keyboards. Apply adds the mapped preset, Cancel adds nothing. Without a source layout the
    /// preset is added as it is, and the person is told.
    pub(crate) fn start_mapping(&self, preset: Preset, target_device: Option<DeviceId>) {
        let (source, targets, current) = {
            let s = self.state.borrow();
            let source = preset
                .layout
                .as_ref()
                .and_then(|l| match s.layout.as_ref() {
                    Some(shown) if shown.id == l.id => Some(shown.clone()),
                    _ => reference_layout::load(&l.id),
                });
            let mut targets = Vec::new();
            let mut current = None;
            for device in s.devices.iter().filter(|d| crate::devices::is_usable(d)) {
                let layout = device.layout.as_ref().and_then(|l| {
                    let shown = (s.selected.as_ref() == Some(&device.id))
                        .then(|| s.layout.clone())
                        .flatten();
                    shown.or_else(|| reference_layout::load(&l.id))
                });
                let Some(layout) = layout else { continue };
                if target_device.as_ref() == Some(&device.id) {
                    current = Some(targets.len());
                }
                targets.push(MapTarget {
                    name: device.name.clone(),
                    layout,
                });
            }
            // The keyboard Add checked is the one shown. When it is none of the usable ones (its device is gone or
            // its layout unknown to this build), it is still the one to fit, named after its device.
            if current.is_none()
                && let Some(layout) = s.layout.clone()
            {
                let name = s
                    .devices
                    .iter()
                    .find(|d| Some(&d.id) == target_device.as_ref())
                    .map_or_else(|| layout.model.clone(), |d| d.name.clone());
                current = Some(targets.len());
                targets.push(MapTarget { name, layout });
            }
            (source, targets, current)
        };
        let (Some(source), Some(current)) = (source, current) else {
            self.show_error("Key mapping unavailable for this layout");
            return self.finish_add(preset);
        };
        let request = MapRequest {
            name: preset.name.clone(),
            layers: preset.layers.clone(),
            source,
            targets,
            current,
            confirm: match preset.kind {
                Kind::Profile => "Add profile",
                Kind::Effect => "Add layer",
            }
            .to_owned(),
        };
        let weak = self.me.clone();
        self.open_mapping(request, move |fitted| {
            let (Some(app), Some(fitted)) = (weak.upgrade(), fitted) else {
                return;
            };
            match fitted.apply(&preset.layers) {
                Ok(layers) => app.finish_add(Preset { layers, ..preset }),
                Err(e) => app.show_error(&format!("Couldn't add the preset: {e}")),
            }
        });
    }

    /// `preset` has its keys on the keyboard now: a profile preset becomes a profile, an effect preset a layer.
    fn finish_add(&self, preset: Preset) {
        match preset.kind {
            Kind::Profile => self.add_profile(preset),
            Kind::Effect => self.add_effect(preset),
        }
    }

    fn add_profile(&self, preset: Preset) {
        let mut file = preset.to_profile_file();
        {
            let s = self.state.borrow();
            let names: Vec<&str> = s.profiles.iter().map(|p| p.name.as_str()).collect();
            file.name = unique_name(&names, &file.name);
        }
        match file.to_json() {
            Ok(json) => self.send(Request::ImportProfile { json }, Tag::AddPreset),
            Err(e) => self.show_error(&format!("Couldn't add the preset: {e}")),
        }
    }

    /// The daemon made the profile of a preset: it is selected in Profiles, and the toast offers to use it.
    pub(crate) fn preset_added(&self, profile: Profile) {
        let (id, name) = (profile.id.clone(), profile.name.clone());
        self.toast_with(
            &format!("Added {name} to profiles"),
            "Use now",
            move |app| app.use_look(&id),
        );
    }

    fn add_effect(&self, preset: Preset) {
        let name = preset.name.clone();
        let Ok(layer) = preset.into_layer() else {
            return;
        };
        let added = self.with_draft(|d| (d.add_preset_layer(layer), d.profile().name.clone()));
        let (done, profile) = match added {
            None => {
                self.show_error("The profile is still loading. Try again in a moment.");
                return;
            }
            Some(added) => added,
        };
        if !done {
            self.show_error("A profile has at most 16 layers. Remove one to add another.");
            return;
        }
        self.state.borrow_mut().paint.color_index = 0;
        self.pull_picker_from_layer();
        self.edited(true);
        self.with_model(|m| m.set_gallery_open(false));
        self.go(Screen::Lighting);
        if let Some(at) = self.with_draft(|d| d.selected()).flatten() {
            self.focus_layer_row(at);
        }
        self.toast(&format!("Added {name} to {profile}"));
    }

    // ---- Use ----

    /// The button that was "Try on keyboard": the preset is used and stays on the keyboard.
    pub(super) fn try_selected(&self) {
        if self.online_gate(Intent::Try) {
            return;
        }
        if let Some((entry, preset)) = self.selected_preset() {
            self.use_preset(&entry.key, &preset);
        }
    }

    /// Try is gone, so there is nothing to stop.
    // shortcut: kept for the call in `layer_presets.rs`, which another change owns; remove both together.
    pub(crate) fn stop_try(&self) {}

    // ---- Export, import, delete ----

    fn wire_presets(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let model = window.global::<PresetsModel>();
        let app = self
            .me
            .upgrade()
            .expect("the app outlives its window callbacks");
        macro_rules! on {
            ($register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = app.me.clone();
                model.$register(move |$($arg),*| {
                    if let Some($a) = weak.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_online_refresh, |a| a.online_refresh());
        on!(on_filters_changed, |a| a.filters_changed());
        on!(on_clear_filters, |a| a.clear_filters());
        on!(on_import_file, |a| a.import_file());
        on!(on_select, |a, key| a.select_preset(&key));
        on!(on_preview_resized, |a| a.sync_presets_ui());
        on!(on_toggle_paused, |a| a.toggle_paused());
        on!(on_add, |a| a.add_selected());
        on!(on_try_on, |a| a.try_selected());
        on!(on_export_file, |a| a.export_selected());
        on!(on_delete_selected, |a| a.delete_selected());
        on!(on_tag_clicked, |a, tag| a.tag_clicked(&tag));
        on!(on_review, |a| a.review_selected());
        on!(on_gallery_pick, |a, key| a.gallery_pick(&key));
        on!(on_browse_effects, |a| a.browse_effects());
        on!(on_open_save, |a, what| a.open_save(what));
        on!(on_save_pick, |a, what| a.save_pick(what));
        on!(on_save_edited, |a| a.save_edited());
        on!(on_save_tag_edited, |a, text| a.save_tag_edited(&text));
        on!(on_save_tag_add, |a, text| a.save_tag_add(&text));
        on!(on_save_tag_remove, |a, i| a.save_tag_remove(i));
        on!(on_save_commit, |a| a.save_commit());
        on!(on_save_export, |a| a.save_export());
        on!(on_save_cancel, |a| a.close_save());
        on!(on_save_share_help, |a| a.save_share_help());
    }

    /// For tests: the names the Presets view lists, in order.
    #[doc(hidden)]
    pub fn preset_row_names(&self) -> Vec<String> {
        self.preset_models
            .rows
            .iter()
            .map(|r| r.name.to_string())
            .collect()
    }

    /// For tests: how many times the inspector's Preset menu built its lists.
    #[doc(hidden)]
    pub fn layer_menu_builds(&self) -> usize {
        self.state.borrow().presets.layer_menu.builds
    }
}
