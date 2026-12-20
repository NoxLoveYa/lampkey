//! Switch colour correction through the whole GUI, off-screen: the Devices row, the switch picker, "Yours", import and
//! the per-key dialog, with the real controller, a recording daemon and a temp folder for Yours. No OS window opens,
//! no input reaches the desktop and no keyboard is touched. Screens go to `crates/gui/target-shots/switches-*.png`.
//!
//! One `#[test]` only: a process can set the Slint platform once (`shots.rs` and `sdk_shots.rs` have their own).

mod switch_rig;

use std::sync::atomic::Ordering;

use gui::{PickKind, Screen, SwitchBadge, Switches, app::Tag, client::Incoming, sample};
use led_core::{
    DeviceId,
    device::DeviceStatus,
    ipc::{Request, Response},
    switches::{NEUTRAL, SWITCH_SCHEMA, SwitchFile, SwitchSetting},
};
use slint::{ComponentHandle, Model as _, SharedString};
use switch_rig::{CLOCK_MS, Rig, SELECT_AT, click, device, press_text, settle, shot, shot_both};
#[test]
fn switch_correction_through_the_window() {
    let rig = Rig::new(None);
    let model = rig.model();
    let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL);
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade),
    ));
    rig.set_device(device(
        "d2",
        "Wooting Two HE",
        DeviceStatus::Disconnected,
        None,
    ));
    model.set_screen(Screen::Devices);
    settle();
    // Lighting asks for the layout and the preview of the keyboard it draws; those are not what this test is about.
    rig.take();

    // The Devices row: the switch, its status, the warning for an unmeasured one; none for the other board.
    let rows: Vec<_> = model.get_devices().iter().collect();
    assert_eq!(rows[0].switch.name, "Magnetic Jade");
    assert_eq!(rows[0].switch.badge, SwitchBadge::Unmeasured);
    assert_eq!(
        rows[0].switch.note,
        "No correction measured for this switch yet"
    );
    assert!(rows[0].switch.note_warn);
    assert_eq!(rows[0].switch.keys_link, "Different switches on some keys…");
    assert_eq!(rows[1].switch.name, "No correction");
    assert_eq!(rows[1].switch.badge, SwitchBadge::None);
    assert!(
        !rig.available_before && rig.sw().get_available(),
        "the switch line is off until the switch screens are enabled, and on after"
    );
    assert!(rows[0].switch.can_calibrate && rows[0].switch.calibrate_primary);
    assert!(
        !rows[1].switch.can_calibrate,
        "an unplugged board cannot show colours"
    );
    shot_both("switches-devices", &model);

    // The select opens the picker under itself, on the switch in use.
    click(&rig.window, SELECT_AT);
    let sw = rig.sw();
    assert!(sw.get_picker_open(), "the select opens the picker");
    assert_eq!(sw.get_picker_title(), "Switches of Wooting 60HE");
    let titles = rig.titles();
    assert_eq!(titles[0], "No correction");
    assert!(
        titles.contains(&"Yours".to_owned())
            && titles.contains(&"Switches you calibrate appear here.".to_owned())
    );
    assert!(titles.contains(&"Gateron".to_owned()) && titles.contains(&"Wooting".to_owned()));
    let current = rig.row_of("gateron/magnetic-jade");
    assert!(current.current);
    assert_eq!(current.badge, SwitchBadge::Unmeasured);
    assert_eq!(
        rig.row_of("wooting/lekker-l60").badge,
        SwitchBadge::Unverified
    );
    assert_eq!(sw.get_footer(), "Built-in list of 2026-12-20");
    shot_both("switches-picker", &model);

    // Typing filters; a miss says what to do; clearing brings the list back.
    press_text(&rig.window, "l");
    press_text(&rig.window, "e");
    press_text(&rig.window, "k");
    assert_eq!(sw.get_query(), "lek");
    assert_eq!(rig.titles(), ["Wooting", "Lekker L60"]);
    assert_eq!(
        sw.get_highlight(),
        1,
        "the first match is under the arrow keys"
    );
    for _ in 0..3 {
        press_text(
            &rig.window,
            SharedString::from(slint::platform::Key::Backspace).as_str(),
        );
    }
    assert_eq!(sw.get_query(), "");
    for c in "zzz".chars() {
        press_text(&rig.window, &c.to_string());
    }
    assert_eq!(rig.titles(), ["No switch matches. Calibrate yours."]);
    sw.set_query("".into());
    sw.invoke_query_edited("".into());

    // Escape closes the picker and sends nothing.
    press_text(
        &rig.window,
        SharedString::from(slint::platform::Key::Escape).as_str(),
    );
    assert!(!sw.get_picker_open());
    assert!(rig.take().is_empty());

    // Picking a measured switch sends it with its gains.
    sw.set_picker_open(false);
    click(&rig.window, SELECT_AT);
    sw.invoke_pick("wooting/lekker-l60".into());
    assert!(!sw.get_picker_open());
    let sent = rig.sent_switch("d1").expect("a switch");
    assert_eq!(
        (sent.id.as_str(), sent.name.as_str(), sent.gains),
        ("wooting/lekker-l60", "Lekker L60", [1.0, 0.94, 0.9])
    );
    assert!(sent.keys.is_empty());
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(sent),
    ));
    let row = model.get_devices().row_data(0).unwrap();
    assert_eq!(row.switch.badge, SwitchBadge::Unverified);
    assert_eq!(row.switch.gains, "R 1.00 · G 0.94 · B 0.90");
    assert!(row.switch.note.is_empty());

    // An unmeasured switch is sent with neutral gains, and the user is told why nothing changes yet.
    click(&rig.window, SELECT_AT);
    sw.invoke_pick("gateron/magnetic-jade-pro".into());
    let sent = rig.sent_switch("d1").unwrap();
    assert_eq!(
        (sent.id.as_str(), sent.gains),
        ("gateron/magnetic-jade-pro", NEUTRAL)
    );
    assert!(model.get_snack_open());
    assert!(
        model
            .get_snack_text()
            .contains("no measured correction yet")
    );

    // "No correction" clears the setting; picking what is already set sends nothing.
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(sent),
    ));
    click(&rig.window, SELECT_AT);
    sw.invoke_pick("gateron/magnetic-jade-pro".into());
    assert!(rig.take().is_empty(), "the same switch again is not sent");
    click(&rig.window, SELECT_AT);
    sw.invoke_pick("".into());
    assert_eq!(rig.sent_switch("d1"), None);
    rig.set_device(device("d1", "Wooting 60HE", DeviceStatus::Ready, None));

    // The daemon's refusals are said calmly.
    click(&rig.window, SELECT_AT);
    sw.invoke_pick("wooting/lekker-l60".into());
    let (_, tag) = rig.take().remove(0);
    rig.app.handle(Incoming::Reply(
        tag.clone(),
        Response::Error("switch colour correction is not supported yet".into()),
    ));
    assert_eq!(
        model.get_error(),
        "Switch colour correction isn't available in this version of the background app yet."
    );
    shot("switches-error-dark");
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Error("device is busy".into()),
    ));
    assert_eq!(
        model.get_error(),
        "Couldn't change the switch correction: device is busy"
    );
    // The inline error goes by itself; until then it pushes the rows down.
    CLOCK_MS.fetch_add(9_000, Ordering::Relaxed);
    slint::platform::update_timers_and_animations();
    assert!(model.get_error().is_empty());

    // Import: a good file lands in Yours (copied, listed, marked); a broken one is refused and stores nothing.
    let mut file = SwitchFile {
        schema: SWITCH_SCHEMA,
        id: "gateron/shared".into(),
        name: "Kailh Speed Silver".into(),
        maker: "Kailh".into(),
        housing: "PC top, nylon bottom".into(),
        wootility: None,
        calibrations: Vec::new(),
    };
    file.calibrations.push(led_core::switches::Calibration {
        author: "a friend".into(),
        gains: [1.0, 0.82, 0.78],
        how: led_core::switches::How::Eye3x3,
        instrument: None,
        board: "wooting/60he-ansi".into(),
        date: "2026-12-21".into(),
    });
    let good = rig.dir.path().join("shared.json");
    std::fs::write(&good, file.to_json().unwrap()).unwrap();
    let broken = rig.dir.path().join("broken.json");
    std::fs::write(&broken, "{ not a switch").unwrap();
    click(&rig.window, SELECT_AT);
    *rig.host.pick.borrow_mut() = Some(broken);
    sw.invoke_import_switch();
    assert!(sw.get_footer_warn());
    assert_eq!(sw.get_footer(), "Couldn't import that file");
    assert!(
        model
            .get_snack_text()
            .starts_with("Couldn't import the switch")
    );
    assert!(!rig.yours.exists(), "a refused file stores nothing");
    *rig.host.pick.borrow_mut() = Some(good);
    sw.invoke_import_switch();
    assert!(!sw.get_footer_warn());
    let mine = rig.row_of("yours/kailh-speed-silver");
    assert_eq!(mine.badge, SwitchBadge::Unverified);
    assert!(mine.detail.starts_with("Yours"));
    assert_eq!(mine.kind, PickKind::Item);
    assert!(rig.yours.join("kailh-speed-silver.json").exists());
    shot("switches-picker-yours-dark");
    // The choice in Yours is sent with its own id.
    sw.invoke_pick("yours/kailh-speed-silver".into());
    let sent = rig.sent_switch("d1").unwrap();
    assert_eq!(
        (sent.id.as_str(), sent.gains),
        ("yours/kailh-speed-silver", [1.0, 0.82, 0.78])
    );
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(sent.clone()),
    ));
    assert!(model.get_devices().row_data(0).unwrap().switch.yours);

    // Per key: the dialog asks for the layout, then draws it. Nothing is sent until Apply.
    rig.window
        .global::<Switches>()
        .invoke_open_keys("d1".into());
    let (request, tag) = rig.take().remove(0);
    assert_eq!(
        (&request, &tag),
        (
            &Request::GetLayout {
                device: DeviceId("d1".into()),
                layout_id: None
            },
            &Tag::SwitchLayout(DeviceId("d1".into()))
        )
    );
    assert!(!sw.get_keys_open(), "the dialog waits for the layout");
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Layout(sample::ansi_60(false)),
    ));
    assert!(sw.get_keys_open());
    assert_eq!(sw.get_keys_title(), "Switches of Wooting 60HE");
    assert_eq!(sw.get_overrides().row_count(), 0);

    // A box over the first row's left keys, then a switch for them.
    sw.invoke_keys_down(0.1, 0.1, false, false);
    sw.invoke_keys_move(3.9, 0.9, true);
    sw.invoke_keys_up(3.9, 0.9);
    let picked = sw.get_selected_count();
    assert!(picked >= 3, "a box selects the keys under it: {picked}");
    sw.set_anchor_x(640.0);
    sw.set_anchor_y(540.0);
    sw.set_anchor_w(150.0);
    sw.set_anchor_h(32.0);
    sw.invoke_choose_for_selected();
    assert!(sw.get_picker_open());
    assert_eq!(sw.get_picker_title(), format!("Switch for {picked} keys"));
    sw.invoke_pick("wooting/lekker-l60".into());
    assert!(!sw.get_picker_open() && sw.get_keys_open());
    assert_eq!(sw.get_overrides().row_count(), 1);
    let o = sw.get_overrides().row_data(0).unwrap();
    assert_eq!(
        (o.name.as_str(), o.count.to_string()),
        ("Lekker L60", format!("{picked} keys"))
    );
    assert!(rig.take().is_empty(), "nothing is sent before Apply");
    shot("switches-keys-dark");

    // "Use the board's switch" gives a key back; Remove gives them all back.
    sw.invoke_keys_down(0.5, 0.5, false, false);
    sw.invoke_keys_up(0.5, 0.5);
    assert_eq!(sw.get_selected_count(), 1);
    sw.invoke_use_boards_switch();
    assert_eq!(
        sw.get_overrides().row_data(0).unwrap().count,
        format!("{} keys", picked - 1)
    );
    sw.invoke_remove_override("wooting/lekker-l60".into());
    assert_eq!(sw.get_overrides().row_count(), 0);

    // Cancel sends nothing; Apply sends one request with the whole setting.
    sw.invoke_keys_cancel();
    assert!(!sw.get_keys_open());
    assert!(rig.take().is_empty());
    rig.window
        .global::<Switches>()
        .invoke_open_keys("d1".into());
    let (_, tag) = rig.take().remove(0);
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Layout(sample::ansi_60(false)),
    ));
    sw.invoke_keys_down(0.1, 0.1, false, false);
    sw.invoke_keys_move(1.9, 0.9, true);
    sw.invoke_keys_up(1.9, 0.9);
    sw.invoke_choose_for_selected();
    sw.invoke_pick("".into());
    // "No correction" on keys while the board has Yours: each key gets the none entry.
    sw.invoke_keys_apply();
    assert!(!sw.get_keys_open());
    let sent = rig.sent_switch("d1").expect("the board keeps its switch");
    assert_eq!(sent.id, "yours/kailh-speed-silver");
    assert!(sent.keys.len() >= 2);
    assert!(
        sent.keys
            .values()
            .all(|k| k.gains == NEUTRAL && k.name == "No correction")
    );
    sent.validate().unwrap();
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(sent.clone()),
    ));
    let row = model.get_devices().row_data(0).unwrap();
    assert_eq!(
        row.switch.keys_link,
        format!("{} keys have other switches · Change…", sent.keys.len())
    );

    // A whole-board pick keeps the keys that differ, in the one request.
    click(&rig.window, SELECT_AT);
    sw.invoke_pick("wooting/lekker-l60".into());
    let whole = rig.sent_switch("d1").unwrap();
    assert_eq!(whole.id, "wooting/lekker-l60");
    assert_eq!(whole.keys, sent.keys);
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(whole),
    ));

    // The dialog on a board that already has keys lists them, and Apply with no change sends nothing.
    rig.window
        .global::<Switches>()
        .invoke_open_keys("d1".into());
    let (_, tag) = rig.take().remove(0);
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Layout(sample::ansi_60(false)),
    ));
    assert_eq!(sw.get_overrides().row_count(), 1);
    assert_eq!(
        sw.get_overrides().row_data(0).unwrap().name,
        "No correction"
    );
    shot("switches-keys-existing-dark");
    sw.invoke_keys_apply();
    assert!(rig.take().is_empty());
}
