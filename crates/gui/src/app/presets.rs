//! Presets (`docs/DESIGN.md` 5.7 and 5.8): the page with every preset, the page of one, and what both do with them.
//! What a preset is and how it is stored is in `crate::presets`. Nothing here asks the daemon for a preset: files are
//! the GUI's, and a preset reaches the daemon as a plain look. The real keyboard changes only with "Use".

mod card;
mod detail;
mod files;
mod list;
mod trying;
mod wall;

use std::rc::Rc;

use led_core::{Layout, Profile, ipc::Request, preset::Preset};
use slint::{Timer, VecModel};

pub(super) use self::card::{board_name, use_key};
use self::{card::Shelf, list::Page, trying::Trying, wall::Abouts};
use super::{
    App, Tag,
    area::Area,
    looks::unique_name,
    online::{Intent, OnlineState},
    stage::StageView,
};
use crate::{
    MainWindow, PresetCard, Screen,
    look::Session,
    online::answer,
    presets::{self, Entry, Store, Yours},
    roles, sample,
};

#[derive(Default)]
pub(crate) struct Models {
    cards: Rc<VecModel<PresetCard>>,
    /// Goes on with a wall that takes more than one pass.
    fitting: Timer,
    pub(super) matching: super::mapping::Models,
}

#[derive(Default)]
pub(crate) struct PresetsState {
    builtin: Vec<Entry>,
    yours: Vec<Entry>,
    /// Counts the readings of the folder: an answer of an older one is dropped.
    reading: u64,
    /// The files over the limit that the last reading left out.
    left_out: usize,
    /// The key of the preset opened last: the page of one preset and Choose keys show it.
    pub(super) selected: Option<String>,
    /// Where the page of one preset was opened from.
    from: Option<Screen>,
    pub(super) page: Page,
    /// What was worked out of the presets.
    abouts: Abouts,
    shelf: Shelf,
    trying: Trying,
    /// The presets the dialogs ask about.
    renaming: Option<String>,
    deleting: Option<String>,
    /// The online presets: the list, and where each file is.
    pub(super) online: OnlineState,
}

impl PresetsState {
    /// The files of the folder may have other content now.
    fn forget_yours(&mut self) {
        self.shelf.forget("yours/");
        self.abouts.forget("yours/");
    }

    /// The presets on this computer: built in, Yours and downloaded.
    pub(super) fn local(&self) -> [&[Entry]; 3] {
        [&self.builtin, &self.yours, self.online.listed()]
    }

    pub(super) fn entry(&self, key: &str) -> Option<&Entry> {
        self.builtin
            .iter()
            .chain(&self.yours)
            .chain(self.online.listed())
            .find(|e| e.key == key)
    }

    /// The key an entry has, for one as the screens name it.
    pub(super) fn key_of(&self, name: &str) -> Option<String> {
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
        app.end_try();
        app.presets_closed(to);
    }

    fn devices_changed(&self, app: &App) {
        // The light can be off now.
        if app.state.borrow().screen == Screen::Preset {
            app.follow_try();
            app.sync_detail();
        }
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
    sample::with_layout(layout, |l| {
        presets::mapped(preset, l).unwrap_or_else(|_| preset.clone())
    })
}

impl App {
    pub(super) fn store(&self) -> Option<Store> {
        self.host.presets_dir().map(Store::new)
    }

    /// The presets are read.
    fn presets_init(&self) {
        {
            let mut s = self.state.borrow_mut();
            s.presets.builtin = presets::builtin();
            let answer = self.host.data_dir().map(|dir| answer::read(&dir));
            s.presets.online = OnlineState::new(presets::builtin_ids(), answer.unwrap_or_default());
        }
        self.reload_yours();
        self.sync_presets_ui();
    }

    /// Reads the folder again. The list on screen stays until the new one is there.
    pub(super) fn reload_yours(&self) {
        let reading = {
            let mut s = self.state.borrow_mut();
            s.presets.reading += 1;
            s.presets.reading
        };
        let store = self.store();
        let read = Box::new(move || store.map(|s| s.read()).unwrap_or_default());
        if let Some(yours) = self.host.read_presets(reading, read) {
            self.set_yours(yours);
        }
    }

    /// A reading of the folder that was done on a thread of its own. One older than the last change is dropped.
    pub fn presets_read(&self, reading: u64, yours: Yours) {
        if reading != self.state.borrow().presets.reading {
            return;
        }
        self.set_yours(yours);
        self.sync_presets_ui();
        self.sync_offers();
    }

    fn set_yours(&self, yours: Yours) {
        let more = {
            let mut s = self.state.borrow_mut();
            s.presets.yours = yours.entries;
            s.presets.forget_yours();
            let changed = s.presets.left_out != yours.left_out;
            s.presets.left_out = yours.left_out;
            yours.left_out.min(if changed { usize::MAX } else { 0 })
        };
        if more > 0 {
            self.toast(&format!(
                "Too many presets: {more} files of Yours are not listed."
            ));
        }
    }

    /// The app's own change of the folder: it shows at once, and the folder is read again behind it.
    fn yours_changed(&self, change: impl FnOnce(&mut Vec<Entry>)) {
        {
            let mut s = self.state.borrow_mut();
            change(&mut s.presets.yours);
            presets::sort_by_name(&mut s.presets.yours);
            s.presets.forget_yours();
        }
        self.reload_yours();
    }

    /// A file of Yours was written.
    pub(super) fn yours_saved(&self, entry: Entry) {
        self.yours_changed(|yours| {
            yours.retain(|e| e.key != entry.key);
            yours.push(entry);
        });
    }

    /// A file of Yours was removed.
    pub(super) fn yours_removed(&self, key: &str) {
        self.yours_changed(|yours| yours.retain(|e| e.key != key));
    }

    /// The folder is read again when the presets open.
    pub(super) fn presets_opened(&self, from: Screen) {
        if !super::shows_presets(from) {
            self.reload_yours();
            self.online_opened();
        }
    }

    pub(super) fn presets_closed(&self, to: Screen) {
        if !super::shows_presets(to) {
            self.online_left();
        }
    }

    /// The looks or the draft changed: what is on the keyboard and what is in My looks follows.
    fn presets_changed(&self) {
        let screen = self.state.borrow().screen;
        if screen == Screen::Presets {
            // The wall is the same: only its cards say it.
            self.sync_wall_cards();
            self.check_card_menu();
        } else if super::shows_presets(screen) {
            self.sync_presets_ui();
        }
    }

    /// Writes what every screen shows of the presets.
    pub(crate) fn sync_presets_ui(&self) {
        let screen = self.state.borrow().screen;
        match screen {
            Screen::Presets => self.sync_page(),
            Screen::Preset => {
                self.follow_try();
                self.sync_detail();
                self.refresh_stage();
            }
            // Choose keys holds the preset it began with: nothing to write there either.
            _ => {}
        }
        self.check_card_menu();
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
            self.follow_try();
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
            self.use_and_say(&entry, &preset);
        }
    }

    pub(super) fn use_and_say(&self, entry: &Entry, preset: &Preset) {
        self.use_preset(use_key(&entry.key), preset);
        if !roles::lies_over(&preset.layers) {
            self.with_session(|s| s.say_when_on_keyboard(&preset.name));
        }
    }

    /// "Use" of a preset without a base: alone it would leave the keyboard dark, so its layers go on the look that is
    /// there, each where its role belongs. An edit like any other: "Undo changes" takes it back.
    pub(super) fn lay_over(&self, placed: &Preset) {
        let Some(before) = self.layers_before() else {
            return self.show_error("Your look is still loading. Try again in a moment.");
        };
        if placed.layers.iter().all(|l| before.layers.contains(l)) {
            let text = format!("{} is on {} already", placed.name, self.look_name());
            return self.toast(&text);
        }
        if self.with_draft(|d| d.lay_over(&placed.layers)) != Some(true) {
            return self.show_error("A look has at most 16 layers. Remove one to add another.");
        }
        let text = format!("{} lies on {} now", placed.name, self.look_name());
        self.layers_edited();
        self.toast_undo_edit(&text, move |app| app.undo_layers(&before));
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
        self.go(Screen::Customise);
        self.toast(&format!("{} added as a layer", preset.name));
    }
}
