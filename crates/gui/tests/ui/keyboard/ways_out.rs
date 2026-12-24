//! Every way out of the layout check and of the calibration gives the keyboard its lighting back: Esc, the back button,
//! another screen, another keyboard, an unplugged keyboard. When the window closes or the app stops, its connection
//! does, and the daemon ends the override itself (tested there).

use gui::{KeyboardPage, Screen};
use led_core::{KeyId, device::DeviceStatus, ipc::Request};
use slint::platform::Key;

use super::desk::{Desk, he60_plus, he60_plus_iso, id, keyboard, lekker, with_switch};
use crate::support::{click, error, go, nav, press_key, settle, shell};

/// The back button at the left of the head.
const BACK_AT: (f32, f32) = (50.0, 82.0);

type WayOut = (&'static str, fn(&Desk));

const WAYS_OUT: [WayOut; 6] = [
    ("Esc", |d| press_key(&d.c.window, Key::Escape)),
    ("the back button", |d| click(&d.c.window, BACK_AT)),
    ("another screen", |d| go(&d.c.window, Screen::Settings)),
    ("the back of the shell", |d| {
        shell(&d.c.window).invoke_back()
    }),
    ("another keyboard", |d| d.ui().invoke_button_picked(1)),
    ("the setup in the bar", |d| d.ui().invoke_button_picked(2)),
];

fn desk() -> Desk {
    let d = Desk::new(Some("1.8.0"));
    let layouts = [he60_plus(), he60_plus_iso()];
    let first = with_switch(keyboard("d1", "Wooting 60HE+", &layouts), lekker());
    let second = keyboard("d2", "Wooting Two HE", &[he60_plus()]);
    d.plug(he60_plus(), vec![first, second]);
    go(&d.c.window, Screen::Keyboard);
    d.c.pump();
    d.asked();
    d
}

fn check(d: &Desk) {
    d.ui().invoke_check();
    d.check_step("d1", 1, KeyId::KeyA, &he60_plus());
    d.asked();
    assert_eq!(d.ui().get_page(), KeyboardPage::Check);
}

fn calibrate(d: &Desk) {
    d.ui().invoke_calibrate();
    let log = d.c.pump();
    assert!(
        log.iter()
            .any(|r| matches!(r, Request::ShowCalibration { .. })),
        "{log:?}"
    );
    assert_eq!(d.ui().get_page(), KeyboardPage::Calibrate);
}

#[test]
fn every_way_out_of_the_check_ends_it() {
    for (name, leave) in WAYS_OUT {
        let d = desk();
        check(&d);
        leave(&d);
        assert_eq!(
            d.asked(),
            [Request::CancelLayoutCheck { device: id("d1") }],
            "{name}"
        );
        assert_eq!(d.ui().get_page(), KeyboardPage::Setup, "{name}");
        assert_eq!(d.c.app.check_lit(), None, "{name}");
    }
}

#[test]
fn every_way_out_of_the_calibration_ends_it() {
    let end = Request::EndCalibration { device: id("d1") };
    for (name, leave) in WAYS_OUT {
        // From a round, and from the sliders.
        for by_hand in [false, true] {
            let d = desk();
            calibrate(&d);
            if by_hand {
                d.sw().invoke_cal_by_hand();
                d.c.pump();
            }
            leave(&d);
            assert_eq!(d.asked(), std::slice::from_ref(&end), "{name}");
            assert_eq!(d.ui().get_page(), KeyboardPage::Setup, "{name}");
            settle();
            assert!(
                d.asked().is_empty(),
                "{name}: no colour comes after the end"
            );
        }
    }
}

/// Left while the daemon still looks for the layout: no task opens behind the user's back.
#[test]
fn what_was_asked_before_leaving_opens_nothing() {
    use gui::{app::Tag, client::Incoming};
    use led_core::ipc::Response;
    let d = desk();
    d.ui().invoke_calibrate();
    go(&d.c.window, Screen::Lighting);
    d.asked();
    d.c.app.handle(Incoming::Reply(
        Tag::CalLayout(id("d1")),
        Response::Layout(he60_plus()),
    ));
    d.ui().invoke_choose_switch();
    d.sw().invoke_some_differ();
    go(&d.c.window, Screen::Settings);
    go(&d.c.window, Screen::Keyboard);
    go(&d.c.window, Screen::Settings);
    d.c.app.handle(Incoming::Reply(
        Tag::SwitchLayout(id("d1")),
        Response::Layout(he60_plus()),
    ));
    assert_eq!(nav(&d.c.window).get_screen(), Screen::Settings);
    assert_eq!(d.ui().get_page(), KeyboardPage::Setup);
}

#[test]
fn a_keyboard_that_goes_away_ends_its_task() {
    let d = desk();
    check(&d);
    let mut gone = keyboard("d1", "Wooting 60HE+", &[he60_plus()]);
    gone.status = DeviceStatus::Disconnected;
    d.c.app.handle(gui::client::Incoming::Event(
        led_core::device::Event::DeviceChanged(gone),
    ));
    assert_eq!(d.asked(), [Request::CancelLayoutCheck { device: id("d1") }]);
    assert_eq!(d.ui().get_page(), KeyboardPage::Setup);
    assert_eq!(
        error(&d.c.window),
        "The keyboard was disconnected, so the layout check stopped."
    );

    let d = desk();
    check(&d);
    d.c.app.handle(gui::client::Incoming::Event(
        led_core::device::Event::DeviceRemoved(id("d1")),
    ));
    assert_eq!(d.ui().get_page(), KeyboardPage::Setup);

    // The driver was removed or failed to load: the keyboard is still there, but no key can light.
    let d = desk();
    check(&d);
    let mut gone = keyboard("d1", "Wooting 60HE+", &[he60_plus()]);
    gone.status = DeviceStatus::SdkMissing;
    gone.layout = None;
    d.c.app.handle(gui::client::Incoming::Event(
        led_core::device::Event::DeviceChanged(gone),
    ));
    assert_eq!(d.asked(), [Request::CancelLayoutCheck { device: id("d1") }]);
    assert_eq!(d.ui().get_page(), KeyboardPage::Setup);
    assert_eq!(
        error(&d.c.window),
        "The keyboard's driver is gone, so the layout check stopped."
    );

    // The daemon ended the calibration with the keyboard: the reason stays until the user leaves.
    let d = desk();
    calibrate(&d);
    d.c.app.handle(gui::client::Incoming::Event(
        led_core::device::Event::DeviceRemoved(id("d1")),
    ));
    assert_eq!(d.sw().get_cal_phase(), gui::CalPhase::Error);
    assert_eq!(d.ui().get_page(), KeyboardPage::Calibrate);
    press_key(&d.c.window, Key::Escape);
    assert_eq!(d.ui().get_page(), KeyboardPage::Setup);
    assert!(d.asked().is_empty(), "nothing left to end");
}

/// "Make white look white", then "Check it" before the layout came: the calibration must not open over the check.
#[test]
fn a_calibration_that_answers_after_the_check_began_opens_nothing() {
    use gui::{app::Tag, client::Incoming};
    use led_core::ipc::Response;
    let d = desk();
    d.ui().invoke_calibrate();
    check(&d);
    d.c.app.handle(Incoming::Reply(
        Tag::CalLayout(id("d1")),
        Response::Layout(he60_plus()),
    ));
    settle();
    assert!(d.asked().is_empty(), "no calibration block is shown");
    assert_eq!(d.ui().get_page(), KeyboardPage::Check);
}

/// Only the window's own request failed: the daemon's check still runs and holds the keyboard.
#[test]
fn a_layout_the_check_cannot_fetch_ends_it() {
    use gui::{app::Tag, client::Incoming};
    use led_core::ipc::Response;
    let d = desk();
    check(&d);
    d.c.app.handle(Incoming::Reply(
        Tag::CheckLayout(id("d1"), "x".into()),
        Response::Error("no such layout".into()),
    ));
    assert_eq!(d.asked(), [Request::CancelLayoutCheck { device: id("d1") }]);
    assert_eq!(d.ui().get_page(), KeyboardPage::Setup);
}

/// The page of the single keys has nothing to give back, but leaving it closes the list too.
#[test]
fn every_way_out_of_the_single_keys_leads_to_the_setup() {
    for (name, leave) in WAYS_OUT {
        let d = desk();
        d.ui().invoke_choose_switch();
        d.sw().invoke_some_differ();
        d.c.pump();
        assert_eq!(d.ui().get_page(), KeyboardPage::Keys, "{name}");
        leave(&d);
        assert_eq!(d.ui().get_page(), KeyboardPage::Setup, "{name}");
        assert!(d.asked().is_empty(), "{name}");
    }
}
