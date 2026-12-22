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

/// A deleted look, as long as its toast can bring it back.
pub(super) struct Deleted {
    profile: led_core::Profile,
    draft: Option<Unsaved>,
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
            // Renamed is kept.
            self.in_use.forget(id);
            self.changed = true;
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
        if let Response::Error(why) = response {
            self.say(Notice::Failed(why));
            return;
        }
        self.changed = true;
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
        } else if !self.deleting.contains(id)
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
        let draft = self.drafts.get(&id).cloned();
        let made = self.in_use.get(&id).cloned();
        self.drop_draft(&id);
        self.in_use.forget(&id);
        self.list.retain(|p| p.id != id);
        self.deleting.insert(id.clone());
        self.say(Notice::Deleted {
            name: profile.name.clone(),
        });
        self.deleted = Some(Deleted {
            profile,
            draft,
            made,
            was_current,
        });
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
        self.deleting.remove(&id);
        match response {
            Response::Error(why) => {
                self.say(Notice::Failed(why));
                self.restore_deleted(&id);
                self.ask_list(true);
            }
            _ => {
                self.saved.remove(&id);
            }
        }
    }

    /// The daemon still has the look: put back what the delete took.
    pub(super) fn restore_deleted(&mut self, id: &ProfileId) {
        self.deleting.remove(id);
        let Some(deleted) = self.deleted.take_if(|d| &d.profile.id == id) else {
            return;
        };
        if !self.list.iter().any(|p| &p.id == id) {
            self.list.push(deleted.profile.summary());
        }
        self.saved.insert(id.clone(), deleted.profile);
        if let Some(made) = deleted.made {
            self.in_use.add(made);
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
            let seq = self.make(deleted.profile.clone(), None, deleted.was_current);
            if let Some(making) = self.making_mut(seq)
                && let Some(draft) = deleted.draft
            {
                making.stale_base =
                    (!same_light(&draft.base, &deleted.profile)).then_some(draft.base);
                making.edits = Some(draft.edited);
            }
        }
        self.done()
    }
}
