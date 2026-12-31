//! Unsaved changes: editing, writing them down, showing them on the keyboard, Save and Undo changes.

use std::time::{Duration, Instant};

use led_core::{
    Profile, ProfileId,
    ipc::{Request, Response},
    profile::ProfileList,
};

use super::{Current, Notice, Out, Session, Tag, cards::Note};
use crate::look::{drafts::Unsaved, same_light};

/// From the last edit to the draft on disk.
const WRITE_AFTER: Duration = Duration::from_millis(500);
/// A draft of a preset that had no profile yet when the window closed: `new-1`, `new-2`, ...
pub(crate) const NEW_DRAFT: &str = "new-";

impl Session {
    /// `profile` is the look on the keyboard as it is now (its id and name are not read). The first edit of a preset
    /// in use keeps it.
    pub fn edit(&mut self, profile: Profile, now: Instant) -> Vec<Out> {
        self.end_try();
        match self.current.clone() {
            Current::Look(id) => self.edit_look(id, profile, now),
            Current::Making(seq) => {
                // A new edit ends the way back to the undone ones.
                self.undone_making.take_if(|(s, _)| *s == seq);
                if let Some(making) = self.making_mut(seq) {
                    let changed = !same_light(&making.content, &profile);
                    making.edits = changed.then_some(profile);
                    let stale = if changed { None } else { making.file.take() };
                    self.changed = true;
                    self.remove_file(stale);
                }
            }
            Current::Unknown => {}
        }
        self.done()
    }

    fn edit_look(&mut self, id: ProfileId, profile: Profile, now: Instant) {
        let Some(saved) = self.saved.get(&id).cloned() else {
            return;
        };
        let before = self.drafts.get(&id).map_or(&saved, |d| &d.edited);
        if same_light(before, &profile) {
            return;
        }
        // One that could not be kept is tried again by Save and by the next card, not by every edit.
        if !self.keeping.contains(&id) {
            self.keep_look(&id, false);
        }
        self.changed = true;
        self.undone = self.undone.take().filter(|d| d.base.id != id);
        let edited = Profile {
            id: id.clone(),
            name: saved.name.clone(),
            ..profile
        };
        // While a save is on its way, the saved look is about to change: keep what was asked for.
        if same_light(&edited, &saved) && !self.saving.contains(&id) {
            // Edited back by hand: nothing is unsaved.
            self.drop_draft(&id);
            self.show_saved(&id);
            return;
        }
        let base = self.drafts.get(&id).map_or(saved, |d| d.base.clone());
        self.drafts.insert(id.clone(), Unsaved { base, edited });
        self.due.insert(id, now + WRITE_AFTER);
        self.preview();
    }

    // ---- The disk ----

    /// When [`tick`](Self::tick) has something to do.
    pub fn next_write(&self) -> Option<Instant> {
        self.due.values().min().copied()
    }

    pub fn tick(&mut self, now: Instant) -> Vec<Out> {
        let due: Vec<ProfileId> = self
            .due
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            self.write_draft(&id);
        }
        self.done()
    }

    /// Before the window closes: what is still only in memory is written.
    pub fn close(&mut self) -> Vec<Out> {
        let ids: Vec<ProfileId> = self.due.keys().chain(&self.unwritten).cloned().collect();
        for id in ids {
            self.write_draft(&id);
        }
        // What a delete took out of memory and could not write before.
        for deleted in self.deleting.values().flatten() {
            if let Some(draft) = &deleted.draft
                && let Err(e) = self.store.write(draft)
            {
                log::warn!("cannot write the draft of {}: {e}", draft.base.id);
            }
        }
        self.write_making();
        self.done()
    }

    /// What a profile not made yet holds of the user's becomes a draft of its own: the next start makes a look of it.
    fn write_making(&mut self) {
        let mut failed = Vec::new();
        for making in self.making.iter_mut().filter(|m| m.holds_work()) {
            let id = making.file.clone().unwrap_or_else(|| {
                (1..)
                    .map(|n| ProfileId::new(format!("{NEW_DRAFT}{n}")).expect("a valid id"))
                    .find(|id| !self.store.has(id))
                    .expect("some number is free")
            });
            let as_draft = |profile: &Profile| Profile {
                id: id.clone(),
                ..profile.clone()
            };
            let draft = Unsaved {
                base: as_draft(&making.content),
                edited: as_draft(making.shown()),
            };
            match self.store.write(&draft) {
                Ok(()) => making.file = Some(id),
                Err(e) => failed.push((draft.edited.name, e.to_string())),
            }
        }
        for (name, why) in failed {
            self.say(Notice::DraftNotWritten { name, why });
        }
    }

    pub(super) fn write_draft(&mut self, id: &ProfileId) {
        self.due.remove(id);
        let Some(draft) = self.drafts.get(id) else {
            return;
        };
        match self.store.write(draft) {
            Ok(()) => self.safe(id),
            Err(e) => {
                let name = draft.edited.name.clone();
                if self.unwritten.insert(id.clone()) {
                    self.say(Notice::DraftNotWritten {
                        name,
                        why: e.to_string(),
                    });
                }
            }
        }
    }

    /// Nothing of `id` is only in memory any more.
    fn safe(&mut self, id: &ProfileId) {
        if self.unwritten.remove(id) && self.unwritten.is_empty() {
            self.say(Notice::DraftsWritten);
        }
    }

    /// Out of memory; its file stays.
    pub(super) fn take_draft(&mut self, id: &ProfileId) -> Option<Unsaved> {
        self.due.remove(id);
        self.safe(id);
        self.told_changed.remove(id);
        self.changed = true;
        self.drafts.remove(id)
    }

    pub(super) fn drop_draft(&mut self, id: &ProfileId) {
        self.take_draft(id);
        self.remove_file(Some(id.clone()));
    }

    fn remove_file(&mut self, id: Option<ProfileId>) {
        if let Some(id) = id
            && let Err(e) = self.store.remove(&id)
        {
            log::warn!("cannot remove the draft of {id}: {e}");
        }
    }

    // ---- The keyboard ----

    /// "Show changes on the keyboard".
    pub fn set_live(&mut self, live: bool) -> Vec<Out> {
        if self.live != live {
            self.live = live;
            if live {
                self.preview();
            } else if self.edited() {
                self.send(Request::RevertProfile, Tag::Revert);
            }
        }
        self.done()
    }

    /// Sends what the keyboard should show besides the saved look, one preview at a time.
    pub(super) fn preview(&mut self) {
        if !self.online || !matches!(self.current, Current::Look(_)) {
            return;
        }
        let Some(shown) = self.to_show() else {
            return self.take_back();
        };
        if self.previews > 0 {
            self.preview_again = true;
            return;
        }
        self.tried = self.trying.is_some();
        self.previews += 1;
        let tag = Tag::Preview(shown.id.clone());
        self.send(Request::PreviewProfile(shown), tag);
    }

    pub(super) fn previewed(&mut self, id: ProfileId, response: Response) {
        let mut ended = false;
        if let Response::Error(why) = response {
            log::debug!("preview refused: {why}");
            if self.trying.take().is_some() {
                ended = true;
                self.changed = true;
                self.say(Notice::Failed(format!(
                    "Couldn't show it on your keyboard: {why}"
                )));
            } else {
                self.send(Request::ListProfiles, Tag::Refused { id, why });
            }
        }
        self.previews = self.previews.saturating_sub(1);
        self.preview_again |= ended;
        if self.previews == 0 && std::mem::take(&mut self.preview_again) {
            self.preview();
        }
    }

    /// A refusal is expected when the tray chose another look meanwhile. Else the keyboard is behind the screen.
    pub(super) fn refusal_checked(&mut self, id: &ProfileId, why: String, list: &ProfileList) {
        if list.active.id == *id && self.current == Current::Look(id.clone()) {
            let text = format!("The keyboard doesn't show your change: {why}");
            self.say(Notice::Failed(text));
        }
    }

    /// The daemon drops its draft and shows the saved look again. Only for the look on the keyboard: the request
    /// acts on whatever is active.
    fn show_saved(&mut self, id: &ProfileId) {
        if self.current != Current::Look(id.clone()) {
            return;
        }
        self.preview_again = false;
        if self.live {
            self.tried = false;
            self.send(Request::RevertProfile, Tag::Revert);
        }
    }

    // ---- Save and undo ----

    /// Save, or "Save to My looks" for a preset in use.
    pub fn save(&mut self) -> Vec<Out> {
        self.end_try();
        self.retry_refused();
        match self.current.clone() {
            Current::Look(id) if self.in_use.get(&id).is_none() => self.save_look(id),
            _ => self.keep_current(true),
        }
        self.done()
    }

    fn save_look(&mut self, id: ProfileId) {
        if !self.drafts.contains_key(&id) {
            return;
        }
        if !self.online {
            self.say(Notice::NotConnected);
            return;
        }
        if self.due.contains_key(&id) {
            self.write_draft(&id);
        }
        if self.saving.insert(id.clone()) {
            // Read first: the look may have been saved elsewhere since these changes began.
            self.get(id.clone(), Tag::SaveCheck(id));
        } else {
            self.save_again.insert(id);
        }
    }

    pub(super) fn save_checked(&mut self, id: ProfileId, response: Response) {
        // "Undo changes" came first: there is nothing to save.
        if !self.saving.contains(&id) {
            return;
        }
        let profile = match response {
            Response::Profile(profile) => profile,
            other => {
                self.saving.remove(&id);
                self.save_again.remove(&id);
                if let Response::Error(why) = other {
                    self.say(Notice::Failed(why));
                }
                return;
            }
        };
        self.got(&id, profile.clone());
        let Some(draft) = self.drafts.get(&id) else {
            self.saving.remove(&id);
            self.save_again.remove(&id);
            return;
        };
        if same_light(&draft.edited, &profile) {
            // Saved elsewhere with these very changes.
            self.saving.remove(&id);
            self.save_again.remove(&id);
            self.drop_draft(&id);
            self.show_saved(&id);
        } else if same_light(&draft.base, &profile) {
            let edited = self.named(draft.edited.clone());
            self.send_save(edited);
        } else {
            self.saving.remove(&id);
            self.save_again.remove(&id);
            self.save_as_new(id);
        }
    }

    /// `profile` with the name that was asked for and not answered yet.
    fn named(&self, mut profile: Profile) -> Profile {
        if let Some(name) = self.renaming.get(&profile.id) {
            profile.name.clone_from(name);
        }
        profile
    }

    fn send_save(&mut self, profile: Profile) {
        self.sent.insert(profile.id.clone(), profile.clone());
        let tag = Tag::Save(Box::new(profile.clone()));
        self.send(Request::SaveProfile(profile), tag);
    }

    /// The saved look is newer than these changes: they become a look of their own.
    fn save_as_new(&mut self, id: ProfileId) {
        if self.making.iter().any(|m| m.replaces.as_ref() == Some(&id)) {
            return;
        }
        let Some(draft) = self.drafts.get(&id) else {
            return;
        };
        let use_it = self.current == Current::Look(id.clone());
        let seq = self.make(draft.edited.clone(), None, use_it);
        if let Some(making) = self.making_mut(seq) {
            making.replaces = Some(id);
            making.note = Some(Note::SavedAsNew);
        }
    }

    /// The look of these changes is not there. The draft stays until they are safe in a new one.
    pub(super) fn keep_lost_draft(&mut self, id: ProfileId) {
        if self.making.iter().any(|m| m.replaces.as_ref() == Some(&id)) {
            return;
        }
        let Some(draft) = self.drafts.get(&id) else {
            return;
        };
        let note = if id.as_str().starts_with(NEW_DRAFT) {
            Note::Recovered
        } else {
            Note::DeletedElsewhere
        };
        let seq = self.make(draft.edited.clone(), None, false);
        if let Some(making) = self.making_mut(seq) {
            making.replaces = Some(id);
            making.note = Some(note);
        }
    }

    pub(super) fn save_answered(&mut self, sent: Profile, response: Response) {
        let id = sent.id.clone();
        // A later save of this look is on its way ("Undo changes" during a save): it has the last word.
        if self.sent.get(&id).is_some_and(|later| *later != sent) {
            match response {
                Response::Error(why) => self.say(Notice::Failed(why)),
                _ => {
                    self.saved.insert(id, sent);
                    self.changed = true;
                }
            }
            return;
        }
        self.saving.remove(&id);
        let again = self.save_again.remove(&id);
        self.sent.remove(&id);
        if let Response::Error(why) = response {
            // Edited back during the refused save: nothing is unsaved.
            let saved = self.saved.get(&id);
            if let Some(draft) = self.drafts.get(&id)
                && saved.is_some_and(|s| same_light(s, &draft.edited))
            {
                self.drop_draft(&id);
                self.show_saved(&id);
            }
            self.say(Notice::Failed(why));
            return;
        }
        self.changed = true;
        self.saved.insert(id.clone(), sent.clone());
        if let Some(draft) = self.drafts.get_mut(&id) {
            if same_light(&draft.edited, &sent) {
                self.drop_draft(&id);
            } else {
                draft.base = sent;
                self.write_draft(&id);
                if again {
                    self.save_look(id);
                } else {
                    // The save ended the daemon's draft.
                    self.preview();
                }
            }
        }
    }

    pub fn undo_changes(&mut self) -> Vec<Out> {
        self.end_try();
        match self.current.clone() {
            Current::Look(id) => {
                if let Some(draft) = self.drafts.get(&id).cloned() {
                    let name = draft.edited.name.clone();
                    self.save_again.remove(&id);
                    self.undone_making = None;
                    self.undone = Some(draft.clone());
                    if let Some(sent) = self.sent.get(&id).cloned() {
                        self.put_back(sent, draft.base);
                    } else {
                        self.saving.remove(&id);
                        self.drop_draft(&id);
                        self.show_saved(&id);
                    }
                    self.say(Notice::ChangesUndone { name });
                }
            }
            Current::Making(seq) => {
                if let Some(making) = self.making_mut(seq)
                    && let Some(edits) = making.edits.take()
                {
                    let name = edits.name.clone();
                    let stale = making.file.take();
                    self.remove_file(stale);
                    self.undone = None;
                    self.undone_making = Some((seq, edits));
                    self.changed = true;
                    self.say(Notice::ChangesUndone { name });
                }
            }
            Current::Unknown => {}
        }
        self.done()
    }

    /// `sent` is on its way to be saved: a second save puts `old` back right behind it, so it holds even when the
    /// window closes now. Until that has landed, the draft says what the disk may hold and what the screen shows.
    fn put_back(&mut self, sent: Profile, old: Profile) {
        let id = sent.id.clone();
        let old = self.named(Profile {
            name: sent.name.clone(),
            ..old
        });
        self.drafts.insert(
            id.clone(),
            Unsaved {
                base: sent,
                edited: old.clone(),
            },
        );
        self.write_draft(&id);
        self.changed = true;
        self.send_save(old);
    }

    /// The undo of the "Changes undone" toast.
    pub fn restore_changes(&mut self) -> Vec<Out> {
        if let Some((seq, edits)) = self.undone_making.take() {
            if let Some(making) = self.making_mut(seq) {
                making.edits = Some(edits);
                self.changed = true;
            }
        } else if let Some(mut draft) = self.undone.take()
            && let Some(saved) = self.saved.get(&draft.base.id)
        {
            // Renamed since: the name is not a change to bring back.
            draft.base.name.clone_from(&saved.name);
            draft.edited.name.clone_from(&saved.name);
            let id = draft.base.id.clone();
            // A preset in use with changes is the user's.
            self.keep_look(&id, false);
            self.drafts.insert(id.clone(), draft);
            self.write_draft(&id);
            self.changed = true;
            self.preview();
        }
        self.done()
    }
}
