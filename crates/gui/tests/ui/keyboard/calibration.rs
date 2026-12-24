//! The calibration (`docs/SWITCHES.md` 5, 6): the three rounds with the pattern each step sends, Back, the
//! sliders and their 30 per second pace, Save (the file, `SetSwitch`, the end of the override, the toast with Undo),
//! leaving, every error, and the whole of it with the mouse alone and with the keys alone.

use gui::{CalPhase, KeyboardPage, Screen, Stage, app::Tag, client::Incoming, sample};
use led_core::{
    DeviceId, KeyId,
    device::DeviceStatus,
    ipc::{Request, Response},
    switches::{CalibrationPattern, How, NEUTRAL, SwitchFile, SwitchSetting},
};
use slint::{ComponentHandle, Model as _, platform::Key};

use super::{
    desk::{chosen_on_stage, key_at},
    rig::{self, Rig},
};
use crate::support::{
    HEIGHT, WIDTH, advance, click, go, key, press_alt, press_key, press_text, resize, settle,
    shell, shot_both,
};

const D1: &str = "d1";
const PROGRESS_FINE: &str = "Result after 3 rounds";
const PROGRESS_HAND: &str = "Adjusting by hand";

// Places in the 1100 x 700 window: "Make white look white" of the setup, the main button of the head, the blocks of
// the dock, the left end of the slider "Cool to warm".
const WHITE_AT: (f32, f32) = (560.0, 630.0);
const NEXT_AT: (f32, f32) = (1000.0, 82.0);
const COOLER_AT: (f32, f32) = (380.0, 602.0);

fn block_at(i: usize) -> (f32, f32) {
    (95.0 + 114.0 * i as f32, 610.0)
}

fn id() -> DeviceId {
    DeviceId(D1.into())
}

fn jade() -> SwitchSetting {
    SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// What the calibration asked of the daemon since the last call, each `ShowCalibration` and `EndCalibration` answered
/// `Ok` like the daemon does.
fn requests(rig: &Rig) -> Vec<Request> {
    rig.take_all()
        .into_iter()
        .map(|(request, tag)| {
            if matches!(tag, Tag::CalShow(_) | Tag::CalEnd(_)) {
                rig.app.handle(Incoming::Reply(tag, Response::Ok));
            }
            request
        })
        .collect()
}

/// The patterns of the `ShowCalibration` requests, in order; any other request is a failure of the test.
fn patterns(rig: &Rig) -> Vec<CalibrationPattern> {
    requests(rig)
        .into_iter()
        .map(|r| match r {
            Request::ShowCalibration {
                device, pattern, ..
            } => {
                assert_eq!(device, id());
                pattern
            }
            other => panic!("not a ShowCalibration: {other:?}"),
        })
        .collect()
}

fn grid(p: &CalibrationPattern) -> ([f32; 2], f32) {
    match p {
        CalibrationPattern::Grid { center, step } => (*center, *step),
        other => panic!("not a grid: {other:?}"),
    }
}

fn uniform(p: &CalibrationPattern) -> [f32; 2] {
    match p {
        CalibrationPattern::Uniform { uv } => *uv,
        other => panic!("not one white: {other:?}"),
    }
}

/// "Make white look white" and the layout the daemon answers; the first pattern is shown on the way.
fn open(rig: &Rig) -> Vec<CalibrationPattern> {
    rig.ui().invoke_calibrate();
    let sent = rig.take_all();
    assert_eq!(sent.len(), 1, "the layout first: {sent:?}");
    assert!(matches!(
        &sent[0],
        (Request::GetLayout { layout_id: None, .. }, Tag::CalLayout(d)) if *d == id()
    ));
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(id()),
        Response::Layout(sample::ansi_60(false)),
    ));
    settle();
    assert!(is_open(rig));
    patterns(rig)
}

fn is_open(rig: &Rig) -> bool {
    rig.ui().get_page() == KeyboardPage::Calibrate
}

fn refuse(rig: &Rig, message: &str) {
    rig.app.handle(Incoming::Reply(
        Tag::CalShow(id()),
        Response::Error(message.into()),
    ));
    settle();
}

fn saved_file(rig: &Rig, slug: &str) -> SwitchFile {
    let text = std::fs::read_to_string(rig.yours.join(format!("{slug}.json"))).unwrap();
    SwitchFile::parse(&text).unwrap()
}

#[test]
fn calibration_through_the_window() {
    let rig = Rig::new(None);
    let tokens = rig.window.global::<gui::Tokens>();
    let (sw, ui) = (rig.sw(), rig.ui());
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));
    go(&rig.window, Screen::Keyboard);
    settle();
    rig.take_all();
    assert!(!tokens.get_reduced_motion());
    // The OS setting changes while the app runs: the next focus of the window picks it up.
    rig.host.reduced_motion.set(true);
    rig.app.refresh_reduced_motion();
    assert!(tokens.get_reduced_motion());
    rig.host.reduced_motion.set(false);
    rig.app.refresh_reduced_motion();
    assert!(!tokens.get_reduced_motion());

    // Round 1: nine candidates around the switch the board has; nothing to go back to, nothing to go on with yet.
    let shown = open(&rig);
    assert_eq!(shown.len(), 1);
    let (center, step) = grid(&shown[0]);
    assert!(near(center[0], 0.0) && near(center[1], 0.0) && near(step, 0.4));
    assert_eq!(sw.get_cal_phase(), CalPhase::Grid);
    assert_eq!(sw.get_cal_progress(), "Round 1 of 3");
    assert_eq!(sw.get_cal_pace(), "Big steps");
    assert_eq!(sw.get_cal_name(), "Magnetic Jade (calibrated)");
    assert!(!sw.get_cal_can_back() && !sw.get_cal_can_next() && sw.get_cal_can_widen());
    nine_blocks(&rig);

    // The arrow keys move the pick (roving focus from E); Enter goes on.
    press_text(&rig.window, &key(Key::RightArrow));
    assert!(sw.get_cal_can_next());
    assert_eq!(picked(&rig), Some(5), "F is warmer");
    assert!(requests(&rig).is_empty(), "picking sends nothing");
    press_text(&rig.window, "\n");
    let shown = patterns(&rig);
    assert_eq!(shown.len(), 1);
    let (center, step) = grid(&shown[0]);
    assert!(near(center[0], 0.4) && near(center[1], 0.0) && near(step, 0.2));
    assert_eq!(sw.get_cal_progress(), "Round 2 of 3");
    assert_eq!(sw.get_cal_pace(), "Smaller steps");

    // Alt+Left is Back, with the pick kept; Next without a pick sends nothing.
    press_alt(&rig.window, &key(Key::LeftArrow));
    let shown = patterns(&rig);
    assert_eq!(shown.len(), 1);
    assert!(near(grid(&shown[0]).1, 0.4));
    assert_eq!(picked(&rig), Some(5));
    sw.invoke_cal_next();
    assert_eq!(patterns(&rig).len(), 1);
    sw.invoke_cal_next();
    assert!(requests(&rig).is_empty(), "round 2 has no pick yet");

    // Round 3 ends with "Next: fine-tune".
    sw.invoke_cal_choose(4);
    sw.invoke_cal_next();
    let shown = patterns(&rig);
    assert!(near(grid(&shown[0]).1, 0.1));
    sw.invoke_cal_choose(2);
    assert!(sw.get_cal_last());
    sw.invoke_cal_next();
    let shown = patterns(&rig);
    assert_eq!(sw.get_cal_phase(), CalPhase::Fine);
    assert_eq!(sw.get_cal_progress(), PROGRESS_FINE);
    let landed = uniform(&shown[0]);
    assert!(near(sw.get_cal_u(), landed[0]) && near(sw.get_cal_v(), landed[1]));

    // A burst of slider moves: the first goes out at once, the rest as one frame when 1/30 s has passed.
    for _ in 0..10 {
        sw.invoke_cal_nudge(0, 0.05);
    }
    let first = patterns(&rig);
    assert_eq!(first.len(), 1, "30 per second at most");
    settle();
    let last = patterns(&rig);
    assert_eq!(last.len(), 1, "the latest value follows");
    assert!(near(uniform(&last[0])[0], landed[0] + 0.5), "{last:?}");
    assert!(near(sw.get_cal_u(), landed[0] + 0.5));
    sw.invoke_cal_reset();
    assert!(near(uniform(&patterns(&rig)[0])[0], landed[0]));

    // The name and author are cut at 64 characters.
    sw.set_cal_name("x".repeat(80).into());
    sw.invoke_cal_name_edited("x".repeat(80).into());
    assert_eq!(sw.get_cal_name().chars().count(), 64);
    sw.set_cal_name("Jade tuned".into());
    sw.set_cal_author("Ada".into());

    // Save: the file in Yours, the switch on the board, the override over, a toast with Undo.
    sw.invoke_cal_save();
    let sent = rig.take_all();
    assert_eq!(sent.len(), 2, "{sent:?}");
    let Request::SetSwitch { device, switch } = &sent[0].0 else {
        panic!("SetSwitch first: {sent:?}");
    };
    assert_eq!(*device, id());
    let switch = switch.clone().expect("the new switch");
    assert_eq!(switch.id, "yours/jade-tuned");
    assert_eq!(switch.name, "Jade tuned");
    assert!(matches!(&sent[1].0, Request::EndCalibration { device } if *device == id()));
    assert!(!is_open(&rig));
    let file = saved_file(&rig, "jade-tuned");
    assert_eq!(file.name, "Jade tuned");
    assert_eq!(file.maker, "Gateron");
    assert_eq!(file.calibrations.len(), 1);
    let made = &file.calibrations[0];
    assert_eq!(
        (made.how, made.board.as_str(), made.author.as_str()),
        (How::Eye3x3, "sample-60-ansi", "Ada")
    );
    assert_eq!(made.date.len(), 10);
    assert!(
        made.gains
            .iter()
            .zip(switch.gains)
            .all(|(a, b)| near(*a, b))
    );
    assert_eq!(
        shell(&rig.window).get_toast_text(),
        "Saved. Wooting 60HE now uses Jade tuned."
    );
    assert_eq!(shell(&rig.window).get_toast_action(), "Undo");
    rig.app
        .handle(Incoming::Reply(Tag::SetSwitch(id()), Response::Ok));
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(switch),
    ));
    shot_both("kb-calibrate-saved", &rig.window);

    // Undo puts the setting from before back; the file stays.
    shell(&rig.window).invoke_toast_clicked();
    let undone = rig.sent_switch(D1).expect("the old switch is back");
    assert_eq!(undone.id, "gateron/magnetic-jade");
    assert!(rig.yours.join("jade-tuned.json").exists());
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));

    // The author is remembered; Esc cancels and ends the override, saving nothing.
    open(&rig);
    assert_eq!(sw.get_cal_author(), "Ada");
    press_text(&rig.window, &key(Key::Escape));
    assert!(!is_open(&rig));
    let sent = requests(&rig);
    assert!(matches!(sent.as_slice(), [Request::EndCalibration { device }] if *device == id()));
    assert_eq!(
        std::fs::read_dir(&rig.yours)
            .unwrap()
            .filter(|e| e
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "json"))
            .count(),
        1
    );

    // Adjust by hand: the sliders at the start, Reset, Back to round 1, and a save that says it was by hand.
    open(&rig);
    sw.invoke_cal_by_hand();
    assert!(near(uniform(&patterns(&rig)[0])[0], 0.0));
    assert_eq!(sw.get_cal_progress(), PROGRESS_HAND);
    sw.invoke_cal_nudge(1, 0.2);
    settle();
    assert!(near(uniform(patterns(&rig).last().unwrap())[1], 0.2));
    sw.invoke_cal_reset();
    assert!(near(uniform(&patterns(&rig)[0])[1], 0.0));
    sw.invoke_cal_back();
    assert!(near(grid(&patterns(&rig)[0]).1, 0.4));
    assert_eq!(sw.get_cal_phase(), CalPhase::Grid);
    sw.invoke_cal_by_hand();
    patterns(&rig);
    sw.invoke_cal_nudge(0, 0.25);
    settle();
    patterns(&rig);
    sw.invoke_cal_save();
    let sent = rig.take_all();
    assert_eq!(sent.len(), 2, "{sent:?}");
    let by_hand = saved_file(&rig, "magnetic-jade-calibrated");
    assert_eq!(by_hand.calibrations[0].how, How::EyeManual);
    rig.app
        .handle(Incoming::Reply(Tag::SetSwitch(id()), Response::Ok));
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));

    // The toast has a button: once its timer fired, the button does nothing (the action went with it).
    assert_eq!(shell(&rig.window).get_toast_action(), "Undo");
    advance(9_000);
    slint::platform::update_timers_and_animations();
    assert!(!shell(&rig.window).get_toast_open());
    shell(&rig.window).invoke_toast_clicked();
    assert!(rig.take_all().is_empty());

    // The daemon refuses: its words are the reason on screen, and the override is not ours to end.
    for words in [
        "Finish the layout check first.",
        "Calibration is already running from another window.",
    ] {
        open(&rig);
        refuse(&rig, words);
        assert_eq!(sw.get_cal_phase(), CalPhase::Error);
        assert_eq!(sw.get_cal_error(), words);
        ui.invoke_leave();
        assert!(!is_open(&rig));
        assert!(requests(&rig).is_empty(), "nothing started, nothing to end");
    }

    // The keyboard goes away or changes layout: the daemon ended the override, so nothing is sent.
    open(&rig);
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Disconnected,
        Some(jade()),
    ));
    assert_eq!(sw.get_cal_phase(), CalPhase::Error);
    assert_eq!(
        sw.get_cal_error(),
        "Keyboard disconnected. Your lighting is unchanged."
    );
    ui.invoke_leave();
    assert!(requests(&rig).is_empty());
    ui.invoke_calibrate();
    assert!(
        rig.take_all().is_empty(),
        "an unplugged keyboard cannot show colours"
    );

    // The driver goes: it has no layout then, which is not "the layout changed".
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));
    rig.take_all();
    open(&rig);
    let mut gone = rig::device(D1, "Wooting 60HE", DeviceStatus::SdkMissing, Some(jade()));
    gone.layout = None;
    rig.set_device(gone);
    assert_eq!(sw.get_cal_phase(), CalPhase::Error);
    assert_eq!(
        sw.get_cal_error(),
        "The keyboard's driver is gone. Install it again to calibrate."
    );
    ui.invoke_leave();
    assert!(requests(&rig).is_empty());

    // A layout with no letter keys: the reason, and no pattern.
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));
    rig.take_all();
    ui.invoke_calibrate();
    rig.take_all();
    let mut bare = sample::ansi_60(false);
    bare.keys.clear();
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(id()),
        Response::Layout(bare),
    ));
    settle();
    assert_eq!(sw.get_cal_phase(), CalPhase::Error);
    assert_eq!(
        sw.get_cal_error(),
        "This keyboard has no letter keys to calibrate on."
    );
    assert!(requests(&rig).is_empty());
    ui.invoke_leave();
    assert!(!is_open(&rig));

    // A refusal that arrives after leaving does not open it again. The pattern was in flight when
    // the user left.
    open(&rig);
    sw.invoke_cal_choose(4);
    sw.invoke_cal_next();
    let in_flight = rig.take_all();
    assert!(
        in_flight
            .iter()
            .any(|(_, tag)| matches!(tag, Tag::CalShow(_)))
    );
    ui.invoke_leave();
    rig.take_all();
    refuse(&rig, "Board is not connected");
    assert!(!is_open(&rig), "a late refusal opens nothing");
    // Nor does a layout refusal that nobody waits for any more.
    ui.invoke_calibrate();
    rig.take_all();
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(id()),
        Response::Error("Finish the layout check first.".into()),
    ));
    settle();
    assert_eq!(sw.get_cal_phase(), CalPhase::Error);
    assert_eq!(sw.get_cal_error(), "Finish the layout check first.");
    ui.invoke_leave();
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(id()),
        Response::Error("Finish the layout check first.".into()),
    ));
    settle();
    assert!(!is_open(&rig), "no request is waiting for that layout");
    assert!(requests(&rig).is_empty());

    // A slider that stays where it is sends no frame: a drag inside one step, and the keys at the limit.
    open(&rig);
    sw.invoke_cal_by_hand();
    requests(&rig);
    for i in 0..20 {
        sw.invoke_cal_slide(0, 0.001 * i as f32);
        settle();
    }
    assert!(
        requests(&rig).is_empty(),
        "every value snaps to where it is"
    );
    sw.invoke_cal_nudge(0, 100.0);
    settle();
    assert_eq!(
        patterns(&rig).len(),
        1,
        "the move to the limit is one frame"
    );
    for _ in 0..5 {
        sw.invoke_cal_nudge(0, 0.05);
        settle();
    }
    assert!(requests(&rig).is_empty(), "nowhere to go at the limit");
    ui.invoke_leave();
    requests(&rig);

    // Export: the file goes where the host says, whole; the screen stays; Cancel in the file dialog does nothing.
    open(&rig);
    sw.invoke_cal_by_hand();
    requests(&rig);
    sw.set_cal_name("Jade out".into());
    let out = rig.dir.path().join("out").join("jade-out.json");
    *rig.host.save_to.borrow_mut() = Some(out.clone());
    sw.invoke_cal_export();
    assert_eq!(
        rig.host.suggested.borrow().last().map(String::as_str),
        Some("jade-out.json")
    );
    let exported = SwitchFile::parse(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(
        (exported.id.as_str(), exported.name.as_str()),
        ("yours/jade-out", "Jade out")
    );
    assert_eq!(
        std::fs::read_dir(out.parent().unwrap()).unwrap().count(),
        1,
        "no temp file is left"
    );
    assert!(is_open(&rig));
    assert_eq!(
        shell(&rig.window).get_toast_text(),
        "Exported to jade-out.json"
    );
    let asked = rig.host.suggested.borrow().len();
    sw.invoke_cal_export();
    assert_eq!(rig.host.suggested.borrow().len(), asked + 1);
    assert_eq!(std::fs::read_dir(out.parent().unwrap()).unwrap().count(), 1);
    ui.invoke_leave();
    requests(&rig);
}

/// The block that is picked on the screen.
fn picked(rig: &Rig) -> Option<usize> {
    rig.sw().get_cal_cells().iter().position(|c| c.picked)
}

/// The nine blocks: a letter on a key of each, and names that differ for each of them.
fn nine_blocks(rig: &Rig) {
    let cells: Vec<_> = rig.sw().get_cal_cells().iter().collect();
    let letters: Vec<_> = cells.iter().map(|c| c.letter.to_string()).collect();
    assert_eq!(letters, ["A", "B", "C", "D", "E", "F", "G", "H", "I"]);
    let words: std::collections::BTreeSet<_> = cells.iter().map(|c| c.words.clone()).collect();
    assert_eq!(words.len(), 9, "{words:?}");
    let keys = rig.window.global::<Stage>().get_keys();
    assert_eq!(keys.row_count(), sample::ansi_60(false).keys.len());
}

const MIDDLE: [KeyId; 9] = [
    KeyId::KeyW,
    KeyId::KeyU,
    KeyId::BracketLeft,
    KeyId::KeyS,
    KeyId::KeyH,
    KeyId::Semicolon,
    KeyId::KeyX,
    KeyId::KeyB,
    KeyId::Period,
];

fn ready() -> Rig {
    let rig = Rig::new(None);
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));
    go(&rig.window, Screen::Keyboard);
    settle();
    rig.take_all();
    rig
}

fn saved(rig: &Rig) -> SwitchSetting {
    let sent = rig.take_all();
    assert_eq!(sent.len(), 2, "{sent:?}");
    let Request::SetSwitch { switch, .. } = &sent[0].0 else {
        panic!("SetSwitch first: {sent:?}");
    };
    assert!(!is_open(rig));
    switch.clone().expect("the new switch")
}

/// From the setup to the saved switch with clicks only. The places are those of the 1100 x 700 window.
#[test]
fn a_calibration_with_the_mouse_alone() {
    let rig = ready();
    let (sw, w) = (rig.sw(), &rig.window);
    let layout = sample::ansi_60(false);
    click(w, WHITE_AT);
    let (_, tag) = rig.take_all().remove(0);
    rig.app
        .handle(Incoming::Reply(tag, Response::Layout(layout.clone())));
    settle();
    assert_eq!(patterns(&rig).len(), 1);
    shot_both("kb-calibrate", w);
    // "None look white" lights nine others, once; "Back a round" takes its place.
    const RIGHT_AT: (f32, f32) = (999.0, 540.0);
    click(w, RIGHT_AT);
    assert_eq!(patterns(&rig).len(), 1);
    assert_eq!(shell(w).get_toast_text(), "Nine other blocks are lit now");
    assert!(!sw.get_cal_can_widen() && sw.get_cal_can_back());
    click(w, RIGHT_AT);
    assert_eq!(patterns(&rig).len(), 1);
    assert!(sw.get_cal_can_widen() && !sw.get_cal_can_back());
    // Every block can be chosen on the picture of the keyboard...
    for (i, key) in MIDDLE.into_iter().enumerate() {
        click(w, key_at(w, &layout, key));
        assert_eq!(picked(&rig), Some(i), "{key:?}");
        assert!(chosen_on_stage(w).len() >= 2, "the whole block is marked");
    }
    // ... and in the row below it.
    for i in 0..9 {
        click(w, block_at(i));
        assert_eq!(picked(&rig), Some(i));
    }
    click(w, block_at(5));
    shot_both("kb-calibrate-picked", w);
    for round in 1..=3 {
        assert_eq!(sw.get_cal_round(), round);
        click(w, block_at(5));
        if round == 3 {
            shot_both("kb-calibrate-third", w);
        }
        click(w, NEXT_AT);
        assert_eq!(patterns(&rig).len(), 1);
    }
    assert_eq!(sw.get_cal_phase(), CalPhase::Fine);
    shot_both("kb-calibrate-fine", w);
    resize(900, 600);
    shot_both("kb-calibrate-fine-900x600", w);
    resize(WIDTH, HEIGHT);
    settle();
    let before = sw.get_cal_u();
    click(w, COOLER_AT);
    settle();
    assert!(sw.get_cal_u() < before, "a click on the track moves it");
    assert!(!patterns(&rig).is_empty());
    click(w, NEXT_AT);
    assert_eq!(saved(&rig).id, "yours/magnetic-jade-calibrated");
}

/// The same with the keys only.
#[test]
fn a_calibration_with_the_keys_alone() {
    let rig = ready();
    let (sw, w) = (rig.sw(), &rig.window);
    // From "Check it": Change, Change of the switches, Make white look white. The board has one layout.
    let mut tabs = 0;
    while rig.take_all().is_empty() {
        tabs += 1;
        assert!(tabs < 6, "Tab reaches it");
        press_key(w, Key::Tab);
        if rig.ui().get_page() == KeyboardPage::Setup && tabs >= 2 {
            press_text(w, "\n");
            if rig.sw().get_picker_open() {
                press_key(w, Key::Escape);
            }
        }
    }
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(id()),
        Response::Layout(sample::ansi_60(false)),
    ));
    settle();
    assert_eq!(patterns(&rig).len(), 1);
    // The blocks have the focus. Left and right go along the row, up and down as the blocks lie on the keyboard.
    press_key(w, Key::LeftArrow);
    assert_eq!(picked(&rig), Some(3));
    press_key(w, Key::DownArrow);
    assert_eq!(picked(&rig), Some(6));
    press_key(w, Key::RightArrow);
    press_key(w, Key::RightArrow);
    assert_eq!(picked(&rig), Some(8));
    press_key(w, Key::RightArrow);
    assert_eq!(picked(&rig), Some(8), "I is the last one");
    press_key(w, Key::UpArrow);
    assert_eq!(picked(&rig), Some(5));
    press_text(w, "\n");
    for round in 2..=3 {
        assert_eq!(sw.get_cal_round(), round);
        press_key(w, Key::RightArrow);
        press_text(w, "\n");
    }
    assert_eq!(sw.get_cal_phase(), CalPhase::Fine);
    patterns(&rig);
    // The wheel has the focus; "Reset" and the first slider come next. Page Up takes the larger step there.
    let u = sw.get_cal_u();
    press_key(w, Key::LeftArrow);
    assert!(sw.get_cal_u() < u, "left is cooler");
    press_key(w, Key::Tab);
    press_text(w, "\n");
    assert!(near(sw.get_cal_u(), u));
    press_key(w, Key::Tab);
    let (u, v) = (sw.get_cal_u(), sw.get_cal_v());
    press_key(w, Key::LeftArrow);
    assert!(near(sw.get_cal_u(), u - 0.05));
    press_key(w, Key::PageUp);
    assert!(near(sw.get_cal_u(), u + 0.15));
    press_key(w, Key::Tab);
    press_key(w, Key::RightArrow);
    assert!(near(sw.get_cal_v(), v + 0.05));
    // The keys to leave out, then the name; its text is selected or gets the new letters at the end.
    press_key(w, Key::Tab);
    press_key(w, Key::Tab);
    press_text(w, "!");
    assert!(sw.get_cal_name().contains('!'), "{}", sw.get_cal_name());
    settle();
    patterns(&rig);
    // Back over the keys to leave out, the sliders, "Reset" and the wheel to "Save".
    for _ in 0..6 {
        press_key(w, Key::Backtab);
    }
    press_text(w, "\n");
    let _ = saved(&rig);
}

/// The "Undo" of a save goes with a refused `SetSwitch`, like that of single keys.
#[test]
fn a_refused_save_offers_no_undo() {
    let rig = Rig::new(None);
    rig.set_device(rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));
    go(&rig.window, Screen::Keyboard);
    open(&rig);
    rig.sw().invoke_cal_by_hand();
    rig.sw().invoke_cal_nudge(0, 0.25);
    settle();
    rig.sw().invoke_cal_save();
    assert_eq!(shell(&rig.window).get_toast_action(), "Undo");
    rig.app.handle(Incoming::Reply(
        Tag::SetSwitch(id()),
        Response::Error("device is busy".into()),
    ));
    advance(9_000);
    slint::platform::update_timers_and_animations();
    assert!(!shell(&rig.window).get_toast_open());
}
