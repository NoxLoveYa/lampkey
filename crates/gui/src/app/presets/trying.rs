//! "Show it on my keyboard" (`docs/DESIGN.md` 5.8): the opened preset on the real keyboard for as long as its page is
//! open. `look::Session` holds the look in use and its changes meanwhile; here is what is shown and when it ends. The
//! wish stays while the person steps through the presets: each one shows as soon as its file is here.

use led_core::Profile;

use super::{App, Entry, on_keyboard};
use crate::{Screen, app::State, look::Session, presets::Fetch, roles};

#[derive(Default)]
pub(crate) struct Trying {
    /// The switch is on.
    wish: bool,
    /// What the session was given, by the key of its preset.
    shown: Option<(String, Profile)>,
}

/// How the switch of the opened preset stands.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Switch {
    pub on: bool,
    /// Why it can't be switched; empty when it can.
    pub why_not: &'static str,
    /// It shows once its file is here.
    pub waits: bool,
}

impl Trying {
    /// `entry` can be used by this Lampkey.
    pub(super) fn switch(&self, s: &State, entry: &Entry) -> Switch {
        let fetch = entry.online.as_ref().map(|r| &r.fetch);
        let missing = entry.preset().is_none();
        let why_not = if s.layout.is_none() {
            "No keyboard is connected"
        } else if s.light_off {
            "The light of your keyboard is off"
        } else if !s.session.can_try() {
            "Your look is still loading"
        } else if missing && matches!(fetch, Some(Fetch::Failed(_))) {
            "It could not be fetched"
        } else if missing && s.presets.online.offline() && fetch != Some(&Fetch::Cached) {
            "It is not on this computer yet"
        } else if !missing && content(s, entry).is_none() {
            "Your look is full: a look has at most 16 layers"
        } else {
            ""
        };
        Switch {
            on: self.wish && why_not.is_empty(),
            why_not,
            waits: missing,
        }
    }
}

/// The light `entry` has on the keyboard after "Use": without a base it lies on the look that is there. `None`: its
/// file is not here, or the look has no room for it.
fn content(s: &State, entry: &Entry) -> Option<Profile> {
    let preset = on_keyboard(entry.preset()?, s.layout.as_ref());
    if !roles::lies_over(&preset.layers) {
        let id = s.session.shown()?.id.clone();
        return Some(preset.profile(id));
    }
    let mut draft = s.draft.clone()?;
    draft
        .lay_over(&preset.layers)
        .then(|| draft.profile().clone())
}

impl App {
    pub(super) fn try_toggled(&self, on: bool) {
        self.state.borrow_mut().presets.trying.wish = on;
        self.follow_try();
        self.sync_detail();
    }

    /// Brings the keyboard to what the switch and the opened preset say. Call it whenever one of them, the file of the
    /// preset, the keyboard or the look in use may be another.
    pub(super) fn follow_try(&self) {
        let (now, want) = {
            let mut s = self.state.borrow_mut();
            // Another choice ended it: the switch goes off with it.
            if s.presets.trying.shown.is_some() && !s.session.trying() {
                s.presets.trying = Trying::default();
            }
            let s = &*s;
            let key = s.presets.selected.as_deref();
            let entry = key.filter(|_| s.screen == Screen::Preset);
            let entry = entry.and_then(|k| s.presets.entry(k));
            let want = entry.and_then(|entry| {
                let on = s.presets.trying.switch(s, entry).on;
                let content = content(s, entry).filter(|_| on)?;
                Some((entry.key.clone(), content))
            });
            (s.presets.trying.shown.clone(), want)
        };
        if now == want {
            return;
        }
        // Said first: the session tells of its change before it returns, and that leads here again.
        self.state
            .borrow_mut()
            .presets
            .trying
            .shown
            .clone_from(&want);
        match want {
            Some((_, content)) => self.with_session(|s| s.try_on(content)),
            None => self.with_session(Session::try_off),
        }
    }

    /// The page was left.
    pub(super) fn end_try(&self) {
        self.state.borrow_mut().presets.trying.wish = false;
        self.follow_try();
    }
}
