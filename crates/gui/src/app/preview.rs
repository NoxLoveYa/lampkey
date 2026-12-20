//! The live preview: the draft goes to the daemon while Apply live is on, and the daemon's frames and held keys
//! come back to the canvas while Lighting is on screen.

use std::collections::BTreeSet;

use led_core::{DeviceId, Frame, KeyId, device::Topic, ipc::Request};

use super::{App, PREVIEW_TICK, Tag};
use crate::Screen;

impl App {
    /// What the window shows changed (Slint tells on every screen switch).
    pub(crate) fn screen_changed(&self, screen: Screen) {
        self.state.borrow_mut().screen = screen;
        self.presets_screen_changed(screen);
        self.cancel_pick();
        self.update_preview_subscription();
        self.update_anim();
    }

    /// The window was minimized or restored: a window nobody sees needs no frames, and no animation.
    pub fn set_window_visible(&self, visible: bool) {
        log::debug!("window visible: {visible}");
        self.state.borrow_mut().window_visible = visible;
        self.update_preview_subscription();
        self.update_anim();
    }

    /// The OS setting for animations can change while the app runs: the window reads it again when it gets focus.
    pub fn refresh_reduced_motion(&self) {
        let reduced = self.host.reduced_motion();
        self.with_model(|m| m.set_reduced_motion(reduced));
    }

    /// The play/pause button over the canvas: while paused the canvas keeps its last frame (the keyboard itself is
    /// not touched). Resuming asks for a fresh frame.
    pub(crate) fn toggle_preview(&self) {
        let (paused, device) = {
            let mut s = self.state.borrow_mut();
            s.preview_paused = !s.preview_paused;
            (s.preview_paused, s.selected.clone())
        };
        self.with_model(|m| m.set_preview_paused(paused));
        if let (false, Some(device)) = (paused, device) {
            self.request_frame(&device);
        }
    }

    /// Subscribes to `Topic::Preview` while Lighting is visible, and only then.
    pub(crate) fn update_preview_subscription(&self) {
        let (want, have, device) = {
            let s = self.state.borrow();
            (
                s.screen == Screen::Lighting && s.window_visible,
                s.preview_on,
                s.selected.clone(),
            )
        };
        if want == have {
            return;
        }
        self.state.borrow_mut().preview_on = want;
        if want {
            self.send(Request::Subscribe(Topic::Preview), Tag::Subscribe);
            // The daemon sends a frame when something changes; this is the one to start from.
            if let Some(device) = device {
                self.request_frame(&device);
            }
        } else {
            self.send(Request::Unsubscribe(Topic::Preview), Tag::Unsubscribe);
            self.state.borrow_mut().down.clear();
            self.refresh_keys();
        }
    }

    /// Apply live: on sends the draft as it is now, off leaves the keyboard on what it shows.
    pub(crate) fn set_apply_live(&self, on: bool) {
        self.state.borrow_mut().apply_live = on;
        self.with_model(|m| m.set_apply_live(on));
        if on {
            self.schedule_preview();
        }
    }

    /// The draft changed: send it on the next tick (one request for a whole slider drag).
    pub(crate) fn schedule_preview(&self) {
        let arm = {
            let mut s = self.state.borrow_mut();
            s.apply_live && s.draft.is_some() && s.outbox.edit()
        };
        if arm {
            let weak = self.me.clone();
            self.preview_timer
                .start(slint::TimerMode::SingleShot, PREVIEW_TICK, move || {
                    if let Some(app) = weak.upgrade() {
                        app.flush_preview();
                    }
                });
        }
    }

    /// Sends the draft as the daemon's preview.
    #[doc(hidden)]
    pub fn flush_preview(&self) {
        let profile = {
            let mut s = self.state.borrow_mut();
            if !s.outbox.take() || !s.apply_live {
                return;
            }
            let Some(draft) = &s.draft else { return };
            let profile = draft.profile().clone();
            s.gate.sent();
            // What the keyboard shows from now on: Try on keyboard gives exactly this back.
            s.presets.shown = Some(profile.clone());
            profile
        };
        self.send(Request::PreviewProfile(profile), Tag::Preview);
    }

    /// Edits not yet sent are forgotten: the draft they belong to ended (saved, reverted, switched away). The
    /// daemon's preview ends with it, so the keyboard shows the saved profile again.
    pub(crate) fn drop_pending_preview(&self) {
        self.preview_timer.stop();
        let mut s = self.state.borrow_mut();
        s.outbox.drop_pending();
        s.presets.shown = None;
    }

    /// A `Topic::Preview` event: the keys held, and the frame the profile renders when it may replace the canvas.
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
        // The daemon sends a frame when anything differs, but the canvas may already show it (a paint, a repeat).
        if changed {
            self.refresh_keys();
        }
    }
}
