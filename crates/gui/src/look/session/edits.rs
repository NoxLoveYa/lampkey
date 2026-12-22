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

impl Session {
    /// `profile` is the look on the keyboard as it is now (its id and name are not read). The first edit of a preset
    /// in use keeps it.
    pub fn edit(&mut self, profile: Profile, now: Instant) -> Vec<Out> {
        match self.current.clone() {
            Current::Look(id) => self.edit_look(id, profile, now),
            Current::Making(seq) => {
                if let Some(making) = self.making_mut(seq) {
                    let changed = !same_light(&making.content, &profile);
                    making.edits = changed.then_some(profile);
                    self.changed = true;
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
        self.keep_current(false);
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
            self.show_saved();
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
        // shortcut: changes to a preset whose profile the daemon has not made yet have no file; that takes a daemon
        // that is away. Give drafts a name of their own when it matters.
        let ids: Vec<ProfileId> = self.due.keys().chain(&self.unwritten).cloned().collect();
        for id in ids {
            self.write_draft(&id);
        }
        self.done()
    }

    pub(super) fn write_draft(&mut self, id: &ProfileId) {
        self.due.remove(id);
        let Some(draft) = self.drafts.get(id) else {
            return;
        };
        match self.store.write(draft) {
            Ok(()) => {
                self.unwritten.remove(id);
            }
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

    pub(super) fn drop_draft(&mut self, id: &ProfileId) {
        self.drafts.remove(id);
        self.due.remove(id);
        self.unwritten.remove(id);
        self.told_changed.remove(id);
        self.changed = true;
        if let Err(e) = self.store.remove(id) {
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

    /// Sends the unsaved changes of the look on the keyboard, one preview at a time.
    pub(super) fn preview(&mut self) {
        let Current::Look(id) = &self.current else {
            return;
        };
        let Some(draft) = self.drafts.get(id).filter(|_| self.live && self.online) else {
            return;
        };
        if self.previews > 0 {
            self.preview_again = true;
            return;
        }
        let edited = draft.edited.clone();
        self.previews += 1;
        let tag = Tag::Preview(edited.id.clone());
        self.send(Request::PreviewProfile(edited), tag);
    }

    pub(super) fn previewed(&mut self, id: ProfileId, response: Response) {
        if let Response::Error(why) = response {
            log::debug!("preview refused: {why}");
            self.send(Request::ListProfiles, Tag::Refused { id, why });
        }
        self.previews = self.previews.saturating_sub(1);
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

    /// The daemon drops its draft and shows the saved look again.
    fn show_saved(&mut self) {
        self.preview_again = false;
        if self.live {
            self.send(Request::RevertProfile, Tag::Revert);
        }
    }

    // ---- Save and undo ----

    /// Save, or "Save to My looks" for a preset in use.
    pub fn save(&mut self) -> Vec<Out> {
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
        let profile = match response {
            Response::Profile(profile) => profile,
            other => {
                self.saving.remove(&id);
                if let Response::Error(why) = other {
                    self.say(Notice::Failed(why));
                }
                return;
            }
        };
        self.got(&id, profile.clone());
        let Some(draft) = self.drafts.get(&id) else {
            self.saving.remove(&id);
            return;
        };
        if same_light(&draft.edited, &profile) {
            // Saved elsewhere with these very changes.
            self.saving.remove(&id);
            self.save_again.remove(&id);
            self.drop_draft(&id);
            self.show_saved();
        } else if same_light(&draft.base, &profile) {
            let edited = draft.edited.clone();
            self.sent.insert(id, edited.clone());
            let tag = Tag::Save(Box::new(edited.clone()));
            self.send(Request::SaveProfile(edited), tag);
        } else {
            self.saving.remove(&id);
            self.save_again.remove(&id);
            self.save_as_new(id);
        }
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

    /// The look of these changes was deleted elsewhere. The draft stays until they are safe in a new one.
    pub(super) fn keep_lost_draft(&mut self, id: ProfileId) {
        if self.making.iter().any(|m| m.replaces.as_ref() == Some(&id)) {
            return;
        }
        let Some(draft) = self.drafts.get(&id) else {
            return;
        };
        let seq = self.make(draft.edited.clone(), None, false);
        if let Some(making) = self.making_mut(seq) {
            making.replaces = Some(id);
            making.note = Some(Note::DeletedElsewhere);
        }
    }

    pub(super) fn save_answered(&mut self, sent: Profile, response: Response) {
        let id = sent.id.clone();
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
                self.show_saved();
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
        match self.current.clone() {
            Current::Look(id) => {
                if let Some(draft) = self.drafts.get(&id).cloned() {
                    let name = draft.edited.name.clone();
                    self.save_again.remove(&id);
                    self.drop_draft(&id);
                    self.show_saved();
                    self.undone = Some(draft);
                    self.say(Notice::ChangesUndone { name });
                }
            }
            Current::Making(seq) => {
                if let Some(making) = self.making_mut(seq) {
                    making.edits = None;
                    self.changed = true;
                }
            }
            Current::Unknown => {}
        }
        self.done()
    }

    /// The undo of the "Changes undone" toast.
    pub fn restore_changes(&mut self) -> Vec<Out> {
        if let Some(draft) = self.undone.take()
            && self.saved.contains_key(&draft.base.id)
        {
            let id = draft.base.id.clone();
            self.drafts.insert(id.clone(), draft);
            self.write_draft(&id);
            self.changed = true;
            self.preview();
        }
        self.done()
    }
}
