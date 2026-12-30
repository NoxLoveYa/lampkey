//! The shell of the window: which screen is on show, back and Esc, and the one message at the bottom (the kit's).

use led_core::DeviceId;
use slint::ComponentHandle;

use super::{App, area, area::on, stage};
use crate::{MainWindow, Nav, Screen, Shell, Tokens};

/// What a message that stays is about; a newer one of the same replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lasting {
    DraftsNotWritten,
    DraftsUnreadable,
}

impl Lasting {
    fn id(self) -> &'static str {
        match self {
            Lasting::DraftsNotWritten => "drafts-not-written",
            Lasting::DraftsUnreadable => "drafts-unreadable",
        }
    }
}

#[derive(Default)]
pub(crate) struct ShellState {
    /// A dialog is open.
    pub veiled: bool,
    pub reduced_motion: bool,
}

impl App {
    pub(super) fn wire_shell(&self, window: &MainWindow) {
        let nav = window.global::<Nav<'_>>();
        on!(self, nav, on_go, |a, screen| a.go(screen));
        on!(self, nav, on_opened, |a, screen| a.screen_changed(screen));
        let shell = window.global::<Shell<'_>>();
        on!(self, shell, on_back, |a| a.back_clicked());
        on!(self, shell, on_escape, |a| a.escape());
        on!(self, shell, on_save, |a| a.save_profile());
        on!(self, shell, on_veiled, |a, on| a.set_veiled(on));
        on!(self, shell, on_theme_changed, |a| a.theme_changed());
        stage::wire(self, window);
        self.wire_covers(window);
    }

    // ---- Screens ----

    /// Shows `screen`.
    pub(crate) fn go(&self, screen: Screen) {
        if let Some(window) = self.window.upgrade() {
            window.global::<Nav<'_>>().set_screen(screen);
        }
        self.screen_changed(screen);
    }

    pub(crate) fn back(&self) {
        let screen = self.state.borrow().screen;
        if let Some(parent) = area::of(screen).parent(self, screen) {
            self.go(parent);
        }
    }

    fn back_clicked(&self) {
        let screen = self.state.borrow().screen;
        if !area::of(screen).back(self) {
            self.back();
        }
    }

    /// Esc: what is open on the screen closes first, then the screen itself.
    pub(crate) fn escape(&self) {
        let screen = self.state.borrow().screen;
        if !area::of(screen).escape(self) {
            self.back();
        }
    }

    /// Another screen is on show, through [`App::go`] or because Slint set it.
    fn screen_changed(&self, screen: Screen) {
        let from = {
            let mut s = self.state.borrow_mut();
            let from = std::mem::replace(&mut s.screen, screen);
            if from == screen {
                return;
            }
            from
        };
        self.close_card_menu();
        area::of(from).closed(self, screen);
        area::of(screen).opened(self, from);
        self.forget_covers_off(screen);
        self.refresh_stage();
    }

    /// The window was minimised or restored: a window nobody sees needs no frames, and no animation.
    pub fn set_window_visible(&self, visible: bool) {
        log::debug!("window visible: {visible}");
        self.state.borrow_mut().window_visible = visible;
        self.refresh_stage();
    }

    /// A dialog is open or closed: the pictures under its veil rest.
    fn set_veiled(&self, veiled: bool) {
        self.state.borrow_mut().shell.veiled = veiled;
        if veiled {
            self.end_profile_message();
        }
        self.refresh_stage();
    }

    /// The OS setting for animations can change while the app runs: the window reads it again when it gets focus.
    pub fn refresh_reduced_motion(&self) {
        let reduced = self.host.reduced_motion();
        if let Some(window) = self.window.upgrade() {
            window.global::<Tokens<'_>>().set_reduced_motion(reduced);
        }
        let before = std::mem::replace(&mut self.state.borrow_mut().shell.reduced_motion, reduced);
        if before != reduced {
            self.refresh_stage();
            self.redraw_covers();
        }
    }

    /// Every picture has colours of the theme.
    fn theme_changed(&self) {
        self.draw_stage();
        self.redraw_covers();
    }

    // ---- The message at the bottom ----

    /// Says that something is done.
    pub(crate) fn toast(&self, text: &str) {
        self.kit.toast(text);
    }

    /// The same with a button: `self.toast_with("Deleted Work", "Undo", move |app| app.restore(work))`.
    pub(crate) fn toast_with(&self, text: &str, label: &str, action: impl FnOnce(&App) + 'static) {
        self.switch_undo.take();
        self.kit.toast_with(text, label, self.later(action));
    }

    /// "Undo" for an edit of the draft. Call it after [`App::edited`]: it ends with the next edit, a save, a revert or
    /// another look, so `undo` always finds the draft as the edit left it.
    pub(crate) fn toast_undo_edit(&self, text: &str, undo: impl FnOnce(&App) + 'static) {
        self.switch_undo.take();
        self.kit.toast_undo(text, self.later(undo));
    }

    /// "Undo" for a switch change of `device`: it ends when the daemon refuses that change, or another one is sent to
    /// the board.
    pub(crate) fn toast_undo_switch(
        &self,
        device: DeviceId,
        text: &str,
        undo: impl FnOnce(&App) + 'static,
    ) {
        // `toast_undo` alone would keep a plain message on screen to come back after this one.
        self.kit.toast_with(text, "Undo", || {});
        self.kit.toast_undo(text, self.later(undo));
        self.switch_undo.replace(Some(device));
    }

    /// The kit has one mark for every Undo, but only the newest button of a message lives on: `switch_undo` says
    /// whose it is, so that a switch change and an edit of the draft end only their own.
    pub(crate) fn drop_switch_undo(&self, device: &DeviceId) {
        if self
            .switch_undo
            .borrow_mut()
            .take_if(|d| d == device)
            .is_some()
        {
            self.kit.drop_undo();
        }
    }

    /// A button of a message holds no `App`: the window keeps the message, and the app may be gone before it.
    fn later(&self, action: impl FnOnce(&App) + 'static) -> impl FnOnce() + 'static {
        let weak = self.me.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                action(&app);
            }
        }
    }

    /// Says calmly what went wrong. It goes after a while, or with the next request that works.
    pub(crate) fn show_error(&self, text: &str) {
        self.kit.error(text);
    }

    /// An error that stays until its "Close" button, or [`App::end_lasting`].
    pub(crate) fn show_lasting(&self, about: Lasting, text: &str) {
        self.kit.show_lasting(about.id(), text);
    }

    pub(crate) fn end_lasting(&self, about: Lasting) {
        self.kit.end_lasting(about.id());
    }

    pub(crate) fn dismiss_error(&self) {
        self.kit.dismiss_error();
    }

    /// The draft is another one now: the "Undo" of an edit has nothing to undo any more.
    pub(crate) fn drop_edit_undo(&self) {
        if self.switch_undo.borrow().is_none() {
            self.kit.drop_undo();
        }
    }

    // ---- Lines above the screens ----

    /// The tray app that runs is another version.
    pub(crate) fn notice_restart(&self, text: &str) {
        if let Some(window) = self.window.upgrade() {
            self.notices.restart(&window, text);
        }
    }
}
