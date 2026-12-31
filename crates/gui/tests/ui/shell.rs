//! The shell: every screen opens at its place, and Esc and the back button lead to the right one.

use std::{cell::Cell, rc::Rc};

use gui::{LayersUi, Screen};
use slint::{CloseRequestResponse, ComponentHandle as _, platform::Key};

use crate::support::{
    StubHost, click, daemon::Ctx, error, go, nav, press_key, resize, set_scale, settle, shell,
    shot_both,
};

const SCREENS: [(Screen, &str, Option<Screen>); 13] = [
    (Screen::Lighting, "lighting", None),
    (Screen::Presets, "presets", None),
    (Screen::Looks, "looks", None),
    (Screen::Settings, "settings", None),
    (Screen::About, "about", Some(Screen::Settings)),
    (Screen::Customise, "customise", Some(Screen::Lighting)),
    (Screen::Keys, "keys", Some(Screen::Customise)),
    (Screen::Layers, "layers", Some(Screen::Customise)),
    (Screen::Picker, "picker", Some(Screen::Customise)),
    (Screen::Preset, "preset", Some(Screen::Presets)),
    (Screen::Match, "match", Some(Screen::Preset)),
    (Screen::Share, "share", Some(Screen::Looks)),
    (Screen::Keyboard, "keyboard", Some(Screen::Lighting)),
];

#[test]
fn esc_and_back_lead_to_the_parent_of_a_screen() {
    let c = Ctx::on(Screen::Lighting);
    let (shell, nav) = (shell(&c.window), nav(&c.window));
    for (screen, name, parent) in SCREENS {
        for back in [false, true] {
            go(&c.window, screen);
            settle();
            assert_eq!(nav.get_screen(), screen);
            if back {
                shell.invoke_back();
            } else {
                shell.invoke_escape();
            }
            assert_eq!(nav.get_screen(), parent.unwrap_or(screen), "{name}");
        }
    }
    // The real key, with nothing on the screen in focus.
    go(&c.window, Screen::About);
    settle();
    press_key(&c.window, Key::Escape);
    assert_eq!(nav.get_screen(), Screen::Settings);
}

#[test]
fn every_screen_opens_in_both_sizes_and_themes() {
    let c = Ctx::on(Screen::Lighting);
    for (width, height) in [(1100, 700), (900, 600)] {
        resize(width, height);
        for (screen, name, _) in SCREENS {
            go(&c.window, screen);
            c.pump();
            shot_both(&format!("shell-{name}-{width}x{height}"), &c.window);
        }
    }
}

#[test]
fn the_bar_is_sharp_at_150_percent() {
    let c = Ctx::on(Screen::Settings);
    set_scale(1.5);
    settle();
    shot_both("shell-settings-1100x700-at-1.5", &c.window);
}

/// A draft of the look on the keyboard is previewed at the start, and the answer to that dismisses passing errors.
#[test]
fn a_broken_draft_is_told_until_it_is_closed() {
    let host = Rc::new(StubHost::default());
    {
        let c = Ctx::with_host(host.clone());
        c.pump();
        go(&c.window, Screen::Layers);
        c.pump();
        c.window.global::<LayersUi>().invoke_eye(0);
        c.pump();
        c.app.flush_drafts();
    }
    let drafts = host.dir.path().join("data/drafts");
    std::fs::write(drafts.join("work.json"), "{ half").unwrap();
    let c = Ctx::with_host(host);
    c.pump();
    assert!(error(&c.window).contains("work.json"));
    // Its button closes it.
    assert_eq!(shell(&c.window).get_toast_action(), "Close");
    shell(&c.window).invoke_toast_clicked();
    assert_eq!(error(&c.window), "");
}

/// The close button of the window asks like Alt+F4 does, so whoever wants a say in it has one.
#[test]
fn the_close_button_asks_the_window_to_close() {
    let c = Ctx::on(Screen::Lighting);
    let asked = Rc::new(Cell::new(0));
    let count = asked.clone();
    c.window.window().on_close_requested(move || {
        count.set(count.get() + 1);
        CloseRequestResponse::KeepWindowShown
    });
    click(&c.window, (1078.0, 26.0));
    assert_eq!(asked.get(), 1);
}
