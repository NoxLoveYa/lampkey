//! The keyboard's own profile in the window, as pictures: its name behind the keyboard's in the bar, the Tachyon pill,
//! the message about another profile and the row of the keyboard's menu.

use gui::{Screen, client::Incoming};
use led_core::{
    BoardProfile, DeviceId, Frame, RapidTrigger, Rgb,
    device::{DeviceStatus, Event},
    ipc::{Request, Response},
};

use super::{
    desk::he60_plus,
    rig::{self, Rig},
};
use crate::support::{click, go, resize, settle, shot_both};

const D1: &str = "d1";

#[test]
fn the_profile_of_the_keyboard_is_shown_and_told() {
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
    let tell = |profile: BoardProfile| {
        rig.app.handle(Incoming::Event(Event::Labels {
            device: DeviceId(D1.into()),
            labels: Default::default(),
            profile: Some(profile),
        }));
        settle();
    };
    let plain = |id, name: &str| BoardProfile {
        id,
        name: name.into(),
        rapid_trigger: RapidTrigger::On,
        socd: true,
        ..BoardProfile::default()
    };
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
        tell(plain(0, "Work"));
        tell(plain(1, "Arrows"));
        assert!(rig.ui().get_profile_open());
        shot_both(&format!("profile-{width}"), &rig.window);
        tell(long.clone());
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
}

/// The button of the keyboard in the bar of a 900 x 600 window.
const MENU_AT: (f32, f32) = (480.0, 26.0);
