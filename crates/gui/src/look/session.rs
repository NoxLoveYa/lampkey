//! The state of the looks and the preset in use. Events go in (`connected`, `reply`, `event`, user actions, `tick`),
//! and every call returns what to do: [`Out`].
//!
//! Replies come in the order of the requests; events may come at any time, so an event only asks for the list again.
//! `epoch` counts the choices made here: a list asked before the latest choice does not say what is on the keyboard.

mod cards;
mod edits;
mod manage;
mod messages;
#[cfg(test)]
mod tests;
mod trying;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    time::Instant,
};

use led_core::{
    Profile, ProfileId,
    device::{Event, Topic},
    ipc::{Request, Response},
    profile::{ProfileList, ProfileSummary},
};

pub use messages::{Notice, Out, Tag};

use self::{
    cards::{Before, Making},
    manage::Deleted,
};
use super::{
    drafts::{Drafts, Unsaved},
    in_use::{InUse, Made},
    same_light,
};

/// The id of a profile that the daemon has not made yet.
pub const NEW_ID: &str = "new";

/// What the keyboard shows, as the screens name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnKeyboard<'a> {
    /// The daemon has not answered yet.
    Nothing,
    Look(&'a ProfileId),
    /// A preset that is not in My looks. No `id` while the daemon still makes its profile.
    Preset {
        key: &'a str,
        name: &'a str,
        id: Option<&'a ProfileId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Current {
    Unknown,
    Look(ProfileId),
    Making(u64),
}

pub struct Session {
    store: Drafts,
    in_use: InUse,
    online: bool,
    /// "Show changes on the keyboard".
    live: bool,
    /// A list arrived on this connection.
    listed: bool,
    list: Vec<ProfileSummary>,
    /// The daemon could not read every look: one missing from its list may still be there.
    partial: bool,
    /// The look the daemon last said it shows.
    active_seen: Option<ProfileId>,
    /// The saved profiles, as last read.
    saved: HashMap<ProfileId, Profile>,
    drafts: BTreeMap<ProfileId, Unsaved>,
    current: Current,
    epoch: u64,
    /// The epoch of the last switch the daemon answered.
    answered: u64,
    seq: u64,
    making: Vec<Making>,
    /// Asked to be deleted: gone from the list already. `None`: a left-over preset.
    deleting: HashMap<ProfileId, Option<Box<Deleted>>>,
    /// Left-over presets being read before they are deleted.
    checking: HashSet<ProfileId>,
    previews: u32,
    preview_again: bool,
    /// The light of a preset the keyboard shows for now (`trying.rs`).
    trying: Option<Profile>,
    /// The last preview was that of a preset: the daemon has it until something else is sent.
    tried: bool,
    /// Drafts to write, and when.
    due: BTreeMap<ProfileId, Instant>,
    unwritten: HashSet<ProfileId>,
    saving: HashSet<ProfileId>,
    save_again: HashSet<ProfileId>,
    /// The last profile sent to be saved, until it is answered.
    sent: HashMap<ProfileId, Profile>,
    /// Names asked for and not answered: a save must not bring the old one back.
    renaming: HashMap<ProfileId, String>,
    told_changed: HashSet<ProfileId>,
    /// To be kept in My looks while `in-use.json` could not be written: never swept.
    keeping: HashSet<ProfileId>,
    /// A switch was answered with an error: sweep once the list shows that it holds all the same.
    sweep_listed: bool,
    /// The error of the last switch, so it is said once.
    told_use: Option<String>,
    /// The name to say once the daemon has it on the keyboard.
    announce: Option<String>,
    /// What was on the keyboard before the last "Use" of a preset that changed it: where its "Undo" goes.
    before: Option<Before>,
    /// Something else was chosen since that "Use": a message from now on does not offer the way back.
    before_old: bool,
    undone: Option<Unsaved>,
    /// The edits "Undo changes" took from a profile still being made, by its number.
    undone_making: Option<(u64, Profile)>,
    kept: Option<Made>,
    deleted: Option<Box<Deleted>>,
    out: Vec<Out>,
    changed: bool,
}

impl Session {
    /// `data_dir`: where `drafts/` and `in-use.json` live (the folder of `settings.json`).
    pub fn new(data_dir: &Path) -> Self {
        let mut store = Drafts::new(data_dir);
        let (drafts, broken) = store.load();
        let mut out = Vec::new();
        if !broken.is_empty() {
            out.push(Out::Notice(Notice::DraftUnreadable { files: broken }));
        }
        Self {
            store,
            in_use: InUse::load(data_dir),
            online: false,
            live: true,
            listed: false,
            list: Vec::new(),
            partial: false,
            active_seen: None,
            saved: HashMap::new(),
            drafts: drafts.into_iter().map(|d| (d.base.id.clone(), d)).collect(),
            current: Current::Unknown,
            epoch: 0,
            answered: 0,
            seq: 0,
            making: Vec::new(),
            deleting: HashMap::new(),
            checking: HashSet::new(),
            previews: 0,
            preview_again: false,
            trying: None,
            tried: false,
            due: BTreeMap::new(),
            unwritten: HashSet::new(),
            saving: HashSet::new(),
            save_again: HashSet::new(),
            sent: HashMap::new(),
            renaming: HashMap::new(),
            told_changed: HashSet::new(),
            keeping: HashSet::new(),
            sweep_listed: false,
            told_use: None,
            announce: None,
            before: None,
            before_old: false,
            undone: None,
            undone_making: None,
            kept: None,
            deleted: None,
            out,
            changed: false,
        }
    }

    // ---- The connection ----

    pub fn connected(&mut self) -> Vec<Out> {
        self.online = true;
        self.listed = false;
        // A new connection has no preview.
        self.trying = None;
        self.tried = false;
        self.send(Request::Subscribe(Topic::Profiles), Tag::Subscribe);
        self.ask_list(true);
        self.done()
    }

    pub fn event(&mut self, event: &Event) -> Vec<Out> {
        match event {
            Event::ActiveProfile(_) => self.ask_list(false),
            Event::ProfilesChanged => self.ask_list(true),
            _ => {}
        }
        self.done()
    }

    pub fn reply(&mut self, tag: Tag, response: Response) -> Vec<Out> {
        match (tag, response) {
            (Tag::List { epoch, refresh }, Response::Profiles(list)) => {
                self.listed_now(list, epoch, refresh)
            }
            (Tag::Get(id), Response::Profile(profile)) => self.got(&id, profile),
            (Tag::Use { epoch }, response) => self.used(epoch, response),
            (Tag::Preview(id), response) => self.previewed(id, response),
            (Tag::Refused { id, why }, Response::Profiles(list)) => {
                self.refusal_checked(&id, why, &list)
            }
            (Tag::Make(seq), response) => self.made(seq, response),
            (Tag::SaveCheck(id), response) => self.save_checked(id, response),
            (Tag::Save(sent), response) => self.save_answered(*sent, response),
            (Tag::SweepCheck(id), response) => self.sweep_checked(id, response),
            (Tag::Sweep(id), response) => self.swept(id, response),
            (Tag::Delete(id), response) => self.delete_answered(id, response),
            (Tag::Rename(id, name), response) => self.rename_answered(id, name, response),
            // A profile that is gone by now: the list that follows says so.
            (Tag::Get(_), Response::Error(why)) => log::debug!("{why}"),
            (Tag::Refused { .. }, Response::Error(why)) => log::debug!("{why}"),
            (_, Response::Error(why)) => self.say(Notice::Failed(why)),
            _ => {}
        }
        self.done()
    }

    // ---- What the screens read ----

    /// False until every profile has been read once on this connection.
    pub fn ready(&self) -> bool {
        self.listed && self.list.iter().all(|p| self.saved.contains_key(&p.id))
    }

    /// My looks, by name.
    pub fn looks(&self) -> Vec<&ProfileSummary> {
        self.list
            .iter()
            .filter(|p| self.in_use.get(&p.id).is_none())
            .collect()
    }

    pub fn on_keyboard(&self) -> OnKeyboard<'_> {
        match &self.current {
            Current::Unknown => OnKeyboard::Nothing,
            Current::Look(id) => match self.in_use.get(id) {
                Some(made) => OnKeyboard::Preset {
                    key: &made.key,
                    name: &made.name,
                    id: Some(id),
                },
                None => OnKeyboard::Look(id),
            },
            Current::Making(seq) => match self.making_of(*seq).and_then(Making::preset) {
                Some((key, name)) => OnKeyboard::Preset {
                    key,
                    name,
                    id: None,
                },
                None => OnKeyboard::Nothing,
            },
        }
    }

    /// The name in the head: the preset's while it is in use.
    pub fn name(&self) -> Option<&str> {
        match self.on_keyboard() {
            OnKeyboard::Preset { name, .. } => Some(name),
            _ => self.shown().map(|p| p.name.as_str()),
        }
    }

    /// What the stage draws: the look on the keyboard with its unsaved changes.
    pub fn shown(&self) -> Option<&Profile> {
        match &self.current {
            Current::Unknown => None,
            Current::Look(id) => self.look(id),
            Current::Making(seq) => self.making_of(*seq).map(Making::shown),
        }
    }

    /// The saved form of what is on the keyboard, and the same with its unsaved changes: what an editor starts from.
    pub fn editing(&self) -> Option<(&Profile, &Profile)> {
        match &self.current {
            Current::Unknown => None,
            Current::Look(id) => Some((self.saved.get(id)?, self.look(id)?)),
            Current::Making(seq) => self.making_of(*seq).map(|m| (&m.content, m.shown())),
        }
    }

    /// The saved form of a profile, once it was read.
    pub fn saved(&self, id: &ProfileId) -> Option<&Profile> {
        self.saved.get(id)
    }

    /// A look with its unsaved changes, for its card.
    pub fn look(&self, id: &ProfileId) -> Option<&Profile> {
        match self.drafts.get(id) {
            Some(draft) => Some(&draft.edited),
            None => self.saved.get(id),
        }
    }

    pub fn not_saved(&self, id: &ProfileId) -> bool {
        self.drafts.contains_key(id)
    }

    /// The look on the keyboard has changes to save or undo.
    pub fn edited(&self) -> bool {
        match &self.current {
            Current::Unknown => false,
            Current::Look(id) => self.not_saved(id),
            Current::Making(seq) => self.making_of(*seq).is_some_and(Making::edited),
        }
    }

    /// "Pick a look": only the daemon's untouched first profile is there.
    pub fn first_run(&self) -> bool {
        matches!(self.on_keyboard(), OnKeyboard::Preset { key: "", .. }) && self.looks().is_empty()
    }

    // ---- Out ----

    fn done(&mut self) -> Vec<Out> {
        if std::mem::take(&mut self.changed) {
            self.out.push(Out::Changed);
        }
        std::mem::take(&mut self.out)
    }

    fn send(&mut self, request: Request, tag: Tag) {
        if self.online {
            self.out.push(Out::Send(request, tag));
        }
    }

    fn say(&mut self, notice: Notice) {
        self.out.push(Out::Notice(notice));
    }

    fn ask_list(&mut self, refresh: bool) {
        let epoch = self.epoch;
        self.send(Request::ListProfiles, Tag::List { epoch, refresh });
    }

    fn get(&mut self, id: ProfileId, tag: Tag) {
        self.send(Request::GetProfile { id }, tag);
    }

    // ---- What the daemon has ----

    fn listed_now(&mut self, list: ProfileList, epoch: u64, refresh: bool) {
        let first = !std::mem::replace(&mut self.listed, true);
        self.partial = list.unread || !list.skipped.is_empty();
        let mut profiles = list.profiles;
        profiles.retain(|p| !self.deleting.contains_key(&p.id));
        self.changed |= first || profiles != self.list;
        self.list = profiles;
        let ids: HashSet<ProfileId> = self.list.iter().map(|p| p.id.clone()).collect();
        self.saved.retain(|id, _| ids.contains(id));
        for id in &ids {
            if refresh || !self.saved.contains_key(id) {
                self.get(id.clone(), Tag::Get(id.clone()));
            }
        }
        // One the daemon could not read, or one on its way out, is not gone.
        let there = |id: &ProfileId| {
            ids.contains(id)
                || self.deleting.contains_key(id)
                || list.skipped.contains(id)
                || list.unread
        };
        let gone: Vec<ProfileId> = self
            .in_use
            .all()
            .iter()
            .map(|m| m.profile.id.clone())
            .filter(|id| !there(id))
            .collect();
        let lost: Vec<ProfileId> = self
            .drafts
            .keys()
            .filter(|id| !there(id))
            .cloned()
            .collect();
        for id in gone {
            // A failed write is logged, and the next list tries again.
            let _ = self.in_use.forget(&id);
        }
        for id in lost {
            self.keep_lost_draft(id);
        }
        // Another window or the tray chose: follow, unless a choice made here is newer than this list.
        if epoch == self.epoch {
            let seen = self.active_seen.replace(list.active.id.clone());
            let elsewhere = seen.is_some_and(|seen| seen != list.active.id);
            // One the daemon refused to make stays on screen until something else is chosen.
            let follow = match self.current {
                Current::Making(seq) => elsewhere && self.making_of(seq).is_some_and(|m| m.refused),
                _ => true,
            };
            let active = Current::Look(list.active.id);
            let moved = follow && self.current != active;
            if moved {
                self.drop_try();
                if matches!(self.current, Current::Look(_)) {
                    // The daemon chose another one, and dropped its preview with that.
                    self.tried = false;
                }
                self.current = active.clone();
                self.changed = true;
                self.before_old = true;
            }
            if moved || first {
                self.preview();
            }
            if self.current == active && std::mem::take(&mut self.sweep_listed) {
                self.sweep();
            }
        }
    }

    /// A saved profile was read: see what happened to it elsewhere.
    fn got(&mut self, id: &ProfileId, profile: Profile) {
        if self.deleting.contains_key(id) {
            return;
        }
        self.changed |= self.saved.get(id) != Some(&profile);
        if let Some(summary) = self.list.iter_mut().find(|p| &p.id == id) {
            *summary = profile.summary();
        }
        if self.in_use.get(id).is_some_and(|m| m.profile != profile) {
            // A failed write is logged; a profile that differs from what was made is never swept.
            let _ = self.in_use.forget(id);
        }
        self.saved.insert(id.clone(), profile.clone());
        if let Some(draft) = self.drafts.get_mut(id) {
            let renamed = draft.base.name != profile.name;
            if renamed {
                draft.base.name.clone_from(&profile.name);
                draft.edited.name.clone_from(&profile.name);
            }
            if same_light(&draft.edited, &profile) && !self.saving.contains(id) {
                self.drop_draft(id);
            } else {
                let stale = !same_light(&draft.base, &profile);
                if renamed {
                    self.write_draft(id);
                }
                if stale && self.told_changed.insert(id.clone()) {
                    self.say(Notice::ChangedElsewhere { name: profile.name });
                }
            }
        }
        self.adopt_first_profile(id);
    }
}
