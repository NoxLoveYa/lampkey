//! New look, rename, delete and its undo.

use led_core::{
    ProfileId,
    effect::MAX_NAME_CHARS,
    ipc::{Request, Response},
    text::valid_text,
};

use super::{Current, Notice, Out, Session, Tag, cards::draft_of};
use crate::{
    look::{drafts::Unsaved, in_use::Made, same_light},
    preset_list,
};

/// A deleted look: kept until the daemon has answered, and as long as its toast can bring it back.
#[derive(Debug, Clone)]
pub(super) struct Deleted {
    pub profile: led_core::Profile,
    pub draft: Option<Unsaved>,
    made: Option<Made>,
    was_current: bool,
}

impl Session {
    /// A new look of one warm colour, on the keyboard.
    pub fn new_look(&mut self, name: &str) -> Vec<Out> {
        if let Some(name) = self.usable_name(name) {
            let warm = preset_list::warm_white();
            let content = draft_of(&name, warm.layers, warm.fps, warm.brightness);
            self.make(content, None, true);
        }
        self.done()
    }

    pub fn rename(&mut self, id: &ProfileId, name: &str) -> Vec<Out> {
        if let Some(name) = self.usable_name(name)
            && self.saved.get(id).is_some_and(|p| p.name != name)
        {
            self.renaming.insert(id.clone(), name.clone());
            let request = Request::RenameProfile {
                id: id.clone(),
                name: name.clone(),
            };
            self.send(request, Tag::Rename(id.clone(), name));
        }
        self.done()
    }

    /// The trimmed name, or nothing after saying why not.
    fn usable_name(&mut self, name: &str) -> Option<String> {
        let name = name.trim();
        if !self.online {
            self.say(Notice::NotConnected);
        } else if !valid_text(name, 1, MAX_NAME_CHARS) {
            self.say(Notice::Failed(format!(
                "Use 1 to {MAX_NAME_CHARS} characters"
            )));
        } else {
            return Some(name.to_owned());
        }
        None
    }

    pub(super) fn rename_answered(&mut self, id: ProfileId, name: String, response: Response) {
        if self.renaming.get(&id) == Some(&name) {
            self.renaming.remove(&id);
        }
        if let Response::Error(why) = response {
            self.say(Notice::Failed(why));
            return;
        }
        self.changed = true;
        // Renamed is kept. A failed write is logged; a profile that differs from what was made is never swept.
        let _ = self.in_use.forget(&id);
        if let Some(summary) = self.list.iter_mut().find(|p| p.id == id) {
            summary.name.clone_from(&name);
        }
        if let Some(saved) = self.saved.get_mut(&id) {
            saved.name.clone_from(&name);
        }
        if let Some(draft) = self.drafts.get_mut(&id) {
            draft.base.name.clone_from(&name);
            draft.edited.name = name;
            self.write_draft(&id);
        }
    }

    /// The screen has asked already. The next look takes over; after the last one, the preset "Warm white".
    pub fn delete(&mut self, id: &ProfileId) -> Vec<Out> {
        if !self.online {
            self.say(Notice::NotConnected);
        } else if !self.deleting.contains_key(id)
            && let Some(profile) = self.saved.get(id).cloned()
        {
            self.delete_look(id.clone(), profile);
        }
        self.done()
    }

    fn delete_look(&mut self, id: ProfileId, profile: led_core::Profile) {
        let looks: Vec<ProfileId> = self.looks().iter().map(|p| p.id.clone()).collect();
        let at = looks.iter().position(|l| l == &id);
        let next = match at {
            Some(i) => {
                let before = i.checked_sub(1).and_then(|i| looks.get(i));
                looks.get(i + 1).or(before).cloned()
            }
            // A preset in use was deleted: any look takes over.
            None => looks.first().cloned(),
        };
        let was_current = self.current == Current::Look(id.clone());
        // The draft file stays until the daemon has deleted the look, and is made current first.
        if self.due.contains_key(&id) {
            self.write_draft(&id);
        }
        let draft = self.take_draft(&id);
        let made = self.in_use.get(&id).cloned();
        let _ = self.in_use.forget(&id);
        self.list.retain(|p| p.id != id);
        self.say(Notice::Deleted {
            name: profile.name.clone(),
        });
        let deleted = Box::new(Deleted {
            profile,
            draft,
            made,
            was_current,
        });
        self.deleting.insert(id.clone(), Some(deleted.clone()));
        self.deleted = Some(deleted);
        if was_current {
            match next {
                Some(next) => self.choose_look(&next),
                None => {
                    let warm = preset_list::warm_white();
                    let content = draft_of(&warm.name, warm.layers, warm.fps, warm.brightness);
                    self.choose_preset(preset_list::WARM_WHITE, content);
                    // The daemon keeps its last profile: delete once the next one is there.
                    if let Current::Making(seq) = self.current
                        && let Some(making) = self.making_mut(seq)
                    {
                        making.then_delete = Some(id);
                        return;
                    }
                }
            }
        }
        self.send(Request::DeleteProfile { id: id.clone() }, Tag::Delete(id));
    }

    pub(super) fn delete_answered(&mut self, id: ProfileId, response: Response) {
        match response {
            Response::Error(why) => {
                self.say(Notice::Failed(why));
                self.restore_deleted(&id);
                self.ask_list(true);
            }
            _ => {
                self.deleting.remove(&id);
                self.saved.remove(&id);
                if let Err(e) = self.store.remove(&id) {
                    log::warn!("cannot remove the draft of {id}: {e}");
                }
            }
        }
    }

    /// The daemon still has the look: put back what the delete took.
    pub(super) fn restore_deleted(&mut self, id: &ProfileId) {
        let Some(Some(deleted)) = self.deleting.remove(id) else {
            return;
        };
        self.deleted.take_if(|d| &d.profile.id == id);
        if !self.list.iter().any(|p| &p.id == id) {
            self.list.push(deleted.profile.summary());
        }
        self.saved.insert(id.clone(), deleted.profile);
        if let Some(made) = deleted.made {
            // A failed write is logged; the preset then shows as a look.
            let _ = self.in_use.add(made);
        }
        if let Some(draft) = deleted.draft {
            self.drafts.insert(id.clone(), draft);
            self.write_draft(id);
        }
        self.changed = true;
    }

    pub fn undo_delete(&mut self) -> Vec<Out> {
        if !self.online {
            self.say(Notice::NotConnected);
            return self.done();
        }
        let Some(deleted) = &self.deleted else {
            return self.done();
        };
        let id = deleted.profile.id.clone();
        let waiting = self
            .making
            .iter_mut()
            .find(|m| m.then_delete.as_ref() == Some(&id));
        if let Some(making) = waiting {
            // Not asked for yet: the look never left.
            making.then_delete = None;
            let was_current = deleted.was_current;
            self.restore_deleted(&id);
            if was_current {
                self.choose_look(&id);
            }
        } else if let Some(deleted) = self.deleted.take() {
            // A preset in use comes back as one.
            let preset = deleted.made.as_ref();
            let preset = preset.map(|m| (m.key.clone(), m.name.clone()));
            let seq = self.make(deleted.profile.clone(), preset, deleted.was_current);
            if let Some(making) = self.making_mut(seq) {
                if let Some(draft) = &deleted.draft {
                    making.stale_base = (!same_light(&draft.base, &deleted.profile))
                        .then(|| draft.base.clone());
                    making.edits = Some(draft.edited.clone());
                }
                making.restores = Some(deleted);
            }
        }
        self.done()
    }
}
