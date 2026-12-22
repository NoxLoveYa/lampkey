//! The shell: every screen opens at its place, and Esc and the back button lead to the right one.

use gui::Screen;
use slint::platform::Key;

use crate::support::{daemon::Ctx, go, press_key, resize, set_scale, settle, shell, shot_both};

const SCREENS: [(Screen, &str, Option<Screen>); 12] = [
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
    (Screen::Keyboard, "keyboard", Some(Screen::Lighting)),
];

#[test]
fn esc_and_back_lead_to_the_parent_of_a_screen() {
    let c = Ctx::on(Screen::Lighting);
    let shell = shell(&c.window);
    for (screen, name, parent) in SCREENS {
        for back in [false, true] {
            go(&c.window, screen);
            settle();
            assert_eq!(shell.get_screen(), screen);
            if back {
                shell.invoke_back();
            } else {
                shell.invoke_escape();
            }
            assert_eq!(shell.get_screen(), parent.unwrap_or(screen), "{name}");
        }
    }
    // The real key, with nothing on the screen in focus.
    go(&c.window, Screen::About);
    settle();
    press_key(&c.window, Key::Escape);
    assert_eq!(shell.get_screen(), Screen::Settings);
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
