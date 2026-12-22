//! Looks (`docs/DESIGN.md` 5.1, 5.2, 5.9): what a screen can do with them and read about them (`ui/README.md`,
//! "Looks"), the menu of a look and its dialogs, and the My looks screen.

use std::{io, path::Path, rc::Rc};

use led_core::{
    EffectKind, Layer, ProfileId, Rgb, device::DeviceStatus, effect::MAX_NAME_CHARS, ipc::Request,
    preset::Preset, profile::PROFILE_JSON_LIMIT, profile_file::ProfileFile,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App, Tag,
    anim::{ROW_SIZE, known_layers, with_layout},
    area::{Area, on},
    covers::{Art, CoverSpec},
    presets::on_keyboard,
    session::Seen,
    sync_model,
};
use crate::{
    CoverGroup, Icons, LookCard, LookDialog, LooksUi, MainWindow, MenuRow, Model, PresetsModel,
    ProfileRow, Prompt, Screen,
    draft::Draft,
    draw::{Crop, Framing},
    host::export_file_name,
    layer_view,
    look::{OnKeyboard, Session},
    thumbs,
};

/// The area `looks`: `ui/looks`.
pub(crate) struct Looks;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct LooksState {
    /// The look "Save as a preset" is about, on the My looks screen.
    pub selected: Option<ProfileId>,
    pub(super) seen: Seen,
    cards: Rc<VecModel<LookCard>>,
    /// The look the open dialog is about.
    asked: Option<ProfileId>,
    /// A look just added, to bring into view once it is in the list.
    added: Option<ProfileId>,
}

/// A card of "My looks".
#[derive(Debug, Clone, PartialEq)]
pub struct LookRow {
    pub id: ProfileId,
    pub name: String,
    /// With the unsaved changes; empty while the look is being read.
    pub layers: Vec<Layer>,
    /// From left to right, for the card until the layers are read.
    pub colors: Vec<Rgb>,
    pub on_keyboard: bool,
    pub not_saved: bool,
}

/// What is on the keyboard, as the head of Lighting tells it apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookState {
    Saved,
    Edited,
    /// A preset that is not in My looks. `key` as given to [`App::use_preset`]; empty for the daemon's first look.
    Preset {
        key: String,
    },
}

/// What keeps the lighting off the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    NoKeyboard,
    /// The vendor SDK of the keyboard is not installed.
    NoDriver {
        provider: String,
    },
    /// The keyboard failed, in the daemon's words.
    Device(String),
}

/// The head of Lighting (5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// For Rename, Duplicate, Export and Delete; `None` until the daemon has answered, or made a preset's look.
    pub id: Option<ProfileId>,
    pub name: String,
    pub state: LookState,
    /// "Pick a look": nothing was chosen yet.
    pub first_run: bool,
    pub trouble: Option<Trouble>,
}

/// What the menu of a look can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LookAction {
    Keep,
    /// The page of the preset in use.
    About,
    Rename,
    Duplicate,
    SaveAsPreset,
    Export,
    Delete,
}

const OF_A_LOOK: &[LookAction] = &[
    LookAction::Rename,
    LookAction::Duplicate,
    LookAction::SaveAsPreset,
    LookAction::Export,
    LookAction::Delete,
];
const OF_A_PRESET: &[LookAction] = &[LookAction::Keep, LookAction::About];
/// The daemon's first look, and a preset that was deleted since, have no page.
const WITHOUT_A_PAGE: &[LookAction] = &[LookAction::Keep];

fn actions_of(state: &LookState, has_page: bool) -> &'static [LookAction] {
    match state {
        LookState::Preset { .. } if has_page => OF_A_PRESET,
        LookState::Preset { .. } => WITHOUT_A_PAGE,
        LookState::Saved | LookState::Edited => OF_A_LOOK,
    }
}

impl Area for Looks {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_prompt_primary_clicked, |a| a
            .prompt_primary());
        on!(app, model, on_prompt_cancelled, |a| a.prompt_cancelled());

        let ui = window.global::<LooksUi<'_>>();
        ui.set_cards(ModelRc::from(app.state.borrow().looks.cards.clone()));
        ui.set_covers(app.cover_pictures(CoverGroup::Looks));
        ui.set_rows(ModelRc::new(VecModel::from(app.menu_rows(OF_A_LOOK))));
        on!(app, ui, on_opened, |a, i| a.open_card(i));
        on!(app, ui, on_used, |a, i| a.use_card(i));
        on!(app, ui, on_picked, |a, i, row| a.card_menu_picked(i, row));
        on!(app, ui, on_new_look, |a| a.ask_new_look());
        on!(app, ui, on_import, |a| a.import_look());
        on!(app, ui, on_refused_closed, |a| a.set_refused(""));
        on!(app, ui, on_see_presets, |a| a.go(Screen::Presets));
        on!(app, ui, on_name_edited, |a, name| a.check_name(&name));
        on!(app, ui, on_dialog_accepted, |a| a.dialog_accepted());
        on!(app, ui, on_dialog_cancelled, |a| a.close_dialog());
    }

    fn opened(&self, app: &App, _: Screen) {
        app.set_refused("");
        app.sync_cards();
    }

    fn draft_changed(&self, app: &App, _: bool) {
        app.sync_cards();
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_profiles_ui();
        app.sync_cards();
    }

    fn layout_changed(&self, app: &App) {
        app.sync_profiles_ui();
    }
}

/// The cards' pictures; their layers, or the colours of a look that is still being read.
pub(super) fn look_covers(
    looks: &[LookRow],
    framing: impl Fn(usize, &LookRow) -> Framing,
) -> Vec<CoverSpec> {
    let cover = |(i, look): (usize, &LookRow)| CoverSpec {
        layout: None,
        art: if look.layers.is_empty() {
            Art::Strip(look.colors.clone())
        } else {
            Art::Layers(look.layers.clone())
        },
        framing: framing(i, look),
    };
    looks.iter().enumerate().map(cover).collect()
}

/// One colour all over says nothing at the size of a keyboard: those come closer, each from another side.
fn large_framing(i: usize, look: &LookRow) -> Framing {
    let even = |l: &Layer| {
        matches!(
            l.effect.kind(),
            EffectKind::Static | EffectKind::Breathing | EffectKind::Spectrum | EffectKind::Fade
        )
    };
    if look.layers.is_empty() || !look.layers.iter().all(even) {
        return Framing::Full;
    }
    Framing::CloseUp([Crop::Letters, Crop::TopLeft, Crop::BottomRight][i % 3])
}

/// The line under the name of a large card.
fn card_line(look: &LookRow) -> String {
    match (look.on_keyboard, look.not_saved, look.layers.as_slice()) {
        (true, true, _) => "On your keyboard, not saved".to_owned(),
        (true, false, _) => "On your keyboard".to_owned(),
        (false, true, _) => "Changes not saved".to_owned(),
        (false, false, []) => String::new(),
        (false, false, [layer]) => layer_view::title(layer),
        (false, false, layers) => format!("{} layers", layers.len()),
    }
}

/// `base`, or `base 2`, `base 3` ... when a profile of that name exists (compared without case).
pub(super) fn unique_name(existing: &[&str], base: &str) -> String {
    let taken = |name: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(name));
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|name| !taken(name))
        .expect("an unbounded range ends at a free name")
}

/// "<name> copy", cut so the daemon takes it.
fn copy_name(name: &str) -> String {
    const COPY: &str = " copy";
    let kept: String = name.chars().take(MAX_NAME_CHARS - COPY.len()).collect();
    format!("{}{COPY}", kept.trim_end())
}

/// What the screens do with looks. Each call takes effect at once; the areas hear of it in `draft_changed` and
/// `profiles_changed`.
impl App {
    /// Puts a look on the keyboard, with its unsaved changes.
    pub fn use_look(&self, id: &ProfileId) {
        self.with_session(|s| s.use_look(id));
    }

    /// Puts a preset on the keyboard, its keys placed on the keyboard shown. `key` names it in its list.
    pub fn use_preset(&self, key: &str, preset: &Preset) {
        let placed = on_keyboard(preset, self.state.borrow().layout.as_ref());
        self.with_session(|s| s.use_preset(key, &placed));
    }

    /// "Save to My looks".
    pub fn keep_preset(&self) {
        self.with_session(Session::keep);
    }

    /// Ctrl+S: saves the look, or keeps the preset in use.
    pub fn save_profile(&self) {
        self.with_session(Session::save);
    }

    /// "Undo changes"; its toast brings them back.
    pub fn revert_profile(&self) {
        self.with_session(Session::undo_changes);
    }

    /// A new look of one warm colour, on the keyboard.
    pub fn new_look(&self, name: &str) {
        self.with_session(|s| s.new_look(name));
    }

    pub fn rename_look(&self, id: &ProfileId, name: &str) {
        self.with_session(|s| s.rename(id, name));
    }

    /// A copy of the look as it is shown, unsaved changes included. It does not go on the keyboard.
    pub fn duplicate_look(&self, id: &ProfileId) {
        self.flush_edit();
        let Some(look) = self.state.borrow().session.look(id).cloned() else {
            return;
        };
        let mut file = ProfileFile::from_profile(&look);
        file.name = copy_name(&look.name);
        match file.to_json() {
            Ok(json) => self.send(Request::ImportProfile { json }, Tag::Duplicate),
            Err(e) => self.show_error(&format!("Couldn't duplicate {}: {e}", look.name)),
        }
    }

    // ---- The menu of a look and its dialogs, over every screen ----

    /// The title menu of the look on the keyboard; empty until the daemon has told it.
    pub fn look_menu_rows(&self) -> Vec<MenuRow> {
        let head = self.look_head();
        if head.name.is_empty() {
            return Vec::new();
        }
        self.menu_rows(self.look_actions(&head))
    }

    fn look_actions(&self, head: &Head) -> &'static [LookAction] {
        let has_page = match &head.state {
            LookState::Preset { key } => self.has_preset(key),
            _ => false,
        };
        actions_of(&head.state, has_page)
    }

    /// The row of [`App::look_menu_rows`] that was clicked.
    pub fn look_menu_picked(&self, i: i32) {
        let head = self.look_head();
        let action = usize::try_from(i)
            .ok()
            .and_then(|i| self.look_actions(&head).get(i));
        match (action, &head.state) {
            (Some(LookAction::About), LookState::Preset { key }) => {
                self.open_preset(key);
            }
            (Some(action), _) => self.look_action(*action, head.id.as_ref()),
            (None, _) => {}
        }
    }

    fn menu_rows(&self, actions: &[LookAction]) -> Vec<MenuRow> {
        let Some(window) = self.window.upgrade() else {
            return Vec::new();
        };
        let icons = window.global::<Icons<'_>>();
        let row = |action: &LookAction| {
            let (text, icon) = match action {
                LookAction::Keep => ("Save to My looks", icons.get_bookmark()),
                LookAction::About => ("About this preset", icons.get_info()),
                LookAction::Rename => ("Rename", icons.get_edit()),
                LookAction::Duplicate => ("Duplicate", icons.get_copy()),
                LookAction::SaveAsPreset => ("Save as a preset", icons.get_presets()),
                LookAction::Export => ("Export", icons.get_upload()),
                LookAction::Delete => ("Delete", icons.get_trash()),
            };
            MenuRow {
                text: text.into(),
                icon,
                sub: match action {
                    LookAction::SaveAsPreset => "To share it or start new looks from it",
                    _ => "",
                }
                .into(),
                gap: *action == LookAction::Delete,
                ..MenuRow::default()
            }
        };
        actions.iter().map(row).collect()
    }

    fn look_action(&self, action: LookAction, id: Option<&ProfileId>) {
        if action == LookAction::Keep {
            return self.keep_preset();
        }
        let Some(id) = id else { return };
        match action {
            LookAction::Keep | LookAction::About => {}
            LookAction::Rename => self.ask_rename_look(id),
            LookAction::Duplicate => self.duplicate_look(id),
            LookAction::SaveAsPreset => {
                // The dialog of the presets area reads it while it opens.
                self.state.borrow_mut().looks.selected = Some(id.clone());
                if let Some(window) = self.window.upgrade() {
                    window.global::<PresetsModel<'_>>().invoke_open_save(0);
                }
                self.state.borrow_mut().looks.selected = None;
            }
            LookAction::Export => self.export_look(id),
            LookAction::Delete => self.ask_delete_look(id),
        }
    }

    fn name_of(&self, id: &ProfileId) -> Option<String> {
        let s = self.state.borrow();
        let look = s.session.looks().into_iter().find(|p| &p.id == id);
        look.map(|p| p.name.clone())
    }

    pub fn ask_rename_look(&self, id: &ProfileId) {
        if let Some(name) = self.name_of(id) {
            self.open_dialog(LookDialog::Rename, Some(id), "Rename look", "", &name);
        }
    }

    /// Asks for a name; the look starts as one warm colour and Customise opens.
    pub fn ask_new_look(&self) {
        let name = {
            let s = self.state.borrow();
            let looks = s.session.looks();
            let names: Vec<&str> = looks.iter().map(|p| p.name.as_str()).collect();
            unique_name(&names, "My look")
        };
        self.open_dialog(
            LookDialog::Create,
            None,
            "New look",
            "Starts as one warm colour.",
            &name,
        );
    }

    /// Asks first; the toast after it undoes.
    pub fn ask_delete_look(&self, id: &ProfileId) {
        let Some(name) = self.name_of(id) else {
            return;
        };
        let (on_keyboard, last) = {
            let s = self.state.borrow();
            (s.active.as_ref() == Some(id), s.session.looks().len() == 1)
        };
        let text = match (on_keyboard, last) {
            (true, true) => "It is on your keyboard now. A warm white light takes over.",
            (true, false) => "It is on your keyboard now. The next look takes over.",
            (false, _) => "You can undo this right after.",
        };
        self.open_dialog(
            LookDialog::Delete,
            Some(id),
            &format!("Delete {name}?"),
            text,
            "",
        );
    }

    fn open_dialog(
        &self,
        dialog: LookDialog,
        id: Option<&ProfileId>,
        title: &str,
        text: &str,
        name: &str,
    ) {
        self.state.borrow_mut().looks.asked = id.cloned();
        self.with_looks(|ui| {
            ui.set_dialog_title(title.into());
            ui.set_dialog_text(text.into());
            ui.set_name(name.into());
        });
        self.check_name(name);
        self.with_looks(|ui| ui.set_dialog(dialog));
    }

    fn check_name(&self, name: &str) {
        let error = name_error(name);
        self.with_looks(|ui| {
            ui.set_name_fits(!name.trim().is_empty() && error.is_empty());
            ui.set_name_error(error.as_str().into());
        });
    }

    fn close_dialog(&self) {
        self.state.borrow_mut().looks.asked = None;
        self.with_looks(|ui| ui.set_dialog(LookDialog::None));
    }

    fn dialog_accepted(&self) {
        let Some((dialog, name)) = self.with_looks(|ui| (ui.get_dialog(), ui.get_name())) else {
            return;
        };
        let id = self.state.borrow().looks.asked.clone();
        self.close_dialog();
        match (dialog, id) {
            (LookDialog::Rename, Some(id)) => self.rename_look(&id, &name),
            (LookDialog::Delete, Some(id)) => self.with_session(|s| s.delete(&id)),
            (LookDialog::Create, _) => {
                self.new_look(&name);
                self.go(Screen::Customise);
            }
            _ => {}
        }
    }

    /// Asks for a file and adds it to My looks. The page says what is wrong with one that is not a look.
    pub fn import_look(&self) {
        let Some(path) = self.host.pick_open() else {
            return;
        };
        let name = file_name(&path);
        match read_profile_json(&path) {
            Ok(json) if ProfileFile::from_json(&json).is_ok() => {
                self.set_refused("");
                self.send(Request::ImportProfile { json }, Tag::Import);
            }
            Ok(_) => self.set_refused(&format!(
                "\u{201c}{name}\u{201d} is not a look. It may be damaged, or made by another app."
            )),
            Err(e) => {
                log::warn!("cannot read {}: {e}", path.display());
                self.set_refused(&format!("Couldn't read \u{201c}{name}\u{201d}: {e}"));
            }
        }
    }

    /// Asks where to, and writes the look as it is shown, unsaved changes included.
    pub fn export_look(&self, id: &ProfileId) {
        self.flush_edit();
        let Some(look) = self.state.borrow().session.look(id).cloned() else {
            return;
        };
        let Some(path) = self.host.pick_save(&export_file_name(&look.name)) else {
            return;
        };
        let written = ProfileFile::from_profile(&look)
            .to_json()
            .map_err(io::Error::other)
            .and_then(|json| std::fs::write(&path, json));
        match written {
            Ok(()) => self.toast(&format!("Exported to {}", file_name(&path))),
            Err(e) => self.show_error(&format!("Couldn't write {}: {e}", file_name(&path))),
        }
    }

    /// The cards of "My looks", in the daemon's order (by name).
    pub fn my_looks(&self) -> Vec<LookRow> {
        let s = self.state.borrow();
        s.session
            .looks()
            .into_iter()
            .map(|p| {
                let on_keyboard = s.active.as_ref() == Some(&p.id);
                // The draft is ahead of the session while an edit waits for its tick.
                let draft = s.draft.as_ref().filter(|_| on_keyboard);
                let shown = draft.map(Draft::profile).or_else(|| s.session.look(&p.id));
                LookRow {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    layers: shown.map(|p| p.layers.clone()).unwrap_or_default(),
                    colors: p.colors.clone(),
                    on_keyboard,
                    not_saved: draft.map_or_else(|| s.session.not_saved(&p.id), Draft::is_dirty),
                }
            })
            .collect()
    }

    pub fn look_head(&self) -> Head {
        let s = self.state.borrow();
        let edited = s
            .draft
            .as_ref()
            .map_or_else(|| s.session.edited(), Draft::is_dirty);
        let (id, state) = match s.session.on_keyboard() {
            OnKeyboard::Preset { key, id, .. } => (
                id,
                LookState::Preset {
                    key: key.to_owned(),
                },
            ),
            OnKeyboard::Look(id) if edited => (Some(id), LookState::Edited),
            OnKeyboard::Look(id) => (Some(id), LookState::Saved),
            OnKeyboard::Nothing => (None, LookState::Saved),
        };
        let device = s
            .selected
            .as_ref()
            .and_then(|id| s.devices.iter().find(|d| &d.id == id));
        let trouble = match device.map(|d| (d, &d.status)) {
            None | Some((_, DeviceStatus::Disconnected)) => Some(Trouble::NoKeyboard),
            Some((d, DeviceStatus::SdkMissing)) => Some(Trouble::NoDriver {
                provider: d.provider.clone(),
            }),
            Some((_, DeviceStatus::Error(why))) => Some(Trouble::Device(why.clone())),
            Some(_) => None,
        };
        Head {
            id: id.cloned(),
            name: s.session.name().unwrap_or_default().to_owned(),
            state,
            first_run: s.session.first_run(),
            trouble,
        }
    }

    pub(crate) fn pick_profile(&self, id: &str) {
        if let Ok(id) = ProfileId::new(id) {
            self.use_look(&id);
        }
    }

    pub(crate) fn manage_profiles(&self) {
        self.go(Screen::Looks);
    }

    /// The daemon made the look of an import or a duplicate: the My looks screen brings it into view.
    pub(crate) fn look_added(&self, id: ProfileId, name: &str) {
        self.state.borrow_mut().looks.added = Some(id);
        self.sync_cards();
        self.toast(&format!("Added {name} to My looks"));
    }

    // ---- The My looks screen ----

    fn with_looks<R>(&self, f: impl FnOnce(&LooksUi<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        let ui = window.global::<LooksUi<'_>>();
        Some(f(&ui))
    }

    /// Writes the cards. Off screen it waits until the screen opens.
    fn sync_cards(&self) {
        if self.state.borrow().screen != Screen::Looks {
            return;
        }
        let looks = self.my_looks();
        let cards = looks
            .iter()
            .map(|look| LookCard {
                name: look.name.as_str().into(),
                line: card_line(look).into(),
                on_keyboard: look.on_keyboard,
            })
            .collect();
        let (added, loading) = {
            let mut s = self.state.borrow_mut();
            sync_model(&s.looks.cards, cards);
            let added = s.looks.added.as_ref();
            let at = added.and_then(|id| looks.iter().position(|l| &l.id == id));
            if at.is_some() {
                s.looks.added = None;
            }
            (at, s.session.name().is_none())
        };
        self.set_covers(CoverGroup::Looks, look_covers(&looks, large_framing));
        self.with_looks(|ui| {
            ui.set_loading(loading);
            ui.set_stop(ui.get_stop().clamp(0, (looks.len() as i32 - 1).max(0)));
            if let Some(i) = added {
                ui.set_called(i as i32);
            }
        });
    }

    fn set_refused(&self, why: &str) {
        self.with_looks(|ui| ui.set_refused(why.into()));
    }

    fn card(&self, i: i32) -> Option<LookRow> {
        let i = usize::try_from(i).ok()?;
        self.my_looks().into_iter().nth(i)
    }

    /// A click on the picture: the look goes on the keyboard; the one that is there opens.
    fn open_card(&self, i: i32) {
        match self.card(i) {
            Some(look) if look.on_keyboard => self.go(Screen::Lighting),
            Some(look) => self.use_look(&look.id),
            None => {}
        }
    }

    /// "Use", or "Customise" on the look on the keyboard.
    fn use_card(&self, i: i32) {
        match self.card(i) {
            Some(look) if look.on_keyboard => self.go(Screen::Customise),
            Some(look) => self.use_look(&look.id),
            None => {}
        }
    }

    fn card_menu_picked(&self, i: i32, row: i32) {
        let action = usize::try_from(row).ok().and_then(|r| OF_A_LOOK.get(r));
        if let (Some(look), Some(action)) = (self.card(i), action) {
            self.look_action(*action, Some(&look.id));
        }
    }

    /// The name and the list in the menu of the screens from before v3.
    pub(crate) fn sync_profiles_ui(&self) {
        let (rows, name) = {
            let s = self.state.borrow();
            let rows: Vec<ProfileRow> = s
                .profiles
                .iter()
                .map(|p| ProfileRow {
                    id: p.id.as_str().into(),
                    name: p.name.as_str().into(),
                    thumb: with_layout(s.layout.as_ref(), |layout| {
                        let colors = match known_layers(&s, &p.id) {
                            Some(layers) => thumbs::still(layout, layers),
                            None => thumbs::strip(layout, &p.colors),
                        };
                        thumbs::draw(layout, &colors, ROW_SIZE.0, ROW_SIZE.1)
                    }),
                    active: s.active.as_ref() == Some(&p.id),
                    selected: false,
                })
                .collect();
            (rows, s.session.name().map(str::to_owned))
        };
        sync_model(&self.profiles_model, rows);
        if let Some(name) = name {
            self.with_model(|m| m.set_profile_name(name.as_str().into()));
        }
    }

    // ---- The confirm dialog ----

    pub(crate) fn open_prompt(
        &self,
        prompt: Prompt,
        title: &str,
        body: &str,
        primary: &str,
        secondary: &str,
        danger: bool,
    ) {
        self.with_model(|m| {
            m.set_prompt_title(SharedString::from(title));
            m.set_prompt_body(SharedString::from(body));
            m.set_prompt_primary(SharedString::from(primary));
            m.set_prompt_secondary(SharedString::from(secondary));
            m.set_prompt_danger(danger);
            m.set_prompt(prompt);
        });
    }

    fn close_prompt(&self) -> Prompt {
        self.with_model(|m| {
            let was = m.get_prompt();
            m.set_prompt(Prompt::None);
            was
        })
        .unwrap_or(Prompt::None)
    }

    fn prompt_primary(&self) {
        if self.close_prompt() == Prompt::DeletePreset {
            self.delete_preset_confirmed();
        }
    }

    fn prompt_cancelled(&self) {
        self.close_prompt();
    }

    /// For tests: the looks the GUI shows, by name.
    #[doc(hidden)]
    pub fn profile_names(&self) -> Vec<String> {
        self.state
            .borrow()
            .profiles
            .iter()
            .map(|p| p.name.clone())
            .collect()
    }
}

/// What is wrong with the length of a name; a blank one is only not ready yet.
fn name_error(name: &str) -> String {
    if name.trim().chars().count() > MAX_NAME_CHARS {
        format!("Use at most {MAX_NAME_CHARS} characters")
    } else {
        String::new()
    }
}

/// The text of a look's file; a file over the daemon's limit is refused before it is read whole.
fn read_profile_json(path: &Path) -> io::Result<String> {
    use std::io::{Error, ErrorKind, Read};
    let too_large = || Error::new(ErrorKind::InvalidData, "it is too large to be a look");
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > PROFILE_JSON_LIMIT as u64 {
        return Err(too_large());
    }
    // A file can grow after the metadata read: bound the read too.
    let mut json = String::new();
    file.take(PROFILE_JSON_LIMIT as u64 + 1)
        .read_to_string(&mut json)?;
    if json.len() > PROFILE_JSON_LIMIT {
        return Err(too_large());
    }
    Ok(json)
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_skips_the_taken_ones() {
        assert_eq!(unique_name(&[], "New look"), "New look");
        assert_eq!(unique_name(&["Gaming"], "New look"), "New look");
        assert_eq!(unique_name(&["new look"], "New look"), "New look 2");
        assert_eq!(
            unique_name(&["New look", "New look 2"], "New look"),
            "New look 3"
        );
    }

    #[test]
    fn a_copy_name_fits_the_daemons_limit() {
        assert_eq!(copy_name("Desk"), "Desk copy");
        let long = copy_name(&"é".repeat(MAX_NAME_CHARS));
        assert_eq!(long.chars().count(), MAX_NAME_CHARS);
        assert!(long.ends_with(" copy"));
    }

    #[test]
    fn a_profile_file_over_the_limit_is_refused() {
        let dir = std::env::temp_dir().join(format!("led-setter-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("ok.json");
        std::fs::write(&ok, vec![b' '; PROFILE_JSON_LIMIT]).unwrap();
        assert_eq!(read_profile_json(&ok).unwrap().len(), PROFILE_JSON_LIMIT);
        let big = dir.join("big.json");
        std::fs::write(&big, vec![b' '; PROFILE_JSON_LIMIT + 1]).unwrap();
        let err = read_profile_json(&big).unwrap_err();
        assert_eq!(err.to_string(), "it is too large to be a look");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn look(kinds: &[EffectKind], on_keyboard: bool, not_saved: bool) -> LookRow {
        let layer = |k: &EffectKind| Layer::new(led_core::EffectSpec::default_for(*k));
        LookRow {
            id: ProfileId::new("a").unwrap(),
            name: "A".into(),
            layers: kinds.iter().map(layer).collect(),
            colors: vec![Rgb::new(1, 2, 3)],
            on_keyboard,
            not_saved,
        }
    }

    #[test]
    fn the_line_of_a_card_says_where_the_look_is_or_what_it_is_made_of() {
        use EffectKind::{Paint, Wave};
        let line = |kinds: &[EffectKind], on, not_saved| card_line(&look(kinds, on, not_saved));
        assert_eq!(line(&[Wave], true, false), "On your keyboard");
        assert_eq!(line(&[Wave], true, true), "On your keyboard, not saved");
        assert_eq!(line(&[Wave], false, true), "Changes not saved");
        assert_eq!(line(&[Paint, Wave], false, false), "2 layers");
        let one = look(&[Wave], false, false);
        assert_eq!(card_line(&one), layer_view::title(&one.layers[0]));
        assert_eq!(line(&[], false, false), "", "still being read");
    }

    #[test]
    fn only_an_even_light_is_seen_close_up() {
        use EffectKind::{Breathing, Static, Wave};
        let framing = |kinds: &[EffectKind]| large_framing(0, &look(kinds, false, false));
        assert!(matches!(framing(&[Static, Breathing]), Framing::CloseUp(_)));
        assert_eq!(framing(&[Static, Wave]), Framing::Full);
        assert_eq!(framing(&[]), Framing::Full);
        let reading = &look_covers(&[look(&[], false, false)], large_framing)[0];
        assert_eq!(reading.art, Art::Strip(vec![Rgb::new(1, 2, 3)]));
    }

    #[test]
    fn a_name_is_counted_in_characters_without_the_spaces_around_it() {
        assert_eq!(
            name_error(&format!(" {} ", "\u{5149}".repeat(MAX_NAME_CHARS))),
            ""
        );
        assert!(name_error(&"a".repeat(MAX_NAME_CHARS + 1)).contains("64"));
    }
}
