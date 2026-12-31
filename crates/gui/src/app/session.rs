//! The one way to `look::Session`, the owner of looks and drafts: what it asks goes to the daemon, what it says
//! becomes a toast, and the draft and the lists the screens read follow it.

use std::time::Instant;

use led_core::{Profile, ProfileId, profile::ProfileSummary};
use slint::TimerMode;

use super::{App, Tag, shell::Lasting};
use crate::{
    draft::Draft,
    look::{self, Notice, OnKeyboard, Out, Session, same_light, session::NEW_ID},
};

/// What the areas were last told in `profiles_changed`.
#[derive(Default, PartialEq)]
pub(super) struct Seen {
    name: Option<String>,
    on_keyboard: Option<ProfileId>,
    /// A preset is being tried.
    trying: bool,
    /// Each look with "not saved" and its saved form (its card is drawn from it).
    looks: Vec<(ProfileSummary, bool, Option<Profile>)>,
}

impl Seen {
    fn of(session: &Session) -> Self {
        Self {
            name: session.name().map(str::to_owned),
            on_keyboard: on_keyboard_id(session),
            trying: session.trying(),
            looks: session
                .looks()
                .into_iter()
                .map(|p| {
                    let saved = session.saved(&p.id).cloned();
                    (p.clone(), session.not_saved(&p.id), saved)
                })
                .collect(),
        }
    }
}

fn on_keyboard_id(session: &Session) -> Option<ProfileId> {
    match session.on_keyboard() {
        OnKeyboard::Look(id) => Some(id.clone()),
        OnKeyboard::Preset { id, .. } => id.cloned(),
        OnKeyboard::Nothing => None,
    }
}

/// Brings `draft` to the look on the keyboard. `None`: it was there already. `Some(true)`: it is another look now,
/// or it lights differently.
fn follow(draft: &mut Option<Draft>, want: Option<(&Profile, &Profile)>) -> Option<bool> {
    let Some((saved, edited)) = want else {
        return draft.take().map(|_| true);
    };
    if let Some(d) = draft
        && d.saved() == saved
        && d.profile() == edited
    {
        return None;
    }
    let other = draft.as_ref().is_none_or(|d| {
        d.profile().id != edited.id
            || !same_light(d.profile(), edited)
            || !same_light(d.saved(), saved)
    });
    // The selected layer stays while the layers are those of the look it was chosen in.
    let selected = draft
        .as_ref()
        .filter(|d| d.profile().id == edited.id || d.profile().layers == edited.layers)
        .and_then(Draft::selected);
    *draft = Some(Draft::with_changes(saved.clone(), edited.clone(), selected));
    Some(other)
}

impl App {
    /// Runs `f` on the session and does what it answers. An edit still waiting for its tick goes in first.
    pub(crate) fn with_session(&self, f: impl FnOnce(&mut Session) -> Vec<Out>) {
        self.flush_edit();
        self.run_session(f);
    }

    /// [`App::with_session`] without the waiting edit: for the edit itself and for the clock.
    pub(super) fn run_session(&self, f: impl FnOnce(&mut Session) -> Vec<Out>) {
        let outs = f(&mut self.state.borrow_mut().session);
        for out in outs {
            match out {
                Out::Send(request, tag) => {
                    if changes_the_light(&tag) {
                        self.state.borrow_mut().gate.sent();
                    }
                    self.send(request, Tag::Look(tag));
                }
                Out::Notice(notice) => self.notice(notice),
                Out::Changed => self.sync_looks(),
            }
        }
        self.arm_draft_timer();
    }

    /// Writes the unsaved changes that are only in memory: before the GUI ends.
    pub fn flush_drafts(&self) {
        self.with_session(Session::close);
    }

    /// The session writes a draft a moment after the last edit.
    fn arm_draft_timer(&self) {
        let Some(at) = self.state.borrow().session.next_write() else {
            self.draft_timer.stop();
            return;
        };
        let weak = self.me.clone();
        let wait = at.saturating_duration_since(Instant::now());
        self.draft_timer
            .start(TimerMode::SingleShot, wait, move || {
                if let Some(app) = weak.upgrade() {
                    app.run_session(|s| s.tick(at));
                }
            });
    }

    fn sync_looks(&self) {
        let (draft, listed, device) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let seen = Seen::of(&s.session);
            let listed = seen != s.looks.seen;
            if listed {
                s.profiles = seen.looks.iter().map(|(p, ..)| p.clone()).collect();
                s.active = seen.on_keyboard.clone();
                s.looks.seen = seen;
            }
            let unmade = (s.draft.as_ref())
                .filter(|d| d.profile().id.as_str() == NEW_ID)
                .map(|d| d.profile().layers.clone());
            let draft = follow(&mut s.draft, s.session.editing());
            // The daemon has made the look and given it its id: it is the one that was on show.
            if let (Some(layers), Some(d)) = (unmade, &s.draft)
                && d.profile().layers == layers
            {
                s.customise.renamed(NEW_ID, &d.profile().id);
            }
            (draft, listed, s.selected.clone())
        };
        if let Some(other) = draft {
            if other {
                self.drop_edit_undo();
                self.pull_picker_from_layer();
            }
            self.draft_changed(other);
            if other && let Some(device) = device {
                self.request_frame(&device);
            }
        }
        if listed {
            self.tell(|area| area.profiles_changed(self));
        }
    }

    fn notice(&self, notice: Notice) {
        match notice {
            Notice::Kept { name, undo } => {
                let text = format!("{name} is in My looks now");
                if undo {
                    self.toast_with(&text, "Undo", |a| a.with_session(Session::undo_keep));
                } else {
                    self.toast(&text);
                }
            }
            Notice::ChangesUndone { name } => {
                self.toast_with(&format!("Undid the changes to {name}"), "Undo", |a| {
                    a.with_session(Session::restore_changes)
                })
            }
            Notice::Deleted { name } => {
                self.toast_with(&format!("Deleted {name}"), "Undo", |a| {
                    a.with_session(Session::undo_delete)
                });
            }
            Notice::ChangedElsewhere { name } => self.toast(&format!(
                "{name} was changed elsewhere. Save will make a new look."
            )),
            Notice::DeletedElsewhere { name } => self.toast(&format!(
                "A look was deleted elsewhere. Your unsaved changes are now {name}."
            )),
            Notice::SavedAsNew { name } => {
                self.toast(&format!("Saved as {name}. The newer look stays as it is."))
            }
            Notice::Recovered { name } => {
                self.toast(&format!("Your changes to a preset are now the look {name}."))
            }
            Notice::OnKeyboard { name, undo } => {
                let dark = self.state.borrow().light_off;
                let text = if dark {
                    format!("{name} is your look now. The light is off.")
                } else {
                    format!("{name} is on your keyboard")
                };
                if undo {
                    self.toast_with(&text, "Undo", |a| a.with_session(Session::undo_use));
                } else {
                    self.toast(&text);
                }
            }
            Notice::DraftNotWritten { name, why } => self.show_lasting(
                Lasting::DraftsNotWritten,
                &format!(
                    "Couldn't keep the changes to {name} on disk: {why}. Save them before you close."
                ),
            ),
            Notice::DraftsWritten => self.end_lasting(Lasting::DraftsNotWritten),
            Notice::DraftUnreadable { files } => {
                self.show_lasting(Lasting::DraftsUnreadable, &unreadable(&files))
            }
            Notice::NotConnected => {
                self.show_error("Lampkey is not running. Start it, then try again.")
            }
            Notice::Failed(why) => {
                log::warn!("{why}");
                self.show_error(&why);
            }
        }
    }
}

fn unreadable(files: &[String]) -> String {
    let (names, rest) = files.split_at(files.len().min(3));
    let mut names = names.join(", ");
    if !rest.is_empty() {
        names = format!("{names} and {} more", rest.len());
    }
    let kept = if files.len() == 1 {
        "The file is kept, renamed to .bad."
    } else {
        "The files are kept, renamed to .bad."
    };
    format!("Couldn't read the unsaved changes in {names}. {kept}")
}

/// The reply to these says when the daemon's frames are up to date again (`FrameGate`).
pub(super) fn changes_the_light(tag: &look::Tag) -> bool {
    matches!(
        tag,
        look::Tag::Use { .. } | look::Tag::Preview(_) | look::Tag::Revert
    )
}
