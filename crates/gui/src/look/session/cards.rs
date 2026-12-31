//! Using a card: a look, a preset, keeping a preset, and what becomes of the profiles presets left behind.

use led_core::{
    EffectSpec, Layer, Profile, ProfileId,
    ipc::{Request, Response},
    preset::Preset,
    profile::FIRST_COLOR,
    profile_file::ProfileFile,
};

use super::{Current, Notice, Out, Session, Tag, manage::Deleted};
use crate::look::{drafts::Unsaved, in_use::Made, same_light};

/// Why a profile made for a fork is worth a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Note {
    DeletedElsewhere,
    SavedAsNew,
    /// Changes to a preset that was still being made when the window closed.
    Recovered,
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
    /// The deleted look this brings back (Undo).
    pub restores: Option<Box<Deleted>>,
    /// The daemon refused it. It stays while it holds the user's work, and the next Save asks again.
    pub refused: bool,
    /// The draft file a close wrote for it.
    pub file: Option<ProfileId>,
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

    /// What exists nowhere else.
    pub fn holds_work(&self) -> bool {
        self.edits.is_some() || self.restores.is_some()
    }

    /// Nothing of the user's is in it.
    fn untouched(&self) -> bool {
        self.preset.is_some() && !self.kept && self.edits.is_none()
    }

    fn is(&self, key: &str, content: &Profile) -> bool {
        self.preset() == Some((key, content.name.as_str())) && same_light(&self.content, content)
    }

    fn request(&self) -> Request {
        // A profile always serializes; an empty text would be refused and reported.
        let json = ProfileFile::from_profile(&self.content)
            .to_json()
            .unwrap_or_default();
        Request::ImportProfile { json }
    }
}

/// Where "Undo" of a "Use" goes.
#[derive(Debug, Clone)]
pub(super) enum Before {
    /// A look. Its unsaved changes wait in its draft.
    Look(ProfileId),
    /// A preset with nothing of the user's in it. Its profile is deleted once it is off the keyboard, so it is kept
    /// here as it was and made again.
    Preset { key: String, content: Profile },
    /// It was still being made, and holds changes or is to be kept: a look once it has an id.
    Making(u64),
}

/// A profile that is not the daemon's yet.
pub(super) fn draft_of(
    name: &str,
    layers: Vec<Layer>,
    fps: Option<u8>,
    brightness: f32,
) -> Profile {
    Profile {
        id: ProfileId::new(super::NEW_ID).expect("a valid id"),
        name: name.to_owned(),
        layers,
        fps,
        brightness,
    }
}

impl Session {
    pub fn use_look(&mut self, id: &ProfileId) -> Vec<Out> {
        self.before_old = true;
        self.choose_look(id);
        // The look that is there already: only what was tried goes.
        self.end_try();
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
        let (was, before) = (self.current.clone(), self.before_use());
        self.choose_preset(key, content);
        // The same card again changes nothing, and "Undo" still goes to what was there before the first time.
        if self.current != was {
            (self.before, self.before_old) = (before, false);
        }
        self.end_try();
        self.done()
    }

    /// What a "Use" is about to replace.
    fn before_use(&self) -> Option<Before> {
        match &self.current {
            Current::Unknown => None,
            Current::Look(id) => {
                let own = self.drafts.contains_key(id) || self.keeping.contains(id);
                Some(match self.in_use.get(id).filter(|_| !own) {
                    Some(made) => Before::Preset {
                        key: made.key.clone(),
                        content: Profile {
                            name: made.name.clone(),
                            ..made.profile.clone()
                        },
                    },
                    None => Before::Look(id.clone()),
                })
            }
            Current::Making(seq) => {
                let making = self.making_of(*seq)?;
                Some(match making.preset().filter(|_| making.untouched()) {
                    Some((key, _)) => Before::Preset {
                        key: key.to_owned(),
                        content: making.content.clone(),
                    },
                    None => Before::Making(*seq),
                })
            }
        }
    }

    /// Whether what was on the keyboard before the last "Use" can still come back.
    fn before_there(&self) -> bool {
        match &self.before {
            None => false,
            Some(Before::Look(id)) => {
                self.list.iter().any(|p| &p.id == id) && !self.deleting.contains_key(id)
            }
            Some(Before::Preset { .. }) => true,
            Some(Before::Making(seq)) => self.making_of(*seq).is_some(),
        }
    }

    /// "Undo" in the message after "Use": what was on the keyboard before it, with its unsaved changes. What was
    /// changed since stays, as after any other choice.
    pub fn undo_use(&mut self) -> Vec<Out> {
        let there = self.before_there();
        self.before_old = true;
        match self.before.take().filter(|_| there) {
            Some(Before::Look(id)) => self.choose_look(&id),
            Some(Before::Preset { key, content }) => self.choose_preset(&key, content),
            Some(Before::Making(seq)) => {
                self.current = Current::Making(seq);
                self.changed = true;
                self.announce = None;
                self.drop_try();
                self.retry_refused();
            }
            None => self.say(Notice::Failed(
                "Couldn't undo: the look that was there is gone.".into(),
            )),
        }
        self.done()
    }

    fn say_on_keyboard(&mut self, name: String) {
        let undo = !self.before_old && self.before_there();
        self.say(Notice::OnKeyboard { name, undo });
    }

    /// Says `name` is on the keyboard once it is: at once, or when the daemon has said so.
    pub fn say_when_on_keyboard(&mut self, name: &str) -> Vec<Out> {
        if matches!(self.current, Current::Look(_)) && self.answered == self.epoch {
            self.say_on_keyboard(name.to_owned());
        } else {
            self.announce = Some(name.to_owned());
        }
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
            let name = made.profile.name.clone();
            if let Err(e) = self.in_use.add(made) {
                self.say(Notice::Failed(format!("Couldn't undo, {name} stays: {e}")));
            }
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
        self.announce = None;
        self.drop_try();
        self.activate(id.clone());
    }

    /// Puts `id` on the keyboard, with its unsaved changes.
    pub(super) fn activate(&mut self, id: ProfileId) {
        self.epoch += 1;
        let epoch = self.epoch;
        self.tried = false;
        self.send(Request::SetActiveProfile { id }, Tag::Use { epoch });
        self.preview();
    }

    pub(super) fn used(&mut self, epoch: u64, response: Response) {
        let newest = epoch == self.epoch;
        if newest {
            self.answered = epoch;
        }
        match response {
            Response::Error(why) => {
                if newest {
                    self.announce = None;
                }
                // Once, not once per card while the cause lasts.
                if self.told_use.as_ref() != Some(&why) {
                    self.say(Notice::Failed(why.clone()));
                }
                self.told_use = Some(why);
                // The switch may hold all the same (only `settings.json` failed): the list tells, then sweep.
                self.sweep_listed = true;
                self.ask_list(true);
            }
            // Only now is the card before this one off the keyboard.
            _ => {
                self.told_use = None;
                if newest {
                    if let Some(name) = self.announce.take() {
                        self.say_on_keyboard(name);
                    }
                    self.sweep();
                }
            }
        }
    }

    pub(super) fn choose_preset(&mut self, key: &str, content: Profile) {
        let on_keyboard = match &self.current {
            Current::Look(id) => self.in_use.get(id).is_some_and(|m| {
                m.key == key && m.name == content.name && same_light(&m.profile, &content)
            }),
            Current::Making(seq) => self.making_of(*seq).is_some_and(|m| m.is(key, &content)),
            Current::Unknown => false,
        };
        if on_keyboard {
            return;
        }
        // Its profile is still there (the tray chose something else since): no second one.
        let left = self.in_use.all().iter().find(|m| {
            m.key == key
                && m.name == content.name
                && same_light(&m.profile, &content)
                && self.saved.get(&m.profile.id) == Some(&m.profile)
                && !self.deleting.contains_key(&m.profile.id)
        });
        if let Some(id) = left.map(|m| m.profile.id.clone()) {
            self.choose_look(&id);
            return;
        }
        let waiting = self
            .making
            .iter()
            .find(|m| m.is(key, &content) && m.untouched() && !m.refused);
        if let Some(seq) = waiting.map(|m| m.seq) {
            self.current = Current::Making(seq);
            self.changed = true;
            self.drop_try();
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
            restores: None,
            refused: false,
            file: None,
        };
        if use_it {
            self.current = Current::Making(self.seq);
            self.changed = true;
            self.drop_try();
            self.announce = None;
            self.epoch += 1;
        }
        let request = making.request();
        self.making.push(making);
        self.send(request, Tag::Make(self.seq));
        self.seq
    }

    /// Asks again for what the daemon refused.
    pub(super) fn retry_refused(&mut self) {
        let requests: Vec<(u64, Request)> = self
            .making
            .iter_mut()
            .filter_map(|m| std::mem::take(&mut m.refused).then(|| (m.seq, m.request())))
            .collect();
        for (seq, request) in requests {
            self.send(request, Tag::Make(seq));
        }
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
        let profile = match response {
            Response::Profile(profile) => profile,
            other => {
                if let Response::Error(why) = other {
                    self.say(Notice::Failed(why));
                }
                self.not_made(at);
                return;
            }
        };
        let making = self.making.remove(at);
        let wanted = self.current == Current::Making(seq);
        let id = profile.id.clone();
        if let Some(before @ Before::Making(_)) = &mut self.before
            && matches!(before, Before::Making(s) if *s == seq)
        {
            *before = Before::Look(id.clone());
        }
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
            // A failed write is logged; the profile then shows as a look.
            let _ = self.in_use.add(Made {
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
        let undone = self.undone_making.take_if(|(s, _)| *s == seq);
        if let Some(mut edited) = making.edits {
            let mut base = making.stale_base.unwrap_or_else(|| profile.clone());
            (base.id, edited.id) = (id.clone(), id.clone());
            base.name.clone_from(&profile.name);
            edited.name.clone_from(&profile.name);
            self.drafts.insert(id.clone(), Unsaved { base, edited });
            self.write_draft(&id);
        } else if let Some((_, mut edited)) = undone {
            // "Undo" of "Undo changes" still works, now on the profile.
            edited.id = id.clone();
            edited.name.clone_from(&profile.name);
            self.undone = Some(Unsaved {
                base: profile.clone(),
                edited,
            });
        }
        if let Some(file) = making.file
            && !self.unwritten.contains(&id)
            && let Err(e) = self.store.remove(&file)
        {
            log::warn!("cannot remove the draft of {file}: {e}");
        }
        if let Some(old) = making.replaces
            && self
                .drafts
                .get(&old)
                .is_some_and(|d| same_light(&d.edited, &making.content))
        {
            self.drop_draft(&old);
        }
        let name = profile.name.clone();
        match making.note {
            Some(Note::DeletedElsewhere) => self.say(Notice::DeletedElsewhere { name }),
            Some(Note::SavedAsNew) => self.say(Notice::SavedAsNew { name }),
            Some(Note::Recovered) => self.say(Notice::Recovered { name }),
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

    /// The daemon refused to make `making[at]`: nothing of the user's is lost.
    fn not_made(&mut self, at: usize) {
        let seq = self.making[at].seq;
        if let Some(old) = self.making[at].then_delete.take() {
            self.restore_deleted(&old);
        }
        let wanted = self.current == Current::Making(seq);
        if wanted {
            self.announce = None;
        }
        // A failed Undo of a delete is offered again, unless a newer delete has the toast by now.
        let offer = self.deleted.is_none() && self.making[at].restores.is_some();
        let undone = self.undone_making.as_ref().is_some_and(|(s, _)| *s == seq);
        if !offer && (self.making[at].holds_work() || undone) {
            self.making[at].refused = true;
            return;
        }
        let making = self.making.remove(at);
        if offer && let Some(mut deleted) = making.restores {
            deleted.draft = making.edits.map(|edited| Unsaved {
                base: making.stale_base.unwrap_or_else(|| deleted.profile.clone()),
                edited,
            });
            self.say(Notice::Deleted {
                name: deleted.profile.name.clone(),
            });
            self.deleted = Some(deleted);
        }
        if wanted {
            self.current = Current::Unknown;
            self.changed = true;
            self.ask_list(true);
        }
    }

    pub(super) fn keep_current(&mut self, undo: bool) {
        match self.current.clone() {
            Current::Look(id) => self.keep_look(&id, undo),
            Current::Making(seq) => {
                if let Some(making) = self.making_mut(seq) {
                    making.kept = true;
                }
            }
            Current::Unknown => {}
        }
    }

    /// The preset in use `id` is the user's from now on. Not a preset: nothing to do.
    pub(super) fn keep_look(&mut self, id: &ProfileId, undo: bool) {
        let Some(made) = self.in_use.get(id).cloned() else {
            return;
        };
        let name = made.profile.name.clone();
        match self.in_use.forget(id) {
            Ok(()) => {
                self.keeping.remove(id);
                self.changed = true;
                self.say(Notice::Kept { name, undo });
                self.kept = Some(made);
            }
            Err(e) => {
                self.keeping.insert(id.clone());
                self.say(Notice::Failed(format!(
                    "Couldn't save {name} to My looks: {e}"
                )));
            }
        }
    }

    /// Deletes what presets left behind. Each is read first: only one still as it was made goes.
    pub(super) fn sweep(&mut self) {
        if let Err(e) = self.in_use.reload() {
            log::debug!("left-over presets stay: {e}");
            return;
        }
        for id in self.keeping.clone() {
            self.keep_look(&id, false);
        }
        let left: Vec<ProfileId> = self
            .in_use
            .all()
            .iter()
            .map(|m| m.profile.id.clone())
            .filter(|id| self.sweepable(id))
            .filter(|id| !self.checking.contains(id) && !self.deleting.contains_key(id))
            .collect();
        for id in left {
            self.checking.insert(id.clone());
            self.get(id.clone(), Tag::SweepCheck(id));
        }
    }

    /// Nothing the user did or can still undo hangs on it.
    fn sweepable(&self, id: &ProfileId) -> bool {
        self.current != Current::Look(id.clone())
            && !self.drafts.contains_key(id)
            && !self.keeping.contains(id)
            && self.undone.as_ref().is_none_or(|d| &d.base.id != id)
    }

    pub(super) fn sweep_checked(&mut self, id: ProfileId, response: Response) {
        self.checking.remove(&id);
        let Response::Profile(profile) = response else {
            return;
        };
        self.got(&id, profile.clone());
        let readable = self.in_use.reload().is_ok();
        let untouched = self.in_use.get(&id).is_some_and(|m| m.profile == profile);
        if readable && untouched && self.sweepable(&id) {
            self.deleting.insert(id.clone(), None);
            self.list.retain(|p| p.id != id);
            self.changed = true;
            self.send(Request::DeleteUnused { id: id.clone() }, Tag::Sweep(id));
        }
    }

    pub(super) fn swept(&mut self, id: ProfileId, response: Response) {
        self.deleting.remove(&id);
        match response {
            // The tray chose it meanwhile, or its file is in use: still a preset, for a later card.
            Response::Error(why) => {
                log::warn!("left-over preset {id} stays: {why}");
                self.ask_list(true);
            }
            _ => {
                let _ = self.in_use.forget(&id);
            }
        }
    }

    /// First run: the daemon's untouched "Default" counts as a preset in use. Decided once: whatever is found, the
    /// file exists from then on, so a "Default" that is left after other looks were deleted stays a look.
    pub(super) fn adopt_first_profile(&mut self, id: &ProfileId) {
        if self.partial || !self.in_use.never_written() {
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
        // A failed write is logged; the next run decides again.
        if untouched {
            let _ = self.in_use.add(Made {
                key: String::new(),
                name: first.name,
                profile: profile.clone(),
            });
            self.changed = true;
        } else {
            let _ = self.in_use.remember();
        }
    }
}
