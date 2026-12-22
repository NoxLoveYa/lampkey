//! Presets (`docs/DESIGN.md` 5.7 and 5.8): the page with every preset, the page of one, and what both do with them.
//! What a preset is and how it is stored is in `crate::presets`. Nothing here asks the daemon for a preset: files are
//! the GUI's, and a preset reaches the daemon as a plain look. The real keyboard changes only with "Use".

mod card;
mod detail;
mod files;
mod gallery;
mod list;
mod save;

use std::rc::Rc;

use led_core::{EffectKind, Layout, Profile, ipc::Request, preset::Preset};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

pub(super) use self::card::{board_name, use_key};
use self::{
    card::Shelf,
    gallery::{RowArt, gallery_rows},
    list::Page,
    save::SaveCtx,
};
use super::{
    App, Tag,
    anim::with_layout,
    area::{Area, on},
    layer_presets,
    looks::unique_name,
    online::{Intent, OnlineState},
    stage::StageView,
    sync_model,
};
use crate::{
    LayerPresetRow, MainWindow, PresetCard, PresetRow, PresetsModel, Screen,
    look::Session,
    presets::{self, Entry, Store},
};

#[derive(Default)]
pub(crate) struct Models {
    cards: Rc<VecModel<PresetCard>>,
    gallery: Rc<VecModel<PresetRow>>,
    save_tags: Rc<VecModel<SharedString>>,
    /// The inspector's Preset menu (`layer_presets`).
    pub(super) layer_presets: Rc<VecModel<LayerPresetRow>>,
    pub(super) other_colors: Rc<VecModel<LayerPresetRow>>,
    pub(super) matching: super::mapping::Models,
    /// How many rows of `layer_presets` each group has (Yours, Downloaded, Built in).
    pub(super) group_counts: Rc<VecModel<i32>>,
}

#[derive(Default)]
pub(crate) struct PresetsState {
    builtin: Vec<Entry>,
    yours: Vec<Entry>,
    /// The key of the preset opened last: the page of one preset and Choose keys show it.
    pub(super) selected: Option<String>,
    /// Where the page of one preset was opened from.
    from: Option<Screen>,
    pub(super) page: Page,
    shelf: Shelf,
    /// The presets the dialogs ask about.
    renaming: Option<String>,
    deleting: Option<String>,
    save: Option<SaveCtx>,
    /// The online presets: the list, and where each file is.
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

    /// The key an entry has, for one as the screens name it.
    fn key_of(&self, name: &str) -> Option<String> {
        let built_in = format!("builtin/{name}");
        [name, &built_in]
            .into_iter()
            .find(|key| self.entry(key).is_some())
            .map(str::to_owned)
    }
}

/// The area `presets`: `ui/presets`.
pub(crate) struct Presets;

/// The area `preset`, one preset opened: `ui/preset`.
pub(crate) struct PresetPage;

impl Area for Presets {
    fn wire(&self, app: &App, window: &MainWindow) {
        app.presets_init();
        app.wire_page(window);
    }

    fn opened(&self, app: &App, from: Screen) {
        app.presets_opened(from);
        app.page_opened(from);
    }

    fn closed(&self, app: &App, to: Screen) {
        app.presets_closed(to);
    }

    fn draft_changed(&self, app: &App, _: bool) {
        app.presets_changed();
    }

    fn profiles_changed(&self, app: &App) {
        app.presets_changed();
    }

    fn layout_changed(&self, app: &App) {
        app.sync_presets_ui();
    }
}

impl Area for PresetPage {
    fn wire(&self, app: &App, window: &MainWindow) {
        app.wire_detail(window);
    }

    fn opened(&self, app: &App, from: Screen) {
        app.presets_opened(from);
        app.sync_detail();
        app.online_selection_changed();
    }

    fn closed(&self, app: &App, to: Screen) {
        app.presets_closed(to);
    }

    fn parent(&self, app: &App, _: Screen) -> Option<Screen> {
        let from = app.state.borrow().presets.from;
        Some(from.unwrap_or(Screen::Presets))
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        app.preset_stage()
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

    /// The presets folder is read, and what the gallery and the Save dialog use of the presets is wired.
    fn presets_init(&self) {
        {
            let mut s = self.state.borrow_mut();
            s.presets.builtin = presets::builtin();
            s.presets.online = OnlineState::new(presets::builtin_ids());
        }
        self.reload_yours();
        self.with_presets(|m| {
            m.set_gallery_rows(ModelRc::from(self.preset_models.gallery.clone()));
            m.set_save_tags(ModelRc::from(self.preset_models.save_tags.clone()));
            on!(self, m, on_gallery_pick, |a, key| a.gallery_pick(&key));
            on!(self, m, on_browse_effects, |a| a.browse_effects());
            on!(self, m, on_open_save, |a, what| a.open_save(what));
            on!(self, m, on_save_pick, |a, what| a.save_pick(what));
            on!(self, m, on_save_edited, |a| a.save_edited());
            on!(self, m, on_save_tag_edited, |a, text| a
                .save_tag_edited(&text));
            on!(self, m, on_save_tag_add, |a, text| a.save_tag_add(&text));
            on!(self, m, on_save_tag_remove, |a, i| a.save_tag_remove(i));
            on!(self, m, on_save_commit, |a| a.save_commit());
            on!(self, m, on_save_export, |a| a.save_export());
            on!(self, m, on_save_cancel, |a| a.close_save());
            on!(self, m, on_save_share_help, |a| a.save_share_help());
        });
        self.sync_presets_ui();
    }

    pub(super) fn reload_yours(&self) {
        let yours = self.store().map(|s| s.load()).unwrap_or_default();
        let mut s = self.state.borrow_mut();
        s.presets.yours = yours;
        s.presets.yours_reads += 1;
        s.presets.art.forget("yours/");
        s.presets.shelf.forget("yours/");
    }

    /// The folder is read again when the presets open.
    pub(super) fn presets_opened(&self, from: Screen) {
        if !from.shows_presets() {
            self.reload_yours();
            self.online_opened();
        }
    }

    pub(super) fn presets_closed(&self, to: Screen) {
        if !to.shows_presets() {
            self.online_left();
        }
    }

    /// The looks or the draft changed: what is on the keyboard and what is in My looks follows.
    fn presets_changed(&self) {
        if self.state.borrow().screen.shows_presets() {
            self.sync_presets_screen();
        }
    }

    /// Writes what every screen shows of the presets.
    pub(crate) fn sync_presets_ui(&self) {
        let rows = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let p = &mut s.presets;
            p.art.for_layout(s.layout.as_ref());
            gallery_rows(
                &p.builtin,
                &p.yours,
                &p.online.entries,
                s.layout.as_ref(),
                &mut p.art,
            )
        };
        sync_model(&self.preset_models.gallery, rows);
        self.sync_layer_presets();
        self.sync_presets_screen();
    }

    /// The part of the area that is on screen.
    fn sync_presets_screen(&self) {
        let screen = self.state.borrow().screen;
        match screen {
            Screen::Presets => self.sync_page(),
            Screen::Preset => {
                self.sync_detail();
                self.refresh_stage();
            }
            // Choose keys holds the preset it began with.
            Screen::Match => {}
            _ => {}
        }
    }

    /// Opens the page of the preset `key` (`builtin/<id>`, `yours/<file>`, `online/<id>`, or the bare id of a built-in
    /// one). It leads back to the screen it was opened from. `false` when there is no such preset.
    pub fn open_preset(&self, key: &str) -> bool {
        {
            let mut s = self.state.borrow_mut();
            let Some(key) = s.presets.key_of(key) else {
                return false;
            };
            if !matches!(s.screen, Screen::Preset | Screen::Match) {
                s.presets.from = Some(s.screen);
            }
            s.presets.selected = Some(key);
        }
        if self.state.borrow().screen == Screen::Preset {
            self.sync_detail();
            self.refresh_stage();
            self.online_selection_changed();
        } else {
            self.go(Screen::Preset);
        }
        true
    }

    /// [`App::open_preset`] has a page for it.
    pub(super) fn has_preset(&self, key: &str) -> bool {
        !key.is_empty() && self.state.borrow().presets.key_of(key).is_some()
    }

    /// The preset `key` stands for (as in [`App::open_preset`]), when it is on this computer.
    pub fn preset_named(&self, key: &str) -> Option<Preset> {
        let s = self.state.borrow();
        let key = s.presets.key_of(key)?;
        s.presets.entry(&key)?.preset().cloned()
    }

    pub(super) fn selected_preset(&self) -> Option<(Entry, Preset)> {
        let s = self.state.borrow();
        let entry = s.presets.entry(s.presets.selected.as_deref()?)?;
        let preset = entry.preset()?.clone();
        Some((entry.clone(), preset))
    }

    // ---- What is done with a preset ----

    /// "Use": it goes on the keyboard; painted keys without a place there are left out.
    pub(super) fn use_selected(&self) {
        if self.online_gate(Intent::Use) {
            return;
        }
        if let Some((entry, preset)) = self.selected_preset() {
            self.use_preset(use_key(&entry.key), &preset);
            self.toast(&format!("{} is on your keyboard", preset.name));
        }
    }

    /// "Save to My looks": the preset in use is kept as it is; another one becomes a look, and the keyboard does not
    /// change.
    pub(super) fn save_selected(&self) {
        if self.online_gate(Intent::Save) {
            return;
        }
        let Some((entry, preset)) = self.selected_preset() else {
            return;
        };
        let (in_use, file) = {
            let s = self.state.borrow();
            let looks = card::Looks::of(&s);
            let placed = on_keyboard(&preset, s.layout.as_ref());
            let mut file = placed.to_profile_file();
            let names: Vec<&str> = s.profiles.iter().map(|p| p.name.as_str()).collect();
            file.name = unique_name(&names, &file.name);
            (looks.uses(&entry), file)
        };
        if in_use {
            return self.keep_preset();
        }
        match file.to_json() {
            Ok(json) => self.send(Request::ImportProfile { json }, Tag::AddPreset),
            Err(e) => self.show_error(&format!("Couldn't save {}: {e}", preset.name)),
        }
    }

    /// The daemon made the look of a preset.
    pub(crate) fn preset_added(&self, look: Profile) {
        let id = look.id;
        self.toast_with(
            &format!("{} is in My looks now", look.name),
            "Undo",
            move |app| app.with_session(|s: &mut Session| s.delete(&id)),
        );
    }

    /// "Add as a layer": the effect of the preset goes into the look on the keyboard, and Customise opens on it.
    pub(super) fn add_as_layer(&self, preset: &Preset) {
        let placed = on_keyboard(preset, self.state.borrow().layout.as_ref());
        let Ok(layer) = placed.into_layer() else {
            return;
        };
        match self.with_draft(|d| d.add_preset_layer(layer)) {
            None => {
                return self.show_error("Your look is still loading. Try again in a moment.");
            }
            Some(false) => {
                return self.show_error("A look has at most 16 layers. Remove one to add another.");
            }
            Some(true) => {}
        }
        self.state.borrow_mut().paint.color_index = 0;
        self.pull_picker_from_layer();
        self.edited(true);
        self.with_model(|m| m.set_gallery_open(false));
        self.go(Screen::Customise);
        self.toast(&format!("{} added as a layer", preset.name));
    }

    /// A preset of the gallery's tab: one layer into the draft.
    fn gallery_pick(&self, key: &str) {
        if let Some(preset) = self.preset_named(key) {
            self.add_as_layer(&preset);
        }
    }

    /// Try is gone, so there is nothing to stop.
    // shortcut: kept for the call in `layer_presets.rs`, which another change owns; remove both together.
    pub(crate) fn stop_try(&self) {}

    /// For tests: how many times the inspector's Preset menu built its lists.
    #[doc(hidden)]
    pub fn layer_menu_builds(&self) -> usize {
        self.state.borrow().presets.layer_menu.builds
    }
}
