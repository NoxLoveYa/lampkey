//! Using a card: a look, a preset, keeping a preset, and what becomes of the profiles presets left behind.

use led_core::{
    EffectSpec, Layer, Profile, ProfileId, Rgb,
    ipc::{Request, Response},
    preset::Preset,
    profile_file::ProfileFile,
};

use super::{Current, Notice, Out, Session, Tag};
use crate::look::{drafts::Unsaved, in_use::Made, same_light};

/// The colour of the daemon's first profile.
const FIRST_COLOR: Rgb = Rgb::new(0x60, 0xb6, 0xfa);

/// Why a profile made for a fork is worth a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Note {
    DeletedElsewhere,
    SavedAsNew,
}

/// A profile the daemon has been asked to make, and what to do once it has an id.
#[derive(Debug, Clone)]
pub(super) struct Making {
    pub seq: u64,
    pub content: Profile,
    /// Key and name: it becomes a preset in use, unless kept or edited first.
    pub preset: Option<(String, String)>,
    pub kept: bool,
    pub edits: Option<Profile>,
    /// For restored changes that were already older than their look.
    pub stale_base: Option<Profile>,
    /// The draft these changes come from, dropped once they are safe here.
    pub replaces: Option<ProfileId>,
    pub then_delete: Option<ProfileId>,
    pub note: Option<Note>,
}

impl Making {
    pub fn preset(&self) -> Option<(&str, &str)> {
        self.preset.as_ref().map(|(k, n)| (k.as_str(), n.as_str()))
    }

    pub fn shown(&self) -> &Profile {
        self.edits.as_ref().unwrap_or(&self.content)
    }

    pub fn edited(&self) -> bool {
        self.edits.is_some()
    }

    /// Nothing of the user's is in it.
    fn untouched(&self) -> bool {
        self.preset.is_some() && !self.kept && self.edits.is_none()
    }

    fn is(&self, key: &str, content: &Profile) -> bool {
        self.preset().is_some_and(|(k, _)| k == key) && same_light(&self.content, content)
    }

    fn request(&self) -> Request {
        // A profile always serializes; an empty text would be refused and reported.
        let json = ProfileFile::from_profile(&self.content)
            .to_json()
            .unwrap_or_default();
        Request::ImportProfile { json }
    }
}

/// A profile that is not the daemon's yet.
pub(super) fn draft_of(
    name: &str,
    layers: Vec<Layer>,
    fps: Option<u8>,
    brightness: f32,
) -> Profile {
    Profile {
        id: ProfileId::new("new").expect("a valid id"),
        name: name.to_owned(),
        layers,
        fps,
        brightness,
    }
}

impl Session {
    pub fn use_look(&mut self, id: &ProfileId) -> Vec<Out> {
        self.choose_look(id);
        self.done()
    }

    /// `key` names the preset in its list (an index id for a built-in); `preset` is already placed on the keyboard.
    pub fn use_preset(&mut self, key: &str, preset: &Preset) -> Vec<Out> {
        let content = draft_of(
            &preset.name,
            preset.layers.clone(),
            preset.fps,
            preset.brightness,
        );
        self.choose_preset(key, content);
        self.done()
    }

    /// "Save to My looks".
    pub fn keep(&mut self) -> Vec<Out> {
        self.keep_current(true);
        self.done()
    }

    pub fn undo_keep(&mut self) -> Vec<Out> {
        if let Some(made) = self.kept.take()
            && self.saved.get(&made.profile.id) == Some(&made.profile)
            && !self.drafts.contains_key(&made.profile.id)
        {
            self.in_use.add(made);
            self.changed = true;
        }
        self.done()
    }

    pub(super) fn choose_look(&mut self, id: &ProfileId) {
        if self.current == Current::Look(id.clone()) || !self.list.iter().any(|p| &p.id == id) {
            return;
        }
        self.current = Current::Look(id.clone());
        self.changed = true;
        self.chosen_offline = !self.online;
        self.activate(id.clone());
    }

    /// Puts `id` on the keyboard, with its unsaved changes.
    pub(super) fn activate(&mut self, id: ProfileId) {
        self.epoch += 1;
        let epoch = self.epoch;
        self.send(Request::SetActiveProfile { id }, Tag::Use { epoch });
        self.preview();
    }

    pub(super) fn used(&mut self, epoch: u64, response: Response) {
        match response {
            Response::Error(why) => {
                self.say(Notice::Failed(why));
                self.ask_list(true);
            }
            // Only now is the card before this one off the keyboard.
            _ if epoch == self.epoch => self.sweep(),
            _ => {}
        }
    }

    pub(super) fn choose_preset(&mut self, key: &str, content: Profile) {
        let on_keyboard = match &self.current {
            Current::Look(id) => self
                .in_use
                .get(id)
                .is_some_and(|m| m.key == key && same_light(&m.profile, &content)),
            Current::Making(seq) => self.making_of(*seq).is_some_and(|m| m.is(key, &content)),
            Current::Unknown => false,
        };
        if on_keyboard {
            return;
        }
        // Its profile is still there (the tray chose something else since): no second one.
        let left = self.in_use.all().iter().find(|m| {
            m.key == key
                && same_light(&m.profile, &content)
                && self.saved.get(&m.profile.id) == Some(&m.profile)
                && !self.deleting.contains(&m.profile.id)
        });
        if let Some(id) = left.map(|m| m.profile.id.clone()) {
            self.choose_look(&id);
            return;
        }
        let waiting = self
            .making
            .iter()
            .find(|m| m.is(key, &content) && m.untouched());
        if let Some(seq) = waiting.map(|m| m.seq) {
            self.current = Current::Making(seq);
            self.changed = true;
            return;
        }
        let preset = Some((key.to_owned(), content.name.clone()));
        self.make(content, preset, true);
    }

    /// Asks the daemon for a new profile with `content`; with `use_it`, it goes on the keyboard.
    pub(super) fn make(
        &mut self,
        content: Profile,
        preset: Option<(String, String)>,
        use_it: bool,
    ) -> u64 {
        self.seq += 1;
        let making = Making {
            seq: self.seq,
            content,
            preset,
            kept: false,
            edits: None,
            stale_base: None,
            replaces: None,
            then_delete: None,
            note: None,
        };
        if use_it {
            self.current = Current::Making(self.seq);
            self.changed = true;
            self.epoch += 1;
            self.chosen_offline = false;
        }
        let request = making.request();
        self.making.push(making);
        self.send(request, Tag::Make(self.seq));
        self.seq
    }

    pub(super) fn send_making(&mut self) {
        let requests: Vec<(u64, Request)> =
            self.making.iter().map(|m| (m.seq, m.request())).collect();
        for (seq, request) in requests {
            self.send(request, Tag::Make(seq));
        }
    }

    /// After a disconnect only what is on the keyboard or holds the user's work is asked for again.
    pub(super) fn drop_unwanted_making(&mut self) {
        let current = self.current.clone();
        self.making.retain(|m| {
            current == Current::Making(m.seq) || !m.untouched() || m.then_delete.is_some()
        });
    }

    pub(super) fn making_of(&self, seq: u64) -> Option<&Making> {
        self.making.iter().find(|m| m.seq == seq)
    }

    pub(super) fn making_mut(&mut self, seq: u64) -> Option<&mut Making> {
        self.making.iter_mut().find(|m| m.seq == seq)
    }

    pub(super) fn made(&mut self, seq: u64, response: Response) {
        let Some(at) = self.making.iter().position(|m| m.seq == seq) else {
            return;
        };
        let making = self.making.remove(at);
        let wanted = self.current == Current::Making(seq);
        let profile = match response {
            Response::Profile(profile) => profile,
            other => {
                if let Response::Error(why) = other {
                    self.say(Notice::Failed(why));
                }
                if let Some(id) = making.then_delete {
                    self.restore_deleted(&id);
                }
                if wanted {
                    self.current = Current::Unknown;
                    self.changed = true;
                    self.ask_list(true);
                }
                return;
            }
        };
        let id = profile.id.clone();
        self.changed = true;
        self.saved.insert(id.clone(), profile.clone());
        if !self.list.iter().any(|p| p.id == id) {
            self.list.push(profile.summary());
            self.list
                .sort_by_key(|p| (p.name.to_lowercase(), p.id.clone()));
        }
        // Remembered before anything else: a crash now leaves at worst an extra look.
        if making.untouched()
            && let Some((key, name)) = making.preset.clone()
        {
            self.in_use.add(Made {
                key,
                name,
                profile: profile.clone(),
            });
        } else if making.preset.is_some() {
            self.say(Notice::Kept {
                name: profile.name.clone(),
                undo: false,
            });
        }
        if let Some(mut edited) = making.edits {
            let mut base = making.stale_base.unwrap_or_else(|| profile.clone());
            (base.id, edited.id) = (id.clone(), id.clone());
            base.name.clone_from(&profile.name);
            edited.name.clone_from(&profile.name);
            self.drafts.insert(id.clone(), Unsaved { base, edited });
            self.write_draft(&id);
        }
        if let Some(old) = making.replaces
            && self
                .drafts
                .get(&old)
                .is_some_and(|d| same_light(&d.edited, &making.content))
        {
            self.drop_draft(&old);
        }
        match making.note {
            Some(Note::DeletedElsewhere) => self.say(Notice::DeletedElsewhere {
                name: profile.name.clone(),
            }),
            Some(Note::SavedAsNew) => self.say(Notice::SavedAsNew {
                name: profile.name.clone(),
            }),
            None => {}
        }
        if wanted {
            self.current = Current::Look(id.clone());
            self.activate(id);
        }
        if let Some(old) = making.then_delete {
            self.send(Request::DeleteProfile { id: old.clone() }, Tag::Delete(old));
        }
    }

    pub(super) fn keep_current(&mut self, undo: bool) {
        match self.current.clone() {
            Current::Look(id) => {
                if let Some(made) = self.in_use.get(&id).cloned() {
                    self.in_use.forget(&id);
                    self.changed = true;
                    self.say(Notice::Kept {
                        name: made.profile.name.clone(),
                        undo,
                    });
                    self.kept = Some(made);
                }
            }
            Current::Making(seq) => {
                if let Some(making) = self.making_mut(seq) {
                    making.kept = true;
                }
            }
            Current::Unknown => {}
        }
    }

    /// Deletes what presets left behind. Each is read first: only one still as it was made goes.
    fn sweep(&mut self) {
        self.in_use.reload();
        let left: Vec<ProfileId> = self
            .in_use
            .all()
            .iter()
            .map(|m| m.profile.id.clone())
            .filter(|id| self.current != Current::Look(id.clone()))
            .filter(|id| !self.checking.contains(id) && !self.deleting.contains(id))
            .collect();
        for id in left {
            self.checking.insert(id.clone());
            self.get(id.clone(), Tag::SweepCheck(id));
        }
    }

    pub(super) fn sweep_checked(&mut self, id: ProfileId, response: Response) {
        self.checking.remove(&id);
        let Response::Profile(profile) = response else {
            return;
        };
        self.got(&id, profile.clone());
        self.in_use.reload();
        let untouched = self.in_use.get(&id).is_some_and(|m| m.profile == profile);
        if untouched && self.current != Current::Look(id.clone()) && !self.drafts.contains_key(&id)
        {
            self.deleting.insert(id.clone());
            self.list.retain(|p| p.id != id);
            self.changed = true;
            self.send(Request::DeleteProfile { id: id.clone() }, Tag::Sweep(id));
        }
    }

    pub(super) fn swept(&mut self, id: ProfileId, response: Response) {
        self.deleting.remove(&id);
        // Refused or not, it is not looked after any more: if it is still there it shows as a look.
        self.in_use.forget(&id);
        if let Response::Error(why) = response {
            log::warn!("left-over preset {id} stays: {why}");
            self.ask_list(true);
        }
    }

    /// First run: the daemon's untouched "Default" counts as a preset in use. Decided once: whatever is found, the
    /// file exists from then on, so a "Default" that is left after other looks were deleted stays a look.
    pub(super) fn adopt_first_profile(&mut self, id: &ProfileId) {
        if !self.in_use.never_written() {
            return;
        }
        let Some(profile) = self.saved.get(id) else {
            return;
        };
        let first = draft_of(
            "Default",
            vec![Layer::new(EffectSpec::solid(FIRST_COLOR))],
            None,
            1.0,
        );
        let untouched = self.list.len() == 1
            && !self.drafts.contains_key(id)
            && profile.name == first.name
            && same_light(profile, &first);
        if untouched {
            self.in_use.add(Made {
                key: String::new(),
                name: first.name,
                profile: profile.clone(),
            });
            self.changed = true;
        } else {
            self.in_use.remember();
        }
    }
}
