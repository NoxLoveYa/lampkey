//! The keyboard: its layout, the layout check, switches and the driver.

mod calibration;
mod online_list;
mod rig;
mod sdk;
mod space_bar;
mod switches;

use crate::support::{
    daemon::{Ctx, devices},
    error, expire_error, go, press_text, shot, shot_both,
};
use gui::{CheckPhase, Screen, app::Tag, client::Incoming, sample};
use led_core::{
    DeviceId, KeyId, LayoutVariant,
    device::{DeviceStatus, LayoutCheckState},
    ipc::{Request, Response},
};

#[test]
fn layouts_the_check_and_a_keyboard_that_fails() {
    let c = Ctx::on(Screen::Lighting);
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    // ---- Devices ----
    go(window, Screen::Keyboard);
    c.pump();
    assert_eq!(
        model.get_devices_attention(),
        3,
        "the nav badge counts Layout guessed, SDK needed and Error"
    );
    shot_both("devices", window);
    shot("ux-devices");

    // The layout list of a device, "Auto" first.
    model.invoke_open_layout_picker("d2".into());
    shot("layout-list-dark");
    model.invoke_layout_picked("sample-60-ansi".into());
    let asked = c.take();
    assert_eq!(
        asked[0].0,
        Request::SetLayoutOverride {
            device: DeviceId("d2".into()),
            layout_id: Some("sample-60-ansi".into())
        }
    );
    model.invoke_open_layout_picker("d2".into());
    model.invoke_layout_picked("".into());
    let asked = c.take();
    assert_eq!(
        asked[0].0,
        Request::SetLayoutOverride {
            device: DeviceId("d2".into()),
            layout_id: None
        }
    );

    // The layout check on the guessed keyboard.
    let d2 = DeviceId("d2".into());
    model.invoke_start_check("d2".into());
    let asked = c.take();
    assert_eq!(asked[0].0, Request::StartLayoutCheck { device: d2.clone() });
    assert_eq!(model.get_check_phase(), CheckPhase::Starting);
    let step = |n: u8, key: KeyId| LayoutCheckState::Step {
        step: n,
        of: 3,
        key,
        layout_id: "sample-60-iso".into(),
    };
    app.handle(Incoming::Reply(
        Tag::CheckStart(d2.clone()),
        Response::LayoutCheck(step(1, KeyId::IntlBackslash)),
    ));
    let asked = c.take();
    assert_eq!(
        asked[0].0,
        Request::GetLayout {
            device: d2.clone(),
            layout_id: Some("sample-60-iso".into())
        }
    );
    app.handle(Incoming::Reply(
        Tag::CheckLayout(d2.clone(), "sample-60-iso".into()),
        Response::Layout(sample::ansi_60(true)),
    ));
    assert_eq!(app.check_lit(), Some(KeyId::IntlBackslash));
    assert_eq!(model.get_check_phase(), CheckPhase::Step);
    shot("layout-check-step");
    shot("ux-layout-check");

    // The answer comes from the window's own key events (the text fallback here; winit reports the
    // physical key on a real window).
    press_text(window, "<");
    let asked = c.take();
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: Some(KeyId::IntlBackslash)
        }
    );
    // A second press before the reply is not a second answer.
    press_text(window, "<");
    assert!(c.take().is_empty());
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(step(2, KeyId::KeyZ)),
    ));
    assert_eq!(model.get_check_step(), 2);
    model.invoke_check_skip();
    let asked = c.take();
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: None
        }
    );

    let done = LayoutCheckState::Done {
        layout_id: "sample-60-iso".into(),
        name: "Sample 60% ISO".into(),
        variant: LayoutVariant::Iso,
    };
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(done),
    ));
    assert_eq!(model.get_check_phase(), CheckPhase::Done);
    shot("layout-check-done");
    model.invoke_check_confirm();
    let asked = c.take();
    assert!(
        matches!(asked[0].0, Request::CancelLayoutCheck { .. }),
        "{asked:?}"
    );
    assert_eq!(
        asked[1].0,
        Request::SetLayoutOverride {
            device: d2.clone(),
            layout_id: Some("sample-60-iso".into())
        }
    );
    assert!(!model.get_check_open());

    // A daemon that refuses a request: a calm inline error, nothing crashes.
    app.handle(Incoming::Reply(
        Tag::Look(gui::look::Tag::Revert),
        Response::Error("not supported yet".into()),
    ));
    assert!(error(window).contains("not supported yet"));
    go(window, Screen::Lighting);
    shot("lighting-error");
    expire_error(window);

    // The selected keyboard goes away: the empty state returns and Lighting moves to a usable keyboard or none.
    let mut remaining = devices();
    remaining.retain(|d| d.id.0 == "d4");
    app.handle(Incoming::Reply(
        Tag::ListDevices,
        Response::Devices(remaining),
    ));
    assert!(!model.get_has_keyboard());
    assert_eq!(model.get_selected_name(), "Wooting UwU RGB");
    assert!(
        model.get_banner_action().is_empty(),
        "a keyboard that needs an SDK has no button: {}",
        model.get_banner_message()
    );

    // A keyboard that failed: the banner says so and Retry asks the daemon for the list again.
    let mut failed = devices();
    failed.retain(|d| matches!(d.status, DeviceStatus::Error(_)));
    app.handle(Incoming::Reply(Tag::ListDevices, Response::Devices(failed)));
    c.pump();
    assert_eq!(model.get_banner_action(), "Retry");
    shot("ux-device-error");
    c.take();
    model.invoke_banner_clicked();
    assert!(
        c.take().iter().any(|(r, _)| *r == Request::ListDevices),
        "Retry asks for the device list"
    );
}
