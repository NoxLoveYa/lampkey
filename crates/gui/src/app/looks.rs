//! Looks (`docs/DESIGN.md` 5.1, 5.2, 5.9): what a screen can do with them and read about them (`ui/README.md`,
//! "Looks"), the My looks screen and the confirm dialog.

use std::{io, path::Path};

use led_core::{
    Layer, ProfileId,
    device::DeviceStatus,
    effect::MAX_NAME_CHARS,
    ipc::Request,
    preset::Preset,
    profile::{PROFILE_JSON_LIMIT, ProfileSummary},
    profile_file::ProfileFile,
};
use slint::{ComponentHandle, Image, SharedString};

use super::{
    App, Tag,
    anim::{ROW_SIZE, known_layers, with_layout},
    area::{Area, on},
    presets::on_keyboard,
    session::Seen,
    sync_model,
};
use crate::{
    MainWindow, Model, ProfileRow, Prompt, Screen,
    draft::Draft,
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
    /// The look chosen in the list.
    pub selected: Option<ProfileId>,
    /// The look to delete once confirmed.
    pending: Option<ProfileId>,
    pub(super) seen: Seen,
}

/// A card of "My looks".
#[derive(Debug, Clone, PartialEq)]
pub struct LookRow {
    pub id: ProfileId,
    pub name: String,
    /// With the unsaved changes; empty while the look is being read.
    pub layers: Vec<Layer>,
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

impl Area for Looks {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_prompt_primary_clicked, |a| a
            .prompt_primary());
        on!(app, model, on_prompt_cancelled, |a| a.prompt_cancelled());
        on!(app, model, on_pd_thumb_resized, |a| a.sync_profiles_ui());
        on!(app, model, on_select_profile, |a, id| a.select_profile(&id));
        on!(app, model, on_new_profile, |a| a.new_profile());
        on!(app, model, on_duplicate_profile, |a| a
            .on_selected(App::duplicate_look));
        on!(app, model, on_start_rename, |a| a.start_rename());
        on!(app, model, on_commit_rename, |a, text| a
            .commit_rename(&text));
        on!(app, model, on_cancel_rename, |a| a.cancel_rename());
        on!(app, model, on_delete_profile, |a| a
            .on_selected(App::ask_delete_look));
        on!(app, model, on_import_profile, |a| a.import_look());
        on!(app, model, on_export_profile, |a| a
            .on_selected(App::export_look));
        on!(app, model, on_activate_profile, |a| a
            .on_selected(App::use_look));
        on!(app, model, on_edit_lighting, |a| a
            .on_selected(App::customise_look));
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_profiles_ui();
    }

    fn layout_changed(&self, app: &App) {
        app.sync_profiles_ui();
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

    /// Asks first; the toast after it undoes.
    pub fn ask_delete_look(&self, id: &ProfileId) {
        let Some(name) = self.state.borrow().session.look(id).map(|p| p.name.clone()) else {
            return;
        };
        self.state.borrow_mut().looks.pending = Some(id.clone());
        self.open_prompt(
            Prompt::DeleteProfile,
            &format!("Delete \u{201c}{name}\u{201d}?"),
            "The look and its layers are removed. Your other looks stay as they are.",
            "Delete",
            "",
            true,
        );
    }

    /// Asks for a file and adds it to My looks.
    pub fn import_look(&self) {
        let Some(path) = self.host.pick_open() else {
            return;
        };
        match read_profile_json(&path) {
            Ok(json) => self.send(Request::ImportProfile { json }, Tag::Import),
            Err(e) => self.show_error(&format!("Couldn't read {}: {e}", file_name(&path))),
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

    /// The daemon made the look of an import or a duplicate: the My looks screen chooses it.
    pub(crate) fn look_added(&self, id: ProfileId, name: &str) {
        self.state.borrow_mut().looks.selected = Some(id);
        self.sync_profiles_ui();
        self.toast(&format!("Added {name} to My looks"));
    }

    // ---- The My looks screen ----

    pub(crate) fn sync_profiles_ui(&self) {
        struct Detail {
            name: String,
            active: bool,
            status: String,
            layers: String,
            thumb: Image,
        }
        let detail_size = self.detail_size();
        let (rows, active_name, detail) = {
            let s = self.state.borrow();
            let active = s.active.as_ref();
            // The mini keyboard of a look: its layers when they are read, else its color strip.
            let picture = |p: &ProfileSummary, (w, h): (u32, u32)| {
                with_layout(s.layout.as_ref(), |layout| {
                    let colors = match known_layers(&s, &p.id) {
                        Some(layers) => thumbs::still(layout, layers),
                        None => thumbs::strip(layout, &p.colors),
                    };
                    thumbs::draw(layout, &colors, w, h)
                })
            };
            let rows: Vec<ProfileRow> = s
                .profiles
                .iter()
                .map(|p| ProfileRow {
                    id: p.id.as_str().into(),
                    name: p.name.as_str().into(),
                    thumb: picture(p, ROW_SIZE),
                    active: active == Some(&p.id),
                    selected: s.looks.selected.as_ref() == Some(&p.id),
                })
                .collect();
            let detail = s
                .looks
                .selected
                .as_ref()
                .and_then(|id| s.profiles.iter().find(|p| &p.id == id))
                .map(|p| {
                    let is_active = active == Some(&p.id);
                    let device = s
                        .selected
                        .as_ref()
                        .and_then(|id| s.devices.iter().find(|d| &d.id == id))
                        .map(|d| d.name.clone());
                    Detail {
                        name: p.name.clone(),
                        active: is_active,
                        status: match (is_active, device) {
                            (true, Some(device)) => format!("Active on {device}"),
                            (true, None) => "Active".to_owned(),
                            (false, _) => "Not active".to_owned(),
                        },
                        layers: s
                            .session
                            .look(&p.id)
                            .map(layer_view::summary)
                            .unwrap_or_default(),
                        thumb: picture(p, detail_size),
                    }
                });
            (rows, s.session.name().map(str::to_owned), detail)
        };
        sync_model(&self.profiles_model, rows);
        self.with_model(|m| {
            if let Some(name) = &active_name {
                m.set_profile_name(name.as_str().into());
            }
            m.set_has_profile_selected(detail.is_some());
            if let Some(d) = &detail {
                m.set_pd_name(d.name.as_str().into());
                m.set_pd_active(d.active);
                m.set_pd_status(d.status.as_str().into());
                m.set_pd_layers(d.layers.as_str().into());
                // The last look can go too: the preset "Warm white" takes over.
                m.set_pd_can_delete(true);
                m.set_pd_thumb(d.thumb.clone());
            }
        });
        // What it plays is rebuilt from the layers now held.
        self.state.borrow_mut().anim.reset();
        self.update_anim();
    }

    fn on_selected(&self, act: impl FnOnce(&App, &ProfileId)) {
        let selected = self.state.borrow().looks.selected.clone();
        if let Some(id) = selected {
            act(self, &id);
        }
    }

    fn select_profile(&self, id: &str) {
        let Ok(id) = ProfileId::new(id) else { return };
        self.state.borrow_mut().looks.selected = Some(id);
        self.cancel_rename();
        self.sync_profiles_ui();
    }

    fn new_profile(&self) {
        let name = {
            let s = self.state.borrow();
            let names: Vec<&str> = s.profiles.iter().map(|p| p.name.as_str()).collect();
            unique_name(&names, "New look")
        };
        // The new one is chosen once it is there.
        self.state.borrow_mut().looks.selected = None;
        self.new_look(&name);
    }

    fn start_rename(&self) {
        self.with_model(|m| {
            m.set_rename_text(m.get_pd_name());
            m.set_renaming(true);
        });
    }

    fn cancel_rename(&self) {
        self.with_model(|m| m.set_renaming(false));
    }

    fn commit_rename(&self, text: &str) {
        self.cancel_rename();
        self.on_selected(|a, id| a.rename_look(id, text));
    }

    /// "Customise" on a card: the look goes on the keyboard, then Lighting opens.
    fn customise_look(&self, id: &ProfileId) {
        self.use_look(id);
        self.go(Screen::Lighting);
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
        match self.close_prompt() {
            Prompt::DeleteProfile => {
                let id = self.state.borrow_mut().looks.pending.take();
                if let Some(id) = id {
                    self.with_session(|s| s.delete(&id));
                }
            }
            Prompt::ResetSettings => self.reset_settings(),
            Prompt::DeletePreset => self.delete_preset_confirmed(),
            Prompt::None => {}
        }
    }

    fn prompt_cancelled(&self) {
        self.close_prompt();
        self.state.borrow_mut().looks.pending = None;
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

/// The text of a profile file; a file over the daemon's limit is refused before it is read whole.
fn read_profile_json(path: &Path) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind, Read};
    let too_large = || Error::new(ErrorKind::InvalidData, "File is too large to be a profile");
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
        assert_eq!(err.to_string(), "File is too large to be a profile");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
