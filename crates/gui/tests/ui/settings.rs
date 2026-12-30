//! Settings and About.

use std::time::Instant;

use crate::support::{
    click, daemon::Ctx, go, nav, press_key, render, resize, settle, shell, shot, shot_both, wheel,
};
use gui::{Screen, SettingsDialog, SettingsUi};
use led_core::{
    Settings,
    device::Topic,
    ipc::Request,
    settings::{LogLevel, OnExit, SleepEffect, Theme},
};
use slint::{ComponentHandle, Model as _, platform::Key};

fn ui(c: &Ctx) -> SettingsUi<'_> {
    c.window.global()
}

/// "Set times", with the keys: the button before the switch of the sleep mode.
fn sleep_times(c: &Ctx) {
    for _ in 0..7 {
        press_key(&c.window, Key::Tab);
    }
    press_key(&c.window, Key::Return);
    settle();
}

#[test]
fn a_brightness_moved_just_before_the_window_closes_is_sent() {
    let c = Ctx::on(Screen::Settings);
    c.pump();
    ui(&c).invoke_brightness_edited(0.4);
    c.app.keep_edits();
    let sent = c.take();
    assert!(
        sent.iter().any(
            |(r, _)| matches!(r, Request::SetSettings(s) if (s.brightness - 0.4).abs() < 0.01)
        ),
        "lost: {sent:?}"
    );
}

#[test]
fn every_setting_goes_to_the_daemon() {
    let c = Ctx::on(Screen::Lighting);
    let window = &c.window;
    // ---- Settings ----
    go(window, Screen::Settings);
    let log = c.pump();
    assert!(
        log.contains(&Request::Unsubscribe(Topic::Preview)),
        "no frames while Lighting is hidden: {log:?}"
    );
    shot_both("settings", window);
    // The times can be set before the sleep mode is turned on, and setting them does not turn it on.
    assert!(!ui(&c).get_sleep());
    sleep_times(&c);
    assert_eq!(ui(&c).get_dialog(), SettingsDialog::Sleep);
    ui(&c).invoke_dim_picked(3);
    press_key(window, Key::Escape);
    c.pump();
    let s = c.fake.borrow().settings.clone();
    assert_eq!((s.sleep, s.dim_after), (false, 5));
    let ui = ui(&c);
    assert!(ui.get_login_available());
    ui.invoke_login_toggled(true);
    assert!(c.host.autostart.get() && ui.get_login());
    ui.invoke_fps_picked(2);
    assert_eq!(ui.get_fps(), 2, "the control shows the pick at once");
    ui.invoke_rest_toggled(false);
    ui.invoke_exit_picked(1);
    ui.invoke_sleep_toggled(true);
    ui.invoke_dim_picked(2);
    ui.invoke_off_picked(5);
    ui.invoke_effect_picked(3);
    assert_eq!(ui.get_effect(), 3);
    assert!(!ui.get_wake_mouse() && !ui.get_wake_screen() && ui.get_wake_unlock());
    ui.invoke_wake_mouse_toggled(true);
    ui.invoke_wake_screen_toggled(true);
    ui.invoke_wake_unlock_toggled(false);
    assert!(ui.get_wake_mouse() && ui.get_wake_screen() && !ui.get_wake_unlock());
    assert_eq!((ui.get_sleep(), ui.get_dim(), ui.get_off()), (true, 2, 5));
    ui.set_dialog(SettingsDialog::Sleep);
    settle();
    shot_both("settings-sleep", window);
    resize(900, 600);
    shot_both("settings-sleep-900x600", window);
    resize(1100, 700);
    press_key(window, Key::Escape);
    assert_eq!(ui.get_dialog(), SettingsDialog::None);
    ui.invoke_fn_layer_toggled(true);
    assert!(ui.get_fn_layer());
    ui.invoke_caps_light_toggled(true);
    assert!(ui.get_caps_light());
    ui.invoke_caps_colour_edited(slint::Color::from_rgb_u8(0, 200, 255));
    ui.invoke_lock_light_toggled(true);
    ui.invoke_profile_light_toggled(true);
    assert!(ui.get_lock_light() && ui.get_profile_light());
    ui.invoke_lock_colour_edited(slint::Color::from_rgb_u8(255, 90, 0));
    ui.invoke_log_picked(3);
    assert_eq!(
        (ui.get_exit(), ui.get_log().as_str()),
        (1, "Debug"),
        "the other controls show their pick too"
    );
    assert!(ui.get_logs().row_data(3).unwrap().checked);
    ui.invoke_updates_toggled(false);
    assert!(!ui.get_rest() && !ui.get_updates());
    ui.invoke_brightness_edited(0.4);
    ui.invoke_brightness_edited(0.6);
    let log = c.pump();
    assert_eq!(ui.get_brightness_text(), "60%");
    let first_fps = log.iter().find_map(|r| match r {
        Request::SetSettings(s) => Some(s.fps_cap),
        _ => None,
    });
    assert_eq!(first_fps, Some(60), "the pick goes out at once, not later");
    let s = c.fake.borrow().settings.clone();
    assert_eq!((s.sleep, s.dim_after, s.off_after), (true, 2, 15));
    assert_eq!(s.sleep_effect, SleepEffect::Key);
    assert!(s.wake_mouse && s.wake_screen && !s.wake_unlock);
    assert!(s.fn_layer && s.caps_light);
    assert_eq!(s.caps_color, led_core::Rgb::new(0, 200, 255));
    assert!(s.lock_light && s.profile_light);
    assert_eq!(s.lock_color, led_core::Rgb::new(255, 90, 0));
    assert_eq!(
        (
            s.fps_cap,
            s.pause_when_locked,
            s.on_exit,
            s.log_level,
            s.check_sdk_updates
        ),
        (60, false, OnExit::Keep, LogLevel::Debug, false)
    );
    assert!(
        (s.brightness - 0.6).abs() < 0.01,
        "the slider rests, then one value goes out"
    );
    assert_eq!(
        log.iter()
            .filter(|r| matches!(r, Request::SetSettings(s) if (s.brightness - 0.6).abs() < 0.01))
            .count(),
        1
    );
    ui.invoke_theme_picked(1);
    c.pump();
    assert!(!c.window.global::<gui::Tokens>().get_dark());
    assert_eq!(ui.get_theme(), 1);
    assert_eq!(c.fake.borrow().settings.theme, Theme::Light);
    ui.invoke_open_data_folder();
    assert_eq!(c.host.opened.borrow().len(), 1);

    // Reset asks first. The slider was moved by hand: it still follows.
    ui.set_dialog(SettingsDialog::Reset);
    settle();
    shot("settings-reset-light");
    press_key(window, Key::Escape);
    assert_eq!(ui.get_dialog(), SettingsDialog::None);
    assert!(c.pump().is_empty(), "Esc changes nothing");
    ui.set_dialog(SettingsDialog::Reset);
    settle();
    press_key(window, Key::Return);
    c.pump();
    assert_eq!(c.fake.borrow().settings, Settings::default());
    let tokens = c.window.global::<gui::Tokens>();
    assert!(tokens.get_dark(), "the default theme is dark");
    assert_eq!((ui.get_fps(), ui.get_theme()), (1, 0));
    assert_eq!(ui.get_brightness(), Settings::default().brightness);
    assert_eq!(
        shell(window).get_toast_text(),
        "Settings are back to the start"
    );

    // Back on Lighting the preview resumes.
    go(window, Screen::Lighting);
    let log = c.pump();
    assert!(log.contains(&Request::Subscribe(Topic::Preview)));
}

/// The two sides of the page: the arrows go from one to the other.
#[test]
fn about_is_beside_settings() {
    let c = Ctx::on(Screen::Settings);
    let window = &c.window;
    press_key(window, Key::RightArrow);
    press_key(window, Key::Return);
    assert_eq!(nav(window).get_screen(), Screen::About);
    settle();
    shot_both("about", window);
    press_key(window, Key::LeftArrow);
    press_key(window, Key::Return);
    assert_eq!(nav(window).get_screen(), Screen::Settings);
}

#[test]
fn the_licences_are_a_page_of_about() {
    let c = Ctx::on(Screen::About);
    let window = &c.window;
    settle();
    press_key(window, Key::Tab);
    press_key(window, Key::Return);
    assert_eq!(nav(window).get_screen(), Screen::Licences);
    settle();
    shot_both("licences", window);
    press_key(window, Key::Escape);
    assert_eq!(nav(window).get_screen(), Screen::About);
}

#[test]
fn the_page_shows_the_notices_of_this_build() {
    let c = Ctx::on(Screen::About);
    settle();
    let opening = Instant::now();
    go(&c.window, Screen::Licences);
    render();
    // For a person, with `--release -- --nocapture`: nothing hangs on the time.
    eprintln!("the licences opened in {:?}", opening.elapsed());
    let lines: Vec<_> = ui(&c).get_licence_lines().iter().collect();
    for name in ["Slint", "Hanken Grotesk"] {
        assert!(lines.iter().any(|l| l.heading && l.text == name), "{name}");
    }
    assert!(
        lines
            .iter()
            .any(|l| l.text.starts_with("- serde ") && l.text.contains("(https://crates.io/")),
        "a library"
    );
}

/// The text comes from one callback, and the keys read it to its end.
#[test]
fn the_licences_are_read_with_the_keys() {
    let c = Ctx::on(Screen::About);
    let window = &c.window;
    let text =
        "WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.\n";
    ui(&c).on_licence_text(move || format!("# A library\nMIT\n\n{}", text.repeat(400)).into());
    go(window, Screen::Licences);
    assert_eq!(ui(&c).get_licence_lines().row_count(), 403);
    settle();
    press_key(window, Key::UpArrow);
    settle();
    let top = render();
    let same = |other: &str| assert!(top.as_bytes() == render().as_bytes(), "{other}");
    press_key(window, Key::DownArrow);
    settle();
    assert!(top.as_bytes() != render().as_bytes(), "an arrow scrolls");
    resize(900, 600);
    settle();
    press_key(window, Key::End);
    shot_both("licences-end-900x600", window);
    press_key(window, Key::Home);
    resize(1100, 700);
    settle();
    same("Home is the start");
    press_key(window, Key::PageDown);
    press_key(window, Key::PageUp);
    settle();
    same("a page down and up again");
    shell(window).invoke_back();
    assert_eq!(nav(window).get_screen(), Screen::About);
}

#[test]
fn both_pages_fit_the_smallest_window() {
    let c = Ctx::on(Screen::Settings);
    resize(900, 600);
    shot_both("settings-900x600", &c.window);
    // Tab brings the row it leads to into view, down to the last one and back to the first.
    let place = || ui(&c).get_place();
    assert_eq!(place(), 0.0);
    for _ in 0..10 {
        press_key(&c.window, Key::Tab);
    }
    settle();
    assert!(place() < -150.0, "{}", place());
    shot("settings-end-900x600-dark");
    // On to the switch of the profile changes, the last of the keys, and the note under it.
    for _ in 0..3 {
        press_key(&c.window, Key::Tab);
    }
    wheel(&c.window, -2000.0);
    shot_both("settings-keys-900x600", &c.window);
    resize(1100, 700);
    wheel(&c.window, -2000.0);
    shot_both("settings-keys", &c.window);
    wheel(&c.window, 2000.0);
    resize(900, 600);
    for _ in 0..3 {
        press_key(&c.window, Key::Backtab);
    }
    for _ in 0..9 {
        press_key(&c.window, Key::Backtab);
    }
    settle();
    assert_eq!(place(), 0.0);
    go(&c.window, Screen::About);
    shot_both("about-900x600", &c.window);
}

#[test]
fn what_cannot_be_used_is_disabled() {
    let c = Ctx::on(Screen::Settings);
    let ui = ui(&c);
    ui.set_login_available(false);
    ui.set_data_folder("".into());
    shot_both("settings-disabled", &c.window);
    // The switch takes no click.
    click(&c.window, (562.0, 270.0));
    assert!(!c.host.autostart.get() && !ui.get_login());
    ui.set_login_available(true);
    click(&c.window, (562.0, 270.0));
    assert!(
        c.host.autostart.get(),
        "the same click works when it can be used"
    );
}
