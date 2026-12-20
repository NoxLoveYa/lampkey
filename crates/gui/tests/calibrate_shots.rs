//! The calibration dialog through the whole GUI, off-screen (`docs/SWITCHES.md` §5, §6): the three rounds with the
//! pattern each step sends, Back, the sliders and their 30 per second pace, Save (the file, `SetSwitch`, the end of
//! the override, the toast with Undo), Cancel and every error. A recording daemon stands in for the real one: no
//! keyboard is touched and no OS window opens. Screens go to `crates/gui/target-shots/switches-cal-*.png`.
//!
//! One `#[test]` only: a process can set the Slint platform once.

mod switch_rig;

use gui::{CalPhase, Screen, app::Tag, client::Incoming, sample};
use led_core::{
    DeviceId,
    device::DeviceStatus,
    ipc::{Request, Response},
    switches::{CalibrationPattern, How, NEUTRAL, SwitchFile, SwitchSetting},
};
use slint::platform::Key;
use std::sync::atomic::Ordering;
use switch_rig::{CLOCK_MS, Rig, key, press_alt, press_text, settle, shot_both};

const D1: &str = "d1";

fn id() -> DeviceId {
    DeviceId(D1.into())
}

fn jade() -> SwitchSetting {
    SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// What the dialog asked of the daemon since the last call, each `ShowCalibration` and `EndCalibration` answered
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
            Request::ShowCalibration { device, pattern } => {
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

/// "Calibrate…" and the layout the daemon answers; the first pattern is shown on the way.
fn open(rig: &Rig) -> Vec<CalibrationPattern> {
    rig.sw().invoke_calibrate(D1.into());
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
    assert!(rig.sw().get_cal_open());
    patterns(rig)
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
    let model = rig.model();
    let sw = rig.sw();
    rig.set_device(switch_rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));
    model.set_screen(Screen::Devices);
    settle();
    rig.take_all();
    assert!(!model.get_reduced_motion());
    // The OS setting changes while the app runs: the next focus of the window picks it up.
    rig.host.reduced_motion.set(true);
    rig.app.refresh_reduced_motion();
    assert!(model.get_reduced_motion());
    rig.host.reduced_motion.set(false);
    rig.app.refresh_reduced_motion();
    assert!(!model.get_reduced_motion());

    // Round 1: nine candidates around the switch the board has; nothing to go back to, nothing to go on with yet.
    let shown = open(&rig);
    assert_eq!(shown.len(), 1);
    let (center, step) = grid(&shown[0]);
    assert!(near(center[0], 0.0) && near(center[1], 0.0) && near(step, 0.4));
    assert_eq!(sw.get_cal_phase(), CalPhase::Grid);
    assert_eq!(sw.get_cal_progress(), "Round 1 of 3 · big steps");
    assert_eq!(sw.get_cal_subtitle(), "Wooting 60HE · Magnetic Jade");
    assert_eq!(sw.get_cal_name(), "Magnetic Jade (calibrated)");
    assert!(!sw.get_cal_can_back() && !sw.get_cal_can_next() && sw.get_cal_can_widen());
    shot_both("switches-cal-1", &model);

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
    assert_eq!(sw.get_cal_progress(), "Round 2 of 3 · smaller steps");
    assert_eq!(
        sw.get_cal_round_hint(),
        "Top row greener, bottom row more magenta."
    );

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

    // Round 3 ends with "Use this".
    sw.invoke_cal_choose(4);
    sw.invoke_cal_next();
    let shown = patterns(&rig);
    assert!(near(grid(&shown[0]).1, 0.1));
    sw.invoke_cal_choose(2);
    assert!(sw.get_cal_last());
    shot_both("switches-cal-3", &model);
    sw.invoke_cal_next();
    let shown = patterns(&rig);
    assert_eq!(sw.get_cal_phase(), CalPhase::Fine);
    assert_eq!(sw.get_cal_progress(), "Result after 3 rounds");
    assert_eq!(sw.get_cal_started(), "Started at Magnetic Jade");
    let landed = uniform(&shown[0]);
    assert!(near(sw.get_cal_u(), landed[0]) && near(sw.get_cal_v(), landed[1]));
    assert!(
        sw.get_cal_gains().starts_with("R "),
        "{}",
        sw.get_cal_gains()
    );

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
    assert!(!sw.get_cal_open());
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
        model.get_snack_text(),
        "Saved. Wooting 60HE now uses Jade tuned."
    );
    assert_eq!(model.get_snack_action(), "Undo");
    rig.app
        .handle(Incoming::Reply(Tag::SetSwitch(id()), Response::Ok));
    rig.set_device(switch_rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(switch),
    ));
    shot_both("switches-cal-saved", &model);

    // Undo puts the setting from before back; the file stays.
    model.invoke_snack_action_clicked();
    let undone = rig.sent_switch(D1).expect("the old switch is back");
    assert_eq!(undone.id, "gateron/magnetic-jade");
    assert!(rig.yours.join("jade-tuned.json").exists());
    rig.set_device(switch_rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));

    // The author is remembered; Esc cancels and ends the override, saving nothing.
    open(&rig);
    assert_eq!(sw.get_cal_author(), "Ada");
    press_text(&rig.window, &key(Key::Escape));
    assert!(!sw.get_cal_open());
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
    assert_eq!(sw.get_cal_progress(), "Adjusting by hand");
    sw.invoke_cal_nudge(1, 0.2);
    settle();
    assert!(near(uniform(patterns(&rig).last().unwrap())[1], 0.2));
    shot_both("switches-cal-manual", &model);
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
    rig.set_device(switch_rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));

    // The toast has a button: once its timer fired, the button does nothing (the action went with it).
    assert_eq!(model.get_snack_action(), "Undo");
    CLOCK_MS.fetch_add(9_000, Ordering::Relaxed);
    slint::platform::update_timers_and_animations();
    assert!(!model.get_snack_open());
    model.invoke_snack_action_clicked();
    assert!(rig.take_all().is_empty());

    // The daemon refuses: its words are the dialog's, and the override is not ours to end.
    for words in [
        "Finish the layout check first.",
        "Calibration is already running from another window.",
    ] {
        open(&rig);
        refuse(&rig, words);
        assert_eq!(sw.get_cal_phase(), CalPhase::Error);
        assert_eq!(sw.get_cal_error(), words);
        sw.invoke_cal_cancel();
        assert!(!sw.get_cal_open());
        assert!(requests(&rig).is_empty(), "nothing started, nothing to end");
    }

    // The keyboard goes away or changes layout: the daemon ended the override, so nothing is sent.
    open(&rig);
    rig.set_device(switch_rig::device(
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
    sw.invoke_cal_cancel();
    assert!(requests(&rig).is_empty());
    sw.invoke_calibrate(D1.into());
    assert!(
        rig.take_all().is_empty(),
        "an unplugged keyboard cannot show colours"
    );

    // A layout with no letter keys: the reason, and no pattern.
    rig.set_device(switch_rig::device(
        D1,
        "Wooting 60HE",
        DeviceStatus::Ready,
        Some(jade()),
    ));
    rig.take_all();
    sw.invoke_calibrate(D1.into());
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
    sw.invoke_cal_cancel();
    assert!(!sw.get_cal_open());

    // A refusal that arrives after the dialog was closed does not open it again. The pattern was in flight when
    // Cancel was pressed.
    open(&rig);
    sw.invoke_cal_choose(4);
    sw.invoke_cal_next();
    let in_flight = rig.take_all();
    assert!(
        in_flight
            .iter()
            .any(|(_, tag)| matches!(tag, Tag::CalShow(_)))
    );
    sw.invoke_cal_cancel();
    rig.take_all();
    refuse(&rig, "Board is not connected");
    assert!(!sw.get_cal_open(), "a late refusal opens nothing");
    // Nor does a layout refusal that nobody waits for any more.
    sw.invoke_calibrate(D1.into());
    rig.take_all();
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(id()),
        Response::Error("Finish the layout check first.".into()),
    ));
    settle();
    assert_eq!(sw.get_cal_phase(), CalPhase::Error);
    assert_eq!(sw.get_cal_error(), "Finish the layout check first.");
    sw.invoke_cal_cancel();
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(id()),
        Response::Error("Finish the layout check first.".into()),
    ));
    settle();
    assert!(!sw.get_cal_open(), "no request is waiting for that layout");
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
    sw.invoke_cal_cancel();
    requests(&rig);

    // Export…: the file goes where the host says, whole; the dialog stays; Cancel in the file dialog does nothing.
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
    assert!(sw.get_cal_open());
    assert_eq!(model.get_snack_text(), "Exported to jade-out.json");
    let asked = rig.host.suggested.borrow().len();
    sw.invoke_cal_export();
    assert_eq!(rig.host.suggested.borrow().len(), asked + 1);
    assert_eq!(std::fs::read_dir(out.parent().unwrap()).unwrap().count(), 1);
    sw.invoke_cal_cancel();
    requests(&rig);
}

/// The cell that is picked on the screen.
fn picked(rig: &Rig) -> Option<usize> {
    use slint::Model as _;
    rig.sw().get_cal_cells().iter().position(|c| c.picked)
}
