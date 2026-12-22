//! Looks (profiles): the switcher of the Lighting header, the Profiles screen, the draft's life (load, save, revert,
//! switch) and the question the GUI asks before it throws edits away.

use std::path::Path;

use led_core::{
    Profile, ProfileId,
    ipc::Request,
    profile::{PROFILE_JSON_LIMIT, ProfileList, ProfileSummary},
};
use slint::{ComponentHandle, Image, SharedString};

use super::{
    App, Tag,
    anim::{ROW_SIZE, known_layers, with_layout},
    area::{Area, on},
    sync_model,
};
use crate::{
    MainWindow, Model, ProfileRow, Prompt, Screen, draft::Draft, host::export_file_name,
    layer_view, thumbs,
};

/// The area `looks`: `ui/looks`.
pub(crate) struct Looks;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct LooksState {
    /// The look chosen in the list.
    pub selected: Option<ProfileId>,
    /// The saved profile of `selected` when it is not the active one.
    pub detail: Option<Profile>,
    /// A profile to switch to once the unsaved-changes prompt is answered, or to delete once confirmed.
    pub pending: Option<ProfileId>,
    /// "Edit lighting" on another profile: go to Lighting once it is active.
    pub edit_after_switch: bool,
    /// The profile to activate once Save (of the unsaved-changes prompt) is answered.
    pub switch_after_save: Option<ProfileId>,
}

impl Area for Looks {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_prompt_primary_clicked, |a| a
            .prompt_primary());
        on!(app, model, on_prompt_secondary_clicked, |a| a
            .prompt_secondary());
        on!(app, model, on_prompt_cancelled, |a| a.prompt_cancelled());
        on!(app, model, on_pd_thumb_resized, |a| a.sync_profiles_ui());
        on!(app, model, on_select_profile, |a, id| a.select_profile(&id));
        on!(app, model, on_new_profile, |a| a.new_profile());
        on!(app, model, on_duplicate_profile, |a| a.duplicate_profile());
        on!(app, model, on_start_rename, |a| a.start_rename());
        on!(app, model, on_commit_rename, |a, text| a
            .commit_rename(&text));
        on!(app, model, on_cancel_rename, |a| a.cancel_rename());
        on!(app, model, on_delete_profile, |a| a.ask_delete_profile());
        on!(app, model, on_import_profile, |a| a.import_profile());
        on!(app, model, on_export_profile, |a| a.export_profile());
        on!(app, model, on_activate_profile, |a| a.activate_selected());
        on!(app, model, on_edit_lighting, |a| a.edit_lighting());
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_profiles_ui();
    }

    fn layout_changed(&self, app: &App) {
        app.sync_profiles_ui();
    }
}

const NAME_MAX: usize = 64;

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

/// A profile name as the daemon takes it: 1 to 64 characters, none a control character.
fn valid_name(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.chars().count()) && !name.chars().any(char::is_control)
}

impl App {
    fn profile_name_of(&self, id: &ProfileId) -> Option<String> {
        let s = self.state.borrow();
        s.profiles
            .iter()
            .find(|p| &p.id == id)
            .map(|p| p.name.clone())
    }

    // ---- The list and the draft ----

    pub(crate) fn profiles_listed(&self, list: ProfileList) {
        let active = list.active.id.clone();
        let load = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            s.profiles = list.profiles;
            s.active = Some(active.clone());
            let known = s
                .looks
                .selected
                .as_ref()
                .is_some_and(|id| s.profiles.iter().any(|p| &p.id == id));
            if !known {
                s.looks.selected = Some(active.clone());
                s.looks.detail = None;
            }
            let have = s.draft.as_ref().is_some_and(|d| d.profile().id == active)
                || s.draft_loading.as_ref() == Some(&active);
            !have
        };
        if load {
            self.load_draft(active);
        }
        self.profiles_changed();
        self.load_detail();
    }

    /// Starts a draft from the saved profile `id`.
    fn load_draft(&self, id: ProfileId) {
        self.drop_edit_undo();
        {
            let mut s = self.state.borrow_mut();
            s.draft = None;
            s.draft_loading = Some(id.clone());
        }
        self.draft_changed(true);
        self.send(Request::GetProfile { id: id.clone() }, Tag::Draft(id));
    }

    pub(crate) fn draft_loaded(&self, id: &ProfileId, profile: Profile) {
        let device = {
            let mut s = self.state.borrow_mut();
            if s.draft_loading.as_ref() != Some(id) || s.active.as_ref() != Some(id) {
                return;
            }
            s.draft_loading = None;
            s.draft = Some(Draft::new(profile));
            s.selected.clone()
        };
        self.drop_pending_preview();
        self.pull_picker_from_layer();
        self.draft_changed(true);
        self.profiles_changed();
        if let Some(device) = device {
            self.request_frame(&device);
        }
        if std::mem::take(&mut self.state.borrow_mut().looks.edit_after_switch) {
            self.go(Screen::Lighting);
        }
    }

    /// `Event::ActiveProfile`: another profile is on the keyboards (a switch here, the tray, a delete).
    pub(crate) fn active_changed(&self, id: ProfileId) {
        let changed = {
            let mut s = self.state.borrow_mut();
            let changed = s.active.as_ref() != Some(&id);
            if changed {
                s.active = Some(id.clone());
            }
            changed
        };
        if !changed {
            return;
        }
        self.drop_pending_preview();
        self.load_draft(id.clone());
        self.profiles_changed();
        if let Some(name) = self.profile_name_of(&id) {
            self.toast(&format!("“{name}” is active"));
        }
    }

    // ---- Switching ----

    /// Asks the daemon to activate `id`; it drops the draft of the profile left.
    fn activate_profile_id(&self, id: ProfileId) {
        self.drop_pending_preview();
        self.state.borrow_mut().gate.sent();
        self.send(
            Request::SetActiveProfile { id: id.clone() },
            Tag::SetActive(id),
        );
    }

    /// The switcher or the Profiles screen asks for `id`: edits not saved are asked about first.
    pub(crate) fn pick_profile_id(&self, id: ProfileId) {
        let (active, dirty) = {
            let s = self.state.borrow();
            (
                s.active.clone(),
                s.draft.as_ref().is_some_and(Draft::is_dirty),
            )
        };
        if active.as_ref() == Some(&id) {
            return;
        }
        if !dirty {
            self.activate_profile_id(id);
            return;
        }
        let from = active
            .and_then(|a| self.profile_name_of(&a))
            .unwrap_or_default();
        let to = self.profile_name_of(&id).unwrap_or_default();
        self.state.borrow_mut().looks.pending = Some(id);
        self.open_prompt(
            Prompt::SwitchProfile,
            &format!("Save changes to “{from}”?"),
            &format!(
                "You have unsaved changes. Save them before switching to “{to}”, or discard them."
            ),
            "Save",
            "Discard",
            false,
        );
    }

    pub(crate) fn pick_profile(&self, id: &str) {
        if let Ok(id) = ProfileId::new(id) {
            self.pick_profile_id(id);
        }
    }

    pub(crate) fn manage_profiles(&self) {
        self.go(Screen::Looks);
    }

    // ---- Save and revert ----

    pub(crate) fn save_profile(&self) {
        let sent = {
            let s = self.state.borrow();
            s.draft
                .as_ref()
                .filter(|d| d.is_dirty())
                .map(|d| d.profile().clone())
        };
        let Some(profile) = sent else {
            // Nothing to write; the switch that waited for the save can go on.
            let next = self.state.borrow_mut().looks.switch_after_save.take();
            if let Some(id) = next {
                self.activate_profile_id(id);
            }
            return;
        };
        // The save ends the daemon's draft; a preview sent after it would start another.
        self.drop_pending_preview();
        self.state.borrow_mut().saving.push_back(profile.clone());
        self.send(Request::SaveProfile(profile), Tag::Save);
    }

    pub(crate) fn saved(&self) {
        self.drop_edit_undo();
        let sent = self.state.borrow_mut().saving.pop_front();
        if let Some(sent) = sent
            && let Some(draft) = self.state.borrow_mut().draft.as_mut()
            && draft.profile().id == sent.id
        {
            draft.mark_saved_as(sent);
        }
        self.draft_changed(false);
        self.profiles_changed();
        let next = self.state.borrow_mut().looks.switch_after_save.take();
        if let Some(id) = next {
            self.activate_profile_id(id);
        }
    }

    pub(crate) fn revert_profile(&self) {
        if self.state.borrow().draft.is_none() {
            return;
        }
        self.drop_pending_preview();
        self.state.borrow_mut().gate.sent();
        self.send(Request::RevertProfile, Tag::Revert);
    }

    pub(crate) fn reverted(&self, profile: Profile) {
        self.drop_edit_undo();
        let device = {
            let mut s = self.state.borrow_mut();
            s.gate.answered();
            let selected = s.draft.as_ref().and_then(Draft::selected);
            let mut draft = Draft::new(profile);
            if let Some(i) = selected {
                draft.select(i);
            }
            s.draft = Some(draft);
            s.selected.clone()
        };
        self.pull_picker_from_layer();
        self.draft_changed(true);
        self.profiles_changed();
        if let Some(device) = device {
            self.request_frame(&device);
        }
    }

    /// Tells the areas that the list of looks, or the one in use, is another one.
    fn profiles_changed(&self) {
        self.tell(|area| area.profiles_changed(self));
    }

    // ---- The Profiles screen ----

    pub(crate) fn sync_profiles_ui(&self) {
        struct Detail {
            name: String,
            active: bool,
            status: String,
            layers: String,
            thumb: Image,
            can_delete: bool,
        }
        let detail_size = self.detail_size();
        let (rows, active_name, detail) = {
            let s = self.state.borrow();
            let active = s.active.as_ref();
            // The mini keyboard of a profile: its layers when the GUI holds them, else its color strip.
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
            let active_name = s
                .draft
                .as_ref()
                .map(|d| d.profile().name.clone())
                .or_else(|| {
                    s.profiles
                        .iter()
                        .find(|p| Some(&p.id) == active)
                        .map(|p| p.name.clone())
                });
            let detail = s
                .looks
                .selected
                .as_ref()
                .and_then(|id| s.profiles.iter().find(|p| &p.id == id))
                .map(|p: &ProfileSummary| {
                    let is_active = active == Some(&p.id);
                    let saved: Option<&Profile> = if is_active {
                        s.draft.as_ref().map(Draft::saved)
                    } else {
                        s.looks.detail.as_ref().filter(|d| d.id == p.id)
                    };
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
                        layers: saved.map(layer_view::summary).unwrap_or_default(),
                        thumb: picture(p, detail_size),
                        can_delete: s.profiles.len() > 1,
                    }
                });
            (rows, active_name, detail)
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
                m.set_pd_can_delete(d.can_delete);
                m.set_pd_thumb(d.thumb.clone());
            }
        });
        // What it plays is rebuilt from the layers now held.
        self.state.borrow_mut().anim.reset();
        self.update_anim();
    }

    /// The selected profile is not the active one: its layers are asked for.
    fn load_detail(&self) {
        let id = {
            let s = self.state.borrow();
            let id = s.looks.selected.clone();
            let held = s.looks.detail.as_ref().map(|d| &d.id) == id.as_ref();
            let is_active = s.active == id;
            match id {
                Some(id) if !held && !is_active => id,
                _ => return,
            }
        };
        self.send(Request::GetProfile { id: id.clone() }, Tag::Detail(id));
    }

    pub(crate) fn detail_loaded(&self, id: &ProfileId, profile: Profile) {
        {
            let mut s = self.state.borrow_mut();
            if s.looks.selected.as_ref() != Some(id) {
                return;
            }
            s.looks.detail = Some(profile);
        }
        self.profiles_changed();
    }

    pub(crate) fn select_profile(&self, id: &str) {
        let Ok(id) = ProfileId::new(id) else { return };
        {
            let mut s = self.state.borrow_mut();
            s.looks.selected = Some(id);
            s.looks.detail = None;
        }
        self.cancel_rename();
        self.profiles_changed();
        self.load_detail();
    }

    fn selected_profile_id(&self) -> Option<ProfileId> {
        self.state.borrow().looks.selected.clone()
    }

    pub(crate) fn new_profile(&self) {
        let name = {
            let s = self.state.borrow();
            let names: Vec<&str> = s.profiles.iter().map(|p| p.name.as_str()).collect();
            unique_name(&names, "New profile")
        };
        self.send(Request::CreateProfile { name }, Tag::Create);
    }

    pub(crate) fn duplicate_profile(&self) {
        if let Some(id) = self.selected_profile_id() {
            self.send(Request::DuplicateProfile { id }, Tag::Duplicate);
        }
    }

    /// A profile the daemon made: it is selected; a new one asks for its name at once.
    pub(crate) fn profile_added(&self, profile: Profile, rename: bool) {
        let name = profile.name.clone();
        {
            let mut s = self.state.borrow_mut();
            if !s.profiles.iter().any(|p| p.id == profile.id) {
                s.profiles.push(profile.summary());
            }
            s.looks.selected = Some(profile.id.clone());
            s.looks.detail = Some(profile);
        }
        self.profiles_changed();
        if rename {
            self.with_model(|m| {
                m.set_rename_text(name.as_str().into());
                m.set_renaming(true);
            });
        } else {
            self.cancel_rename();
        }
    }

    pub(crate) fn start_rename(&self) {
        self.with_model(|m| {
            m.set_rename_text(m.get_pd_name());
            m.set_renaming(true);
        });
    }

    pub(crate) fn cancel_rename(&self) {
        self.with_model(|m| m.set_renaming(false));
    }

    pub(crate) fn commit_rename(&self, text: &str) {
        let name = text.trim();
        let Some(id) = self.selected_profile_id() else {
            return;
        };
        if !valid_name(name) {
            self.show_error("A profile name has 1 to 64 characters.");
            return;
        }
        self.cancel_rename();
        if self.profile_name_of(&id).as_deref() == Some(name) {
            return;
        }
        self.send(
            Request::RenameProfile {
                id: id.clone(),
                name: name.to_owned(),
            },
            Tag::Rename(id, name.to_owned()),
        );
    }

    pub(crate) fn renamed(&self, id: &ProfileId, name: &str) {
        {
            let mut s = self.state.borrow_mut();
            if let Some(p) = s.profiles.iter_mut().find(|p| &p.id == id) {
                p.name = name.to_owned();
            }
            if let Some(d) = s.draft.as_mut()
                && &d.profile().id == id
            {
                d.rename(name);
            }
            if let Some(d) = s.looks.detail.as_mut()
                && &d.id == id
            {
                d.name = name.to_owned();
            }
        }
        self.profiles_changed();
    }

    pub(crate) fn activate_selected(&self) {
        if let Some(id) = self.selected_profile_id() {
            self.pick_profile_id(id);
        }
    }

    /// "Edit lighting": the profile is made active when it is not, then Lighting opens.
    pub(crate) fn edit_lighting(&self) {
        let Some(id) = self.selected_profile_id() else {
            return;
        };
        if self.state.borrow().active.as_ref() == Some(&id) {
            self.go(Screen::Lighting);
        } else {
            self.state.borrow_mut().looks.edit_after_switch = true;
            self.pick_profile_id(id);
        }
    }

    pub(crate) fn ask_delete_profile(&self) {
        let Some(id) = self.selected_profile_id() else {
            return;
        };
        let name = self.profile_name_of(&id).unwrap_or_default();
        self.state.borrow_mut().looks.pending = Some(id);
        self.open_prompt(
            Prompt::DeleteProfile,
            &format!("Delete “{name}”?"),
            "The profile and its layers are removed for good. Your other profiles stay as they are.",
            "Delete",
            "",
            true,
        );
    }

    pub(crate) fn deleted(&self, id: &ProfileId) {
        {
            let mut s = self.state.borrow_mut();
            s.profiles.retain(|p| &p.id != id);
            if s.looks.selected.as_ref() == Some(id) {
                s.looks.selected = s.active.clone();
                s.looks.detail = None;
            }
        }
        self.profiles_changed();
        self.load_detail();
    }

    pub(crate) fn import_profile(&self) {
        let Some(path) = self.host.pick_open() else {
            return;
        };
        match read_profile_json(&path) {
            Ok(json) => self.send(Request::ImportProfile { json }, Tag::Import),
            Err(e) => self.show_error(&format!("Couldn't read {}: {e}", file_name(&path))),
        }
    }

    pub(crate) fn export_profile(&self) {
        let Some(id) = self.selected_profile_id() else {
            return;
        };
        let name = self.profile_name_of(&id).unwrap_or_default();
        let Some(path) = self.host.pick_save(&export_file_name(&name)) else {
            return;
        };
        self.send(Request::ExportProfile { id }, Tag::Export(path));
    }

    pub(crate) fn exported(&self, path: &Path, json: &str) {
        match std::fs::write(path, json) {
            Ok(()) => self.toast(&format!("Exported to {}", file_name(path))),
            Err(e) => self.show_error(&format!("Couldn't write {}: {e}", file_name(path))),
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

    pub(crate) fn prompt_primary(&self) {
        match self.close_prompt() {
            Prompt::DeleteProfile => {
                let id = self.state.borrow_mut().looks.pending.take();
                if let Some(id) = id {
                    self.send(Request::DeleteProfile { id: id.clone() }, Tag::Delete(id));
                }
            }
            Prompt::SwitchProfile => {
                let id = self.state.borrow_mut().looks.pending.take();
                self.state.borrow_mut().looks.switch_after_save = id;
                self.save_profile();
            }
            Prompt::ResetSettings => self.reset_settings(),
            Prompt::DeletePreset => self.delete_preset_confirmed(),
            Prompt::None => {}
        }
    }

    /// The second button: "Discard" of the unsaved-changes prompt.
    pub(crate) fn prompt_secondary(&self) {
        if self.close_prompt() == Prompt::SwitchProfile {
            let id = self.state.borrow_mut().looks.pending.take();
            if let Some(id) = id {
                self.activate_profile_id(id);
            }
        }
    }

    pub(crate) fn prompt_cancelled(&self) {
        self.close_prompt();
        let mut s = self.state.borrow_mut();
        s.looks.pending = None;
        s.looks.edit_after_switch = false;
    }

    /// For tests: the profile list the GUI shows, by name.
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
        assert_eq!(unique_name(&[], "New profile"), "New profile");
        assert_eq!(unique_name(&["Gaming"], "New profile"), "New profile");
        assert_eq!(
            unique_name(&["new profile"], "New profile"),
            "New profile 2"
        );
        assert_eq!(
            unique_name(&["New profile", "New profile 2"], "New profile"),
            "New profile 3"
        );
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

    #[test]
    fn names_follow_the_daemons_rule() {
        assert!(valid_name("Gaming"));
        assert!(valid_name(&"é".repeat(64)));
        assert!(!valid_name(""));
        assert!(!valid_name(&"a".repeat(65)));
        assert!(!valid_name("a\tb"));
    }
}
