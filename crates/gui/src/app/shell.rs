//! The shell of the window: which screen is on show, back and Esc, and the one message at the bottom.

use std::{cell::RefMut, time::Duration};

use slint::{ComponentHandle, SharedString, TimerMode};

use super::{App, State, area, area::on, stage};
use crate::{MainWindow, Screen, Shell, Tokens};

/// How long a message stays; one with a button or an error longer, so there is time to read it and decide.
const TOAST_TIME: Duration = Duration::from_secs(5);
const TOAST_LONG: Duration = Duration::from_secs(8);

type Action = Box<dyn FnOnce(&App)>;

pub(crate) struct Toast {
    text: String,
    /// The button and what it does.
    action: Option<(&'static str, Action)>,
    error: bool,
    /// Its button undoes the last edit of the draft: the next edit ends it.
    undoes_edit: bool,
}

pub(crate) struct ShellState {
    came_from: Screen,
    /// A dialog is open.
    pub veiled: bool,
    pub reduced_motion: bool,
    toast: Option<Toast>,
    /// Shown when `toast` ends.
    waiting: Option<Toast>,
}

impl Default for ShellState {
    fn default() -> Self {
        Self {
            came_from: Screen::Lighting,
            veiled: false,
            reduced_motion: false,
            toast: None,
            waiting: None,
        }
    }
}

impl App {
    pub(super) fn wire_shell(&self, window: &MainWindow) {
        let shell = window.global::<Shell<'_>>();
        on!(self, shell, on_go, |a, screen| a.go(screen));
        on!(self, shell, on_back, |a| a.back_clicked());
        on!(self, shell, on_escape, |a| a.escape());
        on!(self, shell, on_save, |a| a.save_profile());
        on!(self, shell, on_opened, |a, screen| a.screen_changed(screen));
        on!(self, shell, on_veiled, |a, on| a.set_veiled(on));
        on!(self, shell, on_theme_changed, |a| a.theme_changed());
        on!(self, shell, on_toast_clicked, |a| a.toast_clicked());
        stage::wire(self, window);
        self.wire_covers(window);
    }

    // ---- Screens ----

    /// Shows `screen`.
    pub(crate) fn go(&self, screen: Screen) {
        if let Some(window) = self.window.upgrade() {
            window.global::<Shell<'_>>().set_screen(screen);
        }
        self.screen_changed(screen);
    }

    /// The screen that was on show before this one.
    #[allow(dead_code, reason = "for screens that open from more than one place")]
    pub(crate) fn came_from(&self) -> Screen {
        self.state.borrow().shell.came_from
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
            s.shell.came_from = from;
            from
        };
        area::of(from).closed(self, screen);
        area::of(screen).opened(self, from);
        self.forget_covers_off(screen);
        self.refresh_stage();
        self.update_anim();
    }

    /// The window was minimised or restored: a window nobody sees needs no frames, and no animation.
    pub fn set_window_visible(&self, visible: bool) {
        log::debug!("window visible: {visible}");
        self.state.borrow_mut().window_visible = visible;
        self.refresh_stage();
        self.update_anim();
    }

    /// A dialog is open or closed: the pictures under its veil rest.
    fn set_veiled(&self, veiled: bool) {
        self.state.borrow_mut().shell.veiled = veiled;
        self.refresh_stage();
        self.update_anim();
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
            self.update_anim();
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
        self.show_toast(text, None, false, false);
    }

    /// The same with a button: `self.toast_with("Deleted Work", "Undo", move |app| app.restore(work))`.
    pub(crate) fn toast_with(
        &self,
        text: &str,
        label: &'static str,
        action: impl FnOnce(&App) + 'static,
    ) {
        self.show_toast(text, Some((label, Box::new(action))), false, false);
    }

    /// "Undo" for an edit of the draft. Call it after [`App::edited`]: it ends with the next edit, a save, a revert or
    /// another look, so `undo` always finds the draft as the edit left it.
    pub(crate) fn toast_undo_edit(&self, text: &str, undo: impl FnOnce(&App) + 'static) {
        self.show_toast(text, Some(("Undo", Box::new(undo))), false, true);
    }

    /// Says calmly what went wrong. It goes after a while, or with the next request that works.
    pub(crate) fn show_error(&self, text: &str) {
        self.show_toast(text, None, true, false);
    }

    /// The newest message is shown; only an error on screen keeps its time, and one message waits behind it.
    fn show_toast(
        &self,
        text: &str,
        action: Option<(&'static str, Action)>,
        error: bool,
        undoes_edit: bool,
    ) {
        let new = Toast {
            text: text.to_owned(),
            action,
            error,
            undoes_edit,
        };
        {
            let mut shell = self.shell();
            match shell.toast.take() {
                Some(old) if old.error && !new.error => {
                    shell.toast = Some(old);
                    shell.waiting = Some(new);
                    return;
                }
                // The Undo of an edit goes first; what the edit itself said waits behind it.
                Some(old) if new.undoes_edit && !old.error && old.action.is_none() => {
                    shell.waiting = Some(old);
                }
                // An error must not take an Undo away.
                Some(old) if new.error && old.action.is_some() => shell.waiting = Some(old),
                _ => {}
            }
            shell.toast = Some(new);
        }
        self.sync_toast();
    }

    fn shell(&self) -> RefMut<'_, ShellState> {
        RefMut::map(self.state.borrow_mut(), |s: &mut State| &mut s.shell)
    }

    /// Writes the message into the window and starts its time.
    fn sync_toast(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let global = window.global::<Shell<'_>>();
        let shell = self.shell();
        let Some(toast) = &shell.toast else {
            // Its text stays while it fades.
            global.set_toast_open(false);
            self.toast_timer.stop();
            return;
        };
        global.set_toast_text(toast.text.as_str().into());
        global.set_toast_action(SharedString::from(
            toast.action.as_ref().map_or("", |(label, _)| label),
        ));
        global.set_toast_error(toast.error);
        global.set_toast_open(true);
        let time = if toast.error || toast.action.is_some() {
            TOAST_LONG
        } else {
            TOAST_TIME
        };
        let weak = self.me.clone();
        self.toast_timer
            .start(TimerMode::SingleShot, time, move || {
                if let Some(app) = weak.upgrade() {
                    app.end_toast();
                }
            });
    }

    /// The message goes; the one that waits comes.
    fn end_toast(&self) -> Option<Toast> {
        let ended = {
            let mut shell = self.shell();
            let next = shell.waiting.take();
            std::mem::replace(&mut shell.toast, next)
        };
        self.sync_toast();
        ended
    }

    fn toast_clicked(&self) {
        if self
            .shell()
            .toast
            .as_ref()
            .is_none_or(|t| t.action.is_none())
        {
            return;
        }
        if let Some((_, action)) = self.end_toast().and_then(|t| t.action) {
            action(self);
        }
    }

    pub(crate) fn dismiss_error(&self) {
        if self.shell().toast.as_ref().is_some_and(|t| t.error) {
            self.end_toast();
        }
    }

    /// The draft is another one now: the "Undo" of an edit has nothing to undo any more.
    pub(crate) fn drop_edit_undo(&self) {
        let undoes = |t: &Toast| t.undoes_edit;
        self.shell().waiting.take_if(|t| undoes(t));
        if self.shell().toast.as_ref().is_some_and(undoes) {
            self.end_toast();
        }
    }
}
