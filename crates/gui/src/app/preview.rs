//! The live preview: the draft goes to the daemon while Apply live is on, and the daemon's frames and held keys
//! come back to the stage while it shows the keyboard live.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

use led_core::{BoardProfile, DeviceId, Frame, KeyId, device::Topic, ipc::Request};

use super::{App, PREVIEW_TICK, Tag};

impl App {
    /// The play/pause button of the stage: while paused the stage keeps its last frame (the keyboard itself is
    /// not touched). Resuming asks for a fresh frame.
    pub(crate) fn toggle_preview(&self) {
        let (paused, device) = {
            let mut s = self.state.borrow_mut();
            s.preview_paused = !s.preview_paused;
            (s.preview_paused, s.selected.clone())
        };
        if let (false, Some(device)) = (paused, device) {
            self.request_frame(&device);
        }
    }

    /// Subscribes to `Topic::Preview` while the stage shows the keyboard live, and only then, and asks for the labels
    /// of that keyboard.
    pub(crate) fn update_preview_subscription(&self) {
        self.follow_preview();
        self.follow_labels();
    }

    fn follow_preview(&self) {
        let live = self.stage.borrow().shows_live();
        let (want, have, device) = {
            let s = self.state.borrow();
            (live && s.window_visible, s.preview_on, s.selected.clone())
        };
        if want == have {
            return;
        }
        self.state.borrow_mut().preview_on = want;
        if want {
            // The authored frame to start from, then the daemon's picture of the keyboard, which it sends on every
            // Subscribe: in this order, or the first would replace the second.
            if let Some(device) = device {
                self.send_get_frame(&device);
            }
            self.send(Request::Subscribe(Topic::Preview), Tag::Subscribe);
        } else {
            self.send(Request::Unsubscribe(Topic::Preview), Tag::Unsubscribe);
            self.state.borrow_mut().down.clear();
            self.frame_changed();
        }
    }

    /// Names the keyboard on the stage to the daemon when it is another one than before. The labels of the one before
    /// are not its labels.
    fn follow_labels(&self) {
        let device = {
            let mut s = self.state.borrow_mut();
            let device = s.selected.clone().filter(|_| s.preview_on);
            if s.labels_of == device {
                return;
            }
            s.labels.clear();
            s.labels_of.clone_from(&device);
            device
        };
        self.forget_profile();
        if let Some(device) = device {
            self.send(Request::ShowLabels { device }, Tag::Labels);
        }
    }

    /// The window is the active one again: the user may come from the vendor's app, with other keys.
    pub(crate) fn window_focused(&self) {
        let device = self.state.borrow().labels_of.clone();
        if let Some(device) = device {
            self.send(Request::ShowLabels { device }, Tag::Labels);
        }
    }

    /// `Event::Labels`: all there is for `device`.
    pub(crate) fn labels_arrived(
        &self,
        device: &DeviceId,
        labels: BTreeMap<KeyId, String>,
        profile: Option<BoardProfile>,
    ) {
        let redraw = {
            let mut s = self.state.borrow_mut();
            if s.labels_of.as_ref() != Some(device) {
                return;
            }
            let redraw = s.labels != labels;
            s.labels = labels;
            redraw
        };
        self.profile_arrived(profile);
        if redraw {
            self.frame_changed();
        }
    }

    /// Apply live: on sends the draft as it is now, off takes it back from the keyboard.
    pub(crate) fn set_apply_live(&self, on: bool) {
        self.state.borrow_mut().apply_live = on;
        self.with_session(|s| s.set_live(on));
    }

    /// The draft changed: the session gets it on the next tick (one preview for a whole burst of edits).
    pub(crate) fn schedule_edit(&self) {
        let arm = {
            let mut s = self.state.borrow_mut();
            s.draft.is_some() && s.outbox.edit()
        };
        if arm {
            let weak = self.me.clone();
            self.preview_timer
                .start(slint::TimerMode::SingleShot, PREVIEW_TICK, move || {
                    if let Some(app) = weak.upgrade() {
                        app.flush_edit();
                    }
                });
        }
    }

    /// Before the process ends: an edit that waits for its tick, drafts not yet written and a slider of the settings
    /// that has not rested yet go out now.
    pub fn keep_edits(&self) {
        self.flush_drafts();
        self.flush_settings();
    }

    /// Hands a waiting edit to the session, which shows it on the keyboard and keeps it.
    pub(crate) fn flush_edit(&self) {
        let profile = {
            let mut s = self.state.borrow_mut();
            if !s.outbox.take() {
                return;
            }
            s.draft.as_ref().map(|d| d.profile().clone())
        };
        self.preview_timer.stop();
        if let Some(profile) = profile {
            self.run_session(|s| s.edit(profile, Instant::now()));
        }
    }

    /// A `Topic::Preview` event: the keys held, and the frame the profile renders when it may replace the stage's.
    pub(crate) fn preview_arrived(&self, device: &DeviceId, frame: Frame, keys_down: Vec<KeyId>) {
        let changed = {
            let mut s = self.state.borrow_mut();
            if s.selected.as_ref() != Some(device) || s.preview_paused {
                return;
            }
            let dirty = s.draft.as_ref().is_some_and(|d| d.is_dirty());
            let apply_live = s.apply_live;
            let fits = s.layout.as_ref().is_some_and(|l| frame.fits(l));
            let mut changed = false;
            if fits && s.gate.accepts(apply_live, dirty) && s.frame.as_ref() != Some(&frame) {
                s.frame = Some(frame);
                changed = true;
            }
            let down: BTreeSet<KeyId> = keys_down.into_iter().collect();
            if s.down != down {
                s.down = down;
                changed = true;
            }
            changed
        };
        // The daemon sends a frame when anything differs, but the stage may already show it (a paint, a repeat).
        if changed {
            self.frame_changed();
        }
    }
}
