//! Settings and About.

use crate::support::{daemon::Ctx, go, shot_both};
use gui::{Prompt, Screen};
use led_core::{
    Settings,
    device::Topic,
    ipc::Request,
    settings::{LogLevel, OnExit, Theme},
};

#[test]
fn every_setting_goes_to_the_daemon() {
    let c = Ctx::on(Screen::Lighting);
    let (window, model) = (&c.window, c.model());
    // ---- Settings ----
    go(window, Screen::Settings);
    let log = c.pump();
    assert!(
        log.contains(&Request::Unsubscribe(Topic::Preview)),
        "no frames while Lighting is hidden: {log:?}"
    );
    shot_both("settings", window);
    model.invoke_login_toggled(true);
    assert!(c.host.autostart.get());
    model.invoke_fps_picked(2);
    assert_eq!(
        model.get_setting_fps(),
        2,
        "the control shows the pick at once"
    );
    model.invoke_pause_toggled(false);
    model.invoke_exit_picked(1);
    model.invoke_log_picked(3);
    assert_eq!(
        (model.get_setting_exit(), model.get_setting_log()),
        (1, 3),
        "the other segmented controls show their pick too"
    );
    model.invoke_updates_toggled(false);
    model.invoke_brightness_edited(0.4);
    model.invoke_brightness_edited(0.6);
    let log = c.pump();
    assert_eq!(model.get_setting_brightness_text(), "60%");
    let first_fps = log.iter().find_map(|r| match r {
        Request::SetSettings(s) => Some(s.fps_cap),
        _ => None,
    });
    assert_eq!(first_fps, Some(60), "the pick goes out at once, not later");
    let s = c.fake.borrow().settings.clone();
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
    model.invoke_theme_picked(false);
    c.pump();
    assert!(!model.get_dark());
    assert_eq!(c.fake.borrow().settings.theme, Theme::Light);
    model.invoke_open_data_folder();
    assert_eq!(c.host.opened.borrow().len(), 1);
    model.invoke_reset_settings();
    assert_eq!(model.get_prompt(), Prompt::ResetSettings);
    model.invoke_prompt_primary_clicked();
    c.pump();
    assert_eq!(c.fake.borrow().settings, Settings::default());
    assert!(model.get_dark(), "the default theme is dark");
    assert_eq!(model.get_setting_fps(), 1);

    // Back on Lighting the preview resumes.
    go(window, Screen::Lighting);
    let log = c.pump();
    assert!(log.contains(&Request::Subscribe(Topic::Preview)));
}
