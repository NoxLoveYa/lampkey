//! The keyboard's own profile in the window: its name behind the keyboard's in the bar, the Tachyon pill, the message
//! about another profile and the row of the keyboard's menu.

use gui::{Screen, client::Incoming};
use led_core::{
    BoardProfile, DeviceId, Frame, RapidTrigger, Rgb,
    device::{DeviceStatus, Event},
    ipc::{Request, Response},
};
use slint::platform::Key;

use super::{
    desk::he60_plus,
    rig::{self, Rig},
};
use crate::support::{click, go, move_to, nav, press_key, resize, settle, shot_both};

const D1: &str = "d1";

/// The app on Lighting with one keyboard lit, which has told nothing of its profile yet.
fn lit_keyboard() -> Rig {
    let rig = Rig::new(None);
    let mut entry = rig::device(D1, "Wooting 60HE+", DeviceStatus::Ready, None);
    entry.layout.as_mut().unwrap().id = he60_plus().id;
    rig.set_device(entry);
    go(&rig.window, Screen::Lighting);
    settle();
    let asked = std::mem::take(&mut *rig.sent.borrow_mut());
    for (request, tag) in asked {
        match request {
            Request::GetLayout { .. } => {
                let layout = Response::Layout(he60_plus());
                rig.app.handle(Incoming::Reply(tag, layout));
            }
            Request::GetFrame { .. } => {
                let frame = Frame::for_layout(&he60_plus(), Rgb::new(255, 140, 40));
                rig.app.handle(Incoming::Reply(tag, Response::Frame(frame)));
            }
            _ => {}
        }
    }
    settle();
    rig
}

fn tell(rig: &Rig, profile: BoardProfile) {
    rig.app.handle(Incoming::Event(Event::Labels {
        device: DeviceId(D1.into()),
        labels: Default::default(),
        profile: Some(profile),
    }));
    settle();
}

fn plain(id: u32, name: &str) -> BoardProfile {
    BoardProfile {
        id,
        name: name.into(),
        rapid_trigger: RapidTrigger::On,
        socd: true,
        ..BoardProfile::default()
    }
}

#[test]
fn the_profile_of_the_keyboard_is_shown_and_told() {
    let rig = lit_keyboard();
    let long = BoardProfile {
        id: 2,
        name: "Forza Horizon 6 Ultimate Drift Competitivo Madrugada Edition 4".into(),
        rapid_trigger: RapidTrigger::SomeKeys,
        socd: true,
        gamepad: true,
        tachyon: true,
    };

    for (width, height) in [(900, 600), (1600, 1000)] {
        resize(width, height);
        // Another profile than the one before: told each time.
        tell(&rig, plain(0, "Work"));
        tell(&rig, plain(1, "Arrows"));
        assert!(rig.ui().get_profile_open());
        shot_both(&format!("profile-{width}"), &rig.window);
        tell(&rig, long.clone());
        assert!(rig.ui().get_profile_open() && rig.ui().get_tachyon());
        shot_both(&format!("profile-long-{width}"), &rig.window);
    }
    // The menu of the keyboard has it whole, with the message gone.
    resize(900, 600);
    rig.ui().set_profile_open(false);
    settle();
    click(&rig.window, MENU_AT);
    settle();
    shot_both("profile-menu-900", &rig.window);
    press_key(&rig.window, Key::Escape);
    // The pill says what its word means under the pointer.
    move_to(&rig.window, PILL_AT.0, PILL_AT.1);
    shot_both("profile-pill-900", &rig.window);
}

#[test]
fn the_open_menu_keeps_the_keyboard_focus_while_the_profile_is_told() {
    let rig = lit_keyboard();
    resize(900, 600);
    click(&rig.window, NARROW_MENU_AT);
    settle();
    // On "Keyboard setup", the last row; the row of the profile then comes in above it, and changes.
    press_key(&rig.window, Key::End);
    tell(&rig, plain(0, "Work"));
    tell(&rig, plain(1, "Arrows"));
    press_key(&rig.window, Key::Return);
    assert_eq!(nav(&rig.window).get_screen(), Screen::Keyboard);
}

/// The button of the keyboard in the bar of a 900 x 600 window, with a long name in it.
const MENU_AT: (f32, f32) = (480.0, 26.0);
/// The same button while it has the keyboard's name alone, which makes it narrow.
const NARROW_MENU_AT: (f32, f32) = (650.0, 26.0);
/// The Tachyon pill behind it, with the long name in the button.
const PILL_AT: (f32, f32) = (690.0, 26.0);
