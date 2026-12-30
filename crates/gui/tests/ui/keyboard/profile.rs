//! The keyboard's own profile in the window: its name behind the keyboard's in the bar, the Tachyon pill, the message
//! about another profile, the row of the keyboard's menu and the bulb of a profile that leaves less than the full light.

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
use crate::support::{
    click, go, move_to, nav, press_key, resize, settle, shot, shot_both,
    spoken::{AccessibleRole, Spoken, find, focused, popups},
};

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
        brightness: None,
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

/// What the bulb says of a profile at 179 of 255, without and with Tachyon mode.
const DIMMED: &str = "This profile leaves 70% of the light, as saved in Wootility. You can raise its brightness there.";
const DIMMED_TACHYON: &str = "This profile leaves 70% of the light, as saved in Wootility. You can raise its brightness \
                              there. With Tachyon on, you may have to unlock it first.";

fn button(rig: &Rig, name: &str) -> Option<Spoken> {
    find(&rig.window, AccessibleRole::Button, name)
}

/// Moves the pointer off the bar, so that no tip is left.
fn away(rig: &Rig) {
    move_to(&rig.window, 20.0, 400.0);
}

#[test]
fn a_bulb_says_how_much_of_the_light_the_profile_leaves() {
    let rig = lit_keyboard();
    let lit = |name: &str, tachyon, brightness| {
        let profile = BoardProfile {
            brightness,
            tachyon,
            ..plain(0, name)
        };
        tell(&rig, profile);
    };
    // All of the light, and a board that does not tell: no bulb.
    for brightness in [None, Some(255)] {
        lit("Work", false, brightness);
        assert_eq!(rig.ui().get_dimmed(), "", "{brightness:?}");
        assert_eq!(button(&rig, DIMMED), None);
    }
    for (width, height) in [(1100, 700), (900, 600)] {
        resize(width, height);
        lit("Work", false, Some(179));
        assert_eq!(rig.ui().get_dimmed(), DIMMED);
        assert!(button(&rig, DIMMED).is_some());
        shot(&format!("bulb-{width}"));
    }
    // With Tachyon on and a long name, in the smallest window: the bulb takes from the name, and pushes nothing out.
    let long = "Forza Horizon 6 Ultimate Drift Competitivo Madrugada Edition 4";
    lit(long, true, Some(179));
    let pill = "Tachyon is on in this profile, as saved in Wootility";
    let places = [
        button(&rig, DIMMED_TACHYON),
        find(&rig.window, AccessibleRole::Text, pill),
        button(&rig, "Settings"),
        button(&rig, "Close"),
    ];
    let places = places.map(|item| item.expect("in the bar").place);
    for pair in places.windows(2) {
        assert!(pair[0][2] <= pair[1][0], "side by side: {pair:?}");
    }
    assert!(places[3][2] <= 900.0, "inside the window: {places:?}");
    shot_both("bulb-long-900", &rig.window);
    resize(1100, 700);
    shot("bulb-long-1100");

    // What it says, under the pointer and after a press.
    for (width, height) in [(900, 600), (1100, 700)] {
        resize(width, height);
        settle();
        let at = button(&rig, DIMMED_TACHYON).expect("the bulb").middle();
        move_to(&rig.window, at.0, at.1);
        shot(&format!("bulb-hover-{width}"));
        click(&rig.window, at);
        away(&rig);
        assert_eq!(popups(&rig.window), 1);
        shot_both(&format!("bulb-open-{width}"), &rig.window);
        press_key(&rig.window, Key::Escape);
        assert_eq!(popups(&rig.window), 0);
        assert_eq!(focused(&rig.window), DIMMED_TACHYON, "back on the bulb");
    }
    // Tab leaves it and comes back to it, and Enter opens it.
    press_key(&rig.window, Key::Tab);
    assert_ne!(focused(&rig.window), DIMMED_TACHYON);
    press_key(&rig.window, Key::Backtab);
    assert_eq!(focused(&rig.window), DIMMED_TACHYON);
    shot("bulb-focus-1100");
    press_key(&rig.window, Key::Return);
    assert_eq!(popups(&rig.window), 1);

    // The message about another profile says it too.
    press_key(&rig.window, Key::Escape);
    resize(900, 600);
    let other = BoardProfile {
        brightness: Some(179),
        ..plain(1, "Arrows")
    };
    tell(&rig, other);
    assert_eq!(
        rig.ui().get_profile_facts(),
        "Saved in Wootility: Rapid trigger \u{b7} SOCD \u{b7} Light 70%"
    );
    shot("bulb-message-900");

    // A profile that can no longer be told takes the bulb and what it says with it, and the keys still have a place.
    let at = button(&rig, DIMMED).expect("the bulb").middle();
    click(&rig.window, at);
    away(&rig);
    assert_eq!(popups(&rig.window), 1);
    rig.app.handle(Incoming::Event(Event::Labels {
        device: DeviceId(D1.into()),
        labels: Default::default(),
        profile: None,
    }));
    settle();
    assert_eq!(popups(&rig.window), 0);
    assert_eq!(button(&rig, DIMMED), None);
    assert_ne!(focused(&rig.window), "");
}

/// The button of the keyboard in the bar of a 900 x 600 window, with a long name in it.
const MENU_AT: (f32, f32) = (480.0, 26.0);
/// The same button while it has the keyboard's name alone, which makes it narrow.
const NARROW_MENU_AT: (f32, f32) = (650.0, 26.0);
/// The Tachyon pill behind it, with the long name in the button.
const PILL_AT: (f32, f32) = (690.0, 26.0);
