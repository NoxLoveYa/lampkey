//! Switch colour correction: the line of the setup, the list of switches, "Yours", import and the single keys.

use gui::{KeyboardPage, PickKind, Screen, SwitchBadge, app::Tag, client::Incoming, sample};
use led_core::{
    DeviceId, KeyId,
    device::DeviceStatus,
    ipc::{Request, Response},
    switches::{NEUTRAL, SWITCH_SCHEMA, SwitchFile, SwitchSetting},
};
use slint::{Model as _, SharedString, platform::Key};

use super::{
    desk::{chosen_on_stage, key_at},
    rig::{CHANGE_AT, Rig, device},
};
use crate::support::{
    HEIGHT, WIDTH, advance, click, drag, error, go, press_key, press_text, resize, set_dark,
    settle, shell, shot, shot_both,
};

/// The switch of the board: its name and what the line says.
fn line(rig: &Rig) -> (String, String) {
    let fact = rig.ui().get_switches();
    (fact.name.into(), fact.line.into())
}

fn groups(rig: &Rig) -> Vec<(String, String)> {
    rig.ui()
        .get_keys_groups()
        .iter()
        .map(|g| (g.keys.into(), g.switch.into()))
        .collect()
}

/// "Some keys differ" in the list, and the layout the daemon answers.
fn open_keys(rig: &Rig) {
    rig.ui().invoke_choose_switch();
    assert!(rig.sw().get_keys_can_differ());
    rig.sw().invoke_some_differ();
    assert!(!rig.sw().get_picker_open());
    let (request, tag) = rig.take().remove(0);
    let d1 = DeviceId("d1".into());
    assert_eq!(tag, Tag::SwitchLayout(d1.clone()));
    assert_eq!(
        request,
        Request::GetLayout {
            device: d1,
            layout_id: None
        }
    );
    assert_eq!(
        rig.ui().get_page(),
        KeyboardPage::Setup,
        "the page waits for the layout"
    );
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Layout(sample::ansi_60(false)),
    ));
    settle();
    assert_eq!(rig.ui().get_page(), KeyboardPage::Keys);
}

#[test]
fn switch_correction_through_the_window() {
    let rig = Rig::new(None);
    let ui = rig.ui();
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
    go(&rig.window, Screen::Keyboard);
    settle();
    // Lighting asks for the layout and the preview of the keyboard it draws; those are not what this test is about.
    rig.take();

    // The line of the setup: the switch and how far its correction can be trusted; none for the other board.
    assert_eq!(
        line(&rig),
        ("Magnetic Jade".into(), "Not measured yet".into())
    );
    assert!(ui.get_can_switch() && ui.get_can_calibrate());
    ui.invoke_name_picked(1);
    assert_eq!(
        line(&rig),
        (
            "No correction".into(),
            "Colours are sent as they are".into()
        )
    );
    assert!(
        !ui.get_can_calibrate(),
        "an unplugged board cannot show colours"
    );
    assert_eq!(ui.get_calibrate_tip(), "Connect the keyboard first");
    ui.invoke_name_picked(0);
    rig.take();

    // "Change" opens the list on the switch in use.
    click(&rig.window, CHANGE_AT);
    let sw = rig.sw();
    assert!(sw.get_picker_open(), "Change opens the list");
    assert_eq!(sw.get_picker_title(), "Which switches are inside?");
    let titles = rig.titles();
    assert_eq!(titles[0], "No correction");
    assert!(
        titles.contains(&"Yours".to_owned()) && titles.iter().any(|t| t.contains("appear here"))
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
    shot("kb-switches-dark");
    resize(900, 600);
    shot("kb-switches-dark-900x600");
    resize(WIDTH, HEIGHT);
    settle();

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
    assert_eq!(rig.titles(), ["No switch with that name."]);
    shot("kb-switches-miss-dark");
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
    click(&rig.window, CHANGE_AT);
    sw.invoke_pick("wooting/lekker-l60".into());
    assert!(!sw.get_picker_open());
    let sent = rig.sent_switch("d1").expect("a switch");
    assert_eq!(
        (sent.id.as_str(), sent.name.as_str(), sent.gains),
        ("wooting/lekker-l60", "Lekker L60", [1.0, 0.94, 0.9])
    );
    assert!(sent.keys.is_empty());
    assert_eq!(
        shell(&rig.window).get_toast_text(),
        "Corrected for Lekker L60"
    );
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(sent),
    ));
    assert_eq!(
        line(&rig),
        ("Lekker L60".into(), "Measured by one person".into())
    );

    // An unmeasured switch is sent with neutral gains, and the user is told why nothing changes yet.
    click(&rig.window, CHANGE_AT);
    sw.invoke_pick("gateron/magnetic-jade-pro".into());
    let sent = rig.sent_switch("d1").unwrap();
    assert_eq!(
        (sent.id.as_str(), sent.gains),
        ("gateron/magnetic-jade-pro", NEUTRAL)
    );
    assert!(shell(&rig.window).get_toast_open());
    assert!(
        shell(&rig.window)
            .get_toast_text()
            .contains("no measured correction yet")
    );

    // "No correction" clears the setting; picking what is already set sends nothing.
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(sent),
    ));
    click(&rig.window, CHANGE_AT);
    sw.invoke_pick("gateron/magnetic-jade-pro".into());
    assert!(rig.take().is_empty(), "the same switch again is not sent");
    click(&rig.window, CHANGE_AT);
    sw.invoke_pick("".into());
    assert_eq!(rig.sent_switch("d1"), None);
    assert_eq!(shell(&rig.window).get_toast_text(), "No correction");
    rig.set_device(device("d1", "Wooting 60HE", DeviceStatus::Ready, None));

    // The daemon's refusals are said calmly.
    click(&rig.window, CHANGE_AT);
    sw.invoke_pick("wooting/lekker-l60".into());
    let (_, tag) = rig.take().remove(0);
    rig.app.handle(Incoming::Reply(
        tag.clone(),
        Response::Error("switch colour correction is not supported yet".into()),
    ));
    assert_eq!(
        error(&rig.window),
        "Switch colour correction isn't available in this version of the background app yet."
    );
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Error("device is busy".into()),
    ));
    assert_eq!(
        error(&rig.window),
        "Couldn't change the switch correction: device is busy"
    );
    // The error goes by itself.
    advance(9_000);
    slint::platform::update_timers_and_animations();
    assert!(error(&rig.window).is_empty());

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
    click(&rig.window, CHANGE_AT);
    *rig.host.pick.borrow_mut() = Some(broken);
    sw.invoke_import_switch();
    assert!(sw.get_footer_warn());
    assert_eq!(sw.get_footer(), "Couldn't import that file");
    assert!(
        shell(&rig.window)
            .get_toast_text()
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
    shot("kb-switches-yours-dark");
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
    assert_eq!(line(&rig).0, "Kailh Speed Silver");

    // ---- Single keys: each choice is on the keyboard at once ----
    let layout = sample::ansi_60(false);
    open_keys(&rig);
    assert_eq!(ui.get_keys_title(), "No keys selected");
    assert_eq!(ui.get_keys_line(), "All other keys use Kailh Speed Silver.");
    assert!(groups(&rig).is_empty());
    shot_both("kb-keys", &rig.window);

    // A box over the first row's left keys, then a switch for them.
    let at = |key: KeyId| key_at(&rig.window, &layout, key);
    let ((x1, y1), (x2, y2)) = (at(KeyId::Backquote), at(KeyId::Digit3));
    drag(&rig.window, (x1 - 40.0, y1 - 35.0), (x2, y2));
    settle();
    let chosen = chosen_on_stage(&rig.window);
    assert_eq!(
        chosen.len(),
        4,
        "a box selects the keys under it: {chosen:?}"
    );
    assert_eq!(ui.get_keys_title(), "4 keys selected");
    shot_both("kb-keys-chosen", &rig.window);
    ui.invoke_keys_choose_switch();
    assert!(sw.get_picker_open() && !sw.get_keys_can_differ());
    assert_eq!(sw.get_picker_title(), "Which switch do these 4 keys have?");
    sw.invoke_pick("wooting/lekker-l60".into());
    assert!(!sw.get_picker_open());
    let sent = rig.sent_switch("d1").expect("the board keeps its switch");
    assert_eq!(sent.id, "yours/kailh-speed-silver");
    assert_eq!(sent.keys.len(), 4);
    assert!(sent.keys.values().all(|k| k.name == "Lekker L60"));
    assert_eq!(
        shell(&rig.window).get_toast_text(),
        "`, 1, 2, 3: Lekker L60"
    );
    let set = |switch: SwitchSetting| {
        rig.set_device(device(
            "d1",
            "Wooting 60HE",
            DeviceStatus::Ready,
            Some(switch),
        ));
    };
    set(sent.clone());
    assert_eq!(
        groups(&rig),
        [("`, 1, 2, 3".to_owned(), "Lekker L60".to_owned())]
    );
    assert_eq!(
        chosen_on_stage(&rig.window).len(),
        4,
        "the answer of the daemon keeps the keys chosen"
    );

    // Undo puts back what the board had.
    assert_eq!(shell(&rig.window).get_toast_action(), "Undo");
    shell(&rig.window).invoke_toast_clicked();
    assert!(groups(&rig).is_empty());
    let undone = rig.sent_switch("d1").unwrap();
    assert!(undone.keys.is_empty());
    set(undone);
    ui.invoke_keys_choose_switch();
    sw.invoke_pick("wooting/lekker-l60".into());
    set(rig.sent_switch("d1").unwrap());

    // "Same as the others" gives one key back, then the rest of the group.
    click(&rig.window, at(KeyId::Backquote));
    assert_eq!(ui.get_keys_title(), "1 key selected");
    assert!(ui.get_keys_differ());
    ui.invoke_keys_same();
    let sent = rig.sent_switch("d1").unwrap();
    assert_eq!(sent.keys.len(), 3);
    set(sent);
    assert!(!ui.get_keys_differ());
    ui.invoke_group_clicked(0);
    assert_eq!(
        chosen_on_stage(&rig.window).len(),
        3,
        "a group chooses its keys"
    );
    ui.invoke_keys_same();
    let sent = rig.sent_switch("d1").unwrap();
    assert!(sent.keys.is_empty());
    set(sent);
    ui.invoke_keys_same();
    assert!(rig.take().is_empty(), "nothing changes, nothing is sent");

    // "No correction" on keys while the board has Yours: each key gets the none entry.
    ui.invoke_keys_none();
    assert_eq!(ui.get_keys_chosen(), 0);
    ui.invoke_keys_choose_switch();
    assert!(!sw.get_picker_open(), "no key, no list");
    click(&rig.window, at(KeyId::KeyG));
    ui.invoke_keys_choose_switch();
    assert_eq!(sw.get_picker_title(), "Which switch has this key?");
    sw.invoke_pick("".into());
    let sent = rig.sent_switch("d1").expect("the board keeps its switch");
    assert_eq!(sent.id, "yours/kailh-speed-silver");
    assert_eq!(sent.keys.len(), 1);
    assert!(
        sent.keys
            .values()
            .all(|k| k.gains == NEUTRAL && k.name == "No correction")
    );
    sent.validate().unwrap();

    // The daemon refuses one: the page shows what the board has.
    set(sent.clone());
    ui.invoke_keys_choose_switch();
    sw.invoke_pick("wooting/lekker-l60".into());
    let (_, tag) = rig.take().remove(0);
    assert_eq!(groups(&rig)[0].1, "Lekker L60");
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Error("device is busy".into()),
    ));
    assert_eq!(groups(&rig)[0].1, "No correction");
    assert!(error(&rig.window).contains("device is busy"));

    // Leaving sends nothing. The setup tells that keys differ.
    press_key(&rig.window, Key::Escape);
    assert_eq!(ui.get_page(), KeyboardPage::Setup);
    assert!(rig.take().is_empty());
    assert_eq!(line(&rig).1, "Measured once, 1 key left out");

    // A whole-board pick keeps the keys that differ, in the one request.
    click(&rig.window, CHANGE_AT);
    sw.invoke_pick("wooting/lekker-l60".into());
    let whole = rig.sent_switch("d1").unwrap();
    assert_eq!(whole.id, "wooting/lekker-l60");
    assert_eq!(whole.keys, sent.keys);
    set(whole);

    // The page on a board that already has keys lists them.
    open_keys(&rig);
    assert_eq!(groups(&rig), [("G".to_owned(), "No correction".to_owned())]);
    shot_both("kb-keys-existing", &rig.window);

    // The keyboard gets another layout: the keys on show are not its keys any more.
    let mut other = device("d1", "Wooting 60HE", DeviceStatus::Ready, None);
    other.layout.as_mut().unwrap().id = "sample-60-iso".into();
    rig.set_device(other);
    assert_eq!(ui.get_page(), KeyboardPage::Setup);
}

/// Keys are chosen with the arrow keys and Space, their switch with the arrow keys and Enter.
#[test]
fn single_keys_without_a_mouse() {
    let rig = Rig::new(None);
    let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL);
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade),
    ));
    go(&rig.window, Screen::Keyboard);
    settle();
    rig.take();
    open_keys(&rig);
    let w = &rig.window;
    press_key(w, Key::RightArrow);
    press_text(w, " ");
    press_key(w, Key::RightArrow);
    press_text(w, " ");
    assert_eq!(chosen_on_stage(w).len(), 2);
    // Tab leaves the stage for the head (back, "Done") and the dock ("Select none", "Choose a switch").
    for _ in 0..4 {
        press_key(w, Key::Tab);
    }
    // The theme is set before the dialog opens: the stage rests under it.
    set_dark(w, false);
    shot("kb-keys-focus-light");
    press_text(w, "\n");
    shot("kb-switches-light");
    set_dark(w, true);
    assert!(rig.sw().get_picker_open());
    press_text(w, "l60");
    press_text(w, "\n");
    let sent = rig.sent_switch("d1").expect("a setting");
    assert_eq!(sent.keys.len(), 2);
    assert!(sent.keys.values().all(|k| k.id == "wooting/lekker-l60"));
}

/// The page of single keys, where G just got another switch: its "Undo" is on screen. The tag of the request.
fn change_one_key(rig: &Rig) -> Tag {
    let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL);
    rig.set_device(device(
        "d1",
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade),
    ));
    go(&rig.window, Screen::Keyboard);
    open_keys(rig);
    let layout = sample::ansi_60(false);
    click(&rig.window, key_at(&rig.window, &layout, KeyId::KeyG));
    rig.ui().invoke_keys_choose_switch();
    rig.sw().invoke_pick("wooting/lekker-l60".into());
    let (_, tag) = rig.take().remove(0);
    assert_eq!(shell(&rig.window).get_toast_action(), "Undo");
    tag
}

/// Another switch for the whole board, picked in the setup, and the daemon takes it.
fn pick_for_the_board(rig: &Rig) {
    press_key(&rig.window, Key::Escape);
    rig.ui().invoke_choose_switch();
    rig.sw().invoke_pick("wooting/lekker-l60".into());
    rig.sent_switch("d1").expect("the board has a switch");
}

/// The message on screen and its button.
fn message(rig: &Rig) -> (bool, String, String) {
    let shell = shell(&rig.window);
    let open = shell.get_toast_open();
    let shown = |text: SharedString| if open { text.into() } else { String::new() };
    (
        open,
        shown(shell.get_toast_text()),
        shown(shell.get_toast_action()),
    )
}

fn refuse(rig: &Rig, tag: Tag) {
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Error("device is busy".into()),
    ));
    assert!(error(&rig.window).contains("device is busy"));
}

#[test]
fn a_refused_switch_takes_its_undo_along() {
    let rig = Rig::new(None);
    let tag = change_one_key(&rig);
    refuse(&rig, tag);
    advance(9_000);
    slint::platform::update_timers_and_animations();
    assert_eq!(message(&rig), (false, String::new(), String::new()));
}

#[test]
fn a_refused_switch_leaves_no_undo_before_a_change_of_the_board() {
    let rig = Rig::new(None);
    let tag = change_one_key(&rig);
    refuse(&rig, tag);
    pick_for_the_board(&rig);
    assert_eq!(
        message(&rig),
        (true, "Corrected for Lekker L60".into(), String::new())
    );
}

#[test]
fn a_switch_that_changed_but_was_not_saved_keeps_its_undo_and_says_so() {
    let rig = Rig::new(None);
    let tag = change_one_key(&rig);
    rig.app.handle(Incoming::Reply(
        tag,
        Response::Applied("it was not saved: disk full".into()),
    ));
    assert!(error(&rig.window).contains("disk full"));
    // The error goes first, then the message with "Undo" is back.
    advance(9_000);
    slint::platform::update_timers_and_animations();
    assert_eq!(message(&rig), (true, "G: Lekker L60".into(), "Undo".into()));
}

/// Replies come in the order of the requests: the first one here is about the older change.
#[test]
fn the_refusal_of_an_older_switch_leaves_the_undo_of_the_newer_one() {
    let rig = Rig::new(None);
    let older = change_one_key(&rig);
    rig.ui().invoke_keys_same();
    let (_, newer) = rig.take().remove(0);
    refuse(&rig, older);
    advance(9_000);
    slint::platform::update_timers_and_animations();
    assert_eq!(
        message(&rig),
        (true, "G: same as the others".into(), "Undo".into())
    );
    refuse(&rig, newer);
    advance(9_000);
    slint::platform::update_timers_and_animations();
    assert_eq!(message(&rig), (false, String::new(), String::new()));
}

#[test]
fn a_newer_switch_ends_an_undo_that_waits_behind_an_error() {
    let rig = Rig::new(None);
    change_one_key(&rig);
    rig.app.handle(Incoming::Reply(
        Tag::SetSettings,
        Response::Error("disk full".into()),
    ));
    assert!(error(&rig.window).contains("disk full"));
    pick_for_the_board(&rig);
    assert_eq!(
        message(&rig),
        (true, "Corrected for Lekker L60".into(), String::new())
    );
}
