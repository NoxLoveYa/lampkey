//! Trying a preset: the keyboard shows it, and the look in use stays what it is, with its unsaved changes. It is a
//! preview like that of an edit, so the daemon never writes it and drops it with the connection: when the window
//! closes or crashes, the look is back. Here it ends when it is taken back, and with every other choice.

use led_core::{Profile, ipc::Request};

use super::{Current, Out, Session, Tag};

impl Session {
    /// There is a look on the keyboard that would come back. Not while the daemon still makes one.
    pub fn can_try(&self) -> bool {
        self.online && matches!(&self.current, Current::Look(id) if self.saved.contains_key(id))
    }

    pub fn trying(&self) -> bool {
        self.trying.is_some()
    }

    /// Shows the light of `content` on the keyboard (its id and name are not read).
    pub fn try_on(&mut self, content: Profile) -> Vec<Out> {
        if self.can_try() {
            self.trying = Some(content);
            self.changed = true;
            self.preview();
        }
        self.done()
    }

    pub fn try_off(&mut self) -> Vec<Out> {
        self.end_try();
        self.done()
    }

    /// The look in use is on the keyboard again, as it was before.
    pub(super) fn end_try(&mut self) {
        if self.trying.take().is_some() {
            self.changed = true;
            self.preview();
        }
    }

    /// Another look goes on the keyboard, and what was tried with it.
    pub(super) fn drop_try(&mut self) {
        self.changed |= self.trying.take().is_some();
    }

    /// What the keyboard should show besides the saved look: what is tried, else the unsaved changes.
    pub(super) fn to_show(&self) -> Option<Profile> {
        let Current::Look(id) = &self.current else {
            return None;
        };
        match &self.trying {
            Some(tried) => Some(Profile {
                id: id.clone(),
                name: self.saved.get(id)?.name.clone(),
                ..tried.clone()
            }),
            None => {
                let draft = self.drafts.get(id).filter(|_| self.live)?;
                Some(draft.edited.clone())
            }
        }
    }

    /// Nothing is to be shown any more, and the daemon still has what was tried.
    pub(super) fn take_back(&mut self) {
        if std::mem::take(&mut self.tried) {
            self.preview_again = false;
            self.send(Request::RevertProfile, Tag::Revert);
        }
    }
}
