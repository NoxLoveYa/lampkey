//! The result step of the calibration (`docs/SWITCHES.md` 5): the wheel and the sliders show one colour, with the mouse
//! and the keys, and keys are left out of the correction. The keyboard is a Wooting 60HE+, whose space bar has five
//! lights.

use gui::{CalPhase, KeyboardPage, Screen, app::Tag, client::Incoming};
use led_core::{
    DeviceId, KeyId,
    device::{DeviceEntry, DeviceStatus},
    ipc::{Request, Response},
    switches::{CalibrationPattern, KeySwitch, NEUTRAL, SwitchSetting, from_uv},
};
use slint::{ComponentHandle, Model as _, PhysicalSize, platform::Key};

use super::{
    desk::{chosen_on_stage, he60_plus, key_at},
    rig::{self, Rig},
};
use crate::support::{
    click, drag, error, go, key, press_key, press_text, press_with, render, resize, set_scale,
    settle, shell, shot_both,
};

const D1: &str = "d1";

// Places in the 1100 x 700 window: the wheel, "Leave out", its two buttons, and the main button of the head.
const WHEEL_AT: (f32, f32) = (118.0, 602.0);
const RADIUS: f32 = 78.0;
const LEAVE_AT: (f32, f32) = (900.0, 544.0);
const BAR_AT: (f32, f32) = (280.0, 636.0);
const NONE_AT: (f32, f32) = (360.0, 636.0);
const MAIN_AT: (f32, f32) = (1020.0, 82.0);
const BACK_AT: (f32, f32) = (50.0, 82.0);

/// A correction like the one that made the space bar pink, by hand.
fn jade() -> SwitchSetting {
    SwitchSetting::new("yours/jade-tuned", "Jade tuned", [1.0, 0.76, 0.81])
}

fn none() -> KeySwitch {
    KeySwitch::new("none/none", "No correction", NEUTRAL)
}

fn with_space_out() -> SwitchSetting {
    let mut setting = jade();
    setting.keys.insert(KeyId::Space, none());
    setting
}

fn board(switch: SwitchSetting) -> DeviceEntry {
    let mut entry = rig::device(D1, "Wooting 60HE+", DeviceStatus::Ready, Some(switch));
    entry.layout.as_mut().unwrap().id = he60_plus().id;
    entry
}

#[test]
fn another_profile_of_the_keyboard_is_told() {
    let rig = Rig::new(None);
    let told = || {
        (
            rig.ui().get_profile_open(),
            rig.ui().get_profile_name().to_string(),
        )
    };
    let on_with = |id, name: &str, tachyon| {
        let mut entry = rig::device(D1, "Wooting 60HE+", DeviceStatus::Ready, None);
        let name = name.into();
        entry.profile = Some(led_core::BoardProfile {
            id,
            name,
            tachyon,
            ..Default::default()
        });
        rig.set_device(entry);
    };
    let on = |id, name: &str| on_with(id, name, false);
    on(0, "Work");
    assert!(!told().0, "the first one is no change");
    on(3, "Setas");
    assert_eq!(told(), (true, "Setas".into()));
    assert_eq!(rig.ui().get_profile_said(), "Profile changed: Setas");
    assert_eq!(rig.ui().get_button_text(), "Wooting 60HE+ \u{b7} Setas");
    on_with(3, "Setas", true);
    assert_eq!(
        rig.ui().get_button_text(),
        "Wooting 60HE+ \u{b7} Setas \u{b7} Tachyon",
        "it says why the light is low"
    );
    // A bulb while the profile takes some of the light, which goes with the profile.
    assert_eq!(rig.ui().get_dimmed(), "");
    let lit = |id, brightness| {
        let mut entry = rig::device(D1, "Wooting 60HE+", DeviceStatus::Ready, None);
        entry.profile = Some(led_core::BoardProfile {
            id,
            name: "Setas".into(),
            tachyon: true,
            brightness,
            ..Default::default()
        });
        rig.set_device(entry);
    };
    lit(3, Some(179));
    let said = "The keyboard's profile leaves 70% of the light. Raise its brightness in Wootility.";
    assert_eq!(rig.ui().get_dimmed(), said);
    settle();
    shot_both("keyboard-dimmed", &rig.window);
    rig.ui().invoke_dimmed_clicked();
    assert_eq!(crate::support::shell(&rig.window).get_toast_text(), said);
    crate::support::shot("keyboard-dimmed-said");
    lit(3, Some(255));
    assert_eq!(rig.ui().get_dimmed(), "", "the full light");
    on(3, "Arrows");
    assert_eq!(told().1, "Setas", "a new name is no change");
    // The longest one fits, also in the smallest window.
    on_with(0, "Rapid Profile", true);
    for (w, h) in [(1100, 700), (900, 600)] {
        rig.window.window().set_size(PhysicalSize::new(w, h));
        crate::support::shot(&format!("keyboard-profile-{w}"));
    }
    // All a profile can have, with a name that does not fit.
    let mut entry = rig::device(D1, "Wooting 60HE+", DeviceStatus::Ready, None);
    entry.profile = Some(led_core::BoardProfile {
        id: 4,
        name: "Forza Horizon 6 Ultimate Drift Competitivo Madrugada Edition".into(),
        actuation: Some(125),
        rapid_trigger: Some(led_core::RapidTrigger::On),
        rapid_press: Some(15),
        rapid_release: Some(55),
        socd: true,
        analog: true,
        tachyon: true,
        brightness: Some(179),
    });
    rig.set_device(entry);
    let traits = rig.ui().get_profile_traits();
    let texts: Vec<_> = traits.iter().map(|t| t.text.to_string()).collect();
    let rapid = "RT \u{2193}0.15 \u{2191}0.55 mm";
    assert_eq!(
        texts,
        ["1.25 mm", rapid, "SOCD", "Analog", "Tachyon", "Light 70%"]
    );
    let marked = traits.iter().filter(|t| t.marked).map(|t| t.text);
    assert_eq!(marked.collect::<Vec<_>>(), ["Tachyon", "Light 70%"]);
    shot_both("keyboard-profile-all", &rig.window);
    on(5, "Work");
    crate::support::shot("keyboard-profile-plain");
    on(256, "");
    assert_eq!(told(), (true, "Another profile".into()));
}

fn ready(switch: SwitchSetting) -> Rig {
    let rig = Rig::new(None);
    rig.set_device(board(switch));
    go(&rig.window, Screen::Keyboard);
    settle();
    for (request, tag) in rig.take_all() {
        if let Request::GetLayout { .. } = request {
            let layout = Response::Layout(he60_plus());
            rig.app.handle(Incoming::Reply(tag, layout));
        }
    }
    settle();
    rig
}

/// "Make white look white", the layout, and with `by_hand` the wheel.
fn open(rig: &Rig, by_hand: bool) {
    rig.ui().invoke_calibrate();
    rig.app.handle(Incoming::Reply(
        Tag::CalLayout(DeviceId(D1.into())),
        Response::Layout(he60_plus()),
    ));
    settle();
    if by_hand {
        rig.sw().invoke_cal_by_hand();
        settle();
        assert_eq!(rig.sw().get_cal_phase(), CalPhase::Fine);
    }
}

/// What was shown on the keyboard since the last call: the colours and the keys in plain white.
fn shown(rig: &Rig) -> Vec<(CalibrationPattern, Vec<KeyId>)> {
    let sent = rig
        .take_all()
        .into_iter()
        .filter_map(|(request, _)| match request {
            Request::ShowCalibration { pattern, plain, .. } => Some((pattern, plain)),
            Request::GetLayout { .. } => None,
            other => panic!("not a ShowCalibration: {other:?}"),
        });
    sent.collect()
}

fn last_uv(rig: &Rig) -> [f32; 2] {
    settle();
    match shown(rig).last() {
        Some((CalibrationPattern::Uniform { uv }, _)) => *uv,
        other => panic!("not one white: {other:?}"),
    }
}

fn on_wheel(x: f32, y: f32) -> (f32, f32) {
    (WHEEL_AT.0 + x * RADIUS, WHEEL_AT.1 + y * RADIUS)
}

fn handle(rig: &Rig) -> [f32; 2] {
    [rig.sw().get_cal_wheel_x(), rig.sw().get_cal_wheel_y()]
}

fn close_to(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 0.02
}

/// The one `SetSwitch`, which the daemon then has.
fn saved(rig: &Rig) -> SwitchSetting {
    let sent = rig.sent_switch(D1).expect("a switch");
    rig.set_device(board(sent.clone()));
    sent
}

#[test]
fn the_wheel_follows_the_mouse_and_the_sliders_follow_it() {
    let rig = ready(jade());
    let (sw, w) = (rig.sw(), &rig.window);
    open(&rig, true);
    shown(&rig);
    let start = handle(&rig);
    assert_eq!(
        (sw.get_cal_colour_words(), sw.get_cal_colour_share()),
        ("A little red".into(), "24%".into())
    );

    // A click moves the handle there; the keyboard, the sliders and the words say the same.
    click(w, on_wheel(0.5, 0.0));
    assert!(close_to(handle(&rig), [0.5, 0.0]), "{:?}", handle(&rig));
    let uv = last_uv(&rig);
    assert_eq!(uv, [sw.get_cal_u(), sw.get_cal_v()]);
    assert!(uv[0] > 0.0, "warmer");
    assert_eq!(sw.get_cal_colour_words(), "A little orange");
    let c = sw.get_cal_colour();
    let gains = from_uv(uv).map(|g| (g * 255.0).round() as u8);
    assert_eq!([c.red(), c.green(), c.blue()], gains);

    // Taken at its side it does not jump. A drag past the edge stays on it.
    let at = on_wheel(0.5, 0.0);
    click(w, (at.0 + 6.0, at.1 - 6.0));
    assert!(shown(&rig).is_empty());
    drag(w, at, on_wheel(-1.6, 0.0));
    let [x, y] = handle(&rig);
    assert!(x < -0.98 && y.abs() < 0.05, "{x} {y}");
    last_uv(&rig);
    // Many moves in a moment are few frames.
    drag(w, on_wheel(x, y), on_wheel(0.0, 0.5));
    assert!(shown(&rig).len() <= 1);
    last_uv(&rig);
    // A press in the corner beside the wheel is not on it.
    let before = handle(&rig);
    click(w, on_wheel(-0.95, -0.95));
    assert_eq!(handle(&rig), before);
    assert!(shown(&rig).is_empty());

    // A slider moves the handle, and only its own value.
    let v = sw.get_cal_v();
    sw.invoke_cal_slide(0, -0.4);
    settle();
    assert!(handle(&rig)[0] < before[0]);
    assert_eq!(sw.get_cal_v(), v);
    last_uv(&rig);

    // A double click goes back to the start.
    click(w, on_wheel(0.3, 0.3));
    assert!(!close_to(handle(&rig), start));
    let at = on_wheel(0.3, 0.3);
    drag(w, at, at);
    drag(w, at, at);
    settle();
    assert!(close_to(handle(&rig), start), "{:?}", handle(&rig));
    assert!(error(w).is_empty());
}

#[test]
fn the_wheel_follows_the_keys() {
    let rig = ready(jade());
    let w = &rig.window;
    open(&rig, true);
    shown(&rig);
    let start = handle(&rig);
    let moved = |k: Key, by: [f32; 2]| {
        let before = handle(&rig);
        press_key(w, k);
        let want = [before[0] + by[0], before[1] + by[1]];
        assert!(close_to(handle(&rig), want), "{want:?} {:?}", handle(&rig));
        last_uv(&rig);
    };
    moved(Key::RightArrow, [0.04, 0.0]);
    moved(Key::UpArrow, [0.0, -0.04]);
    moved(Key::LeftArrow, [-0.04, 0.0]);
    moved(Key::DownArrow, [0.0, 0.04]);
    moved(Key::PageUp, [0.0, -0.16]);
    moved(Key::PageDown, [0.0, 0.16]);
    let before = handle(&rig);
    press_with(w, Key::Shift, &key(Key::LeftArrow));
    assert!(close_to(handle(&rig), [before[0] - 0.16, before[1]]));
    last_uv(&rig);
    press_key(w, Key::Home);
    assert_eq!(handle(&rig), [0.0, 0.0]);
    assert_eq!(rig.sw().get_cal_colour_words(), "White");
    assert_eq!(last_uv(&rig), [0.0, 0.0]);
    // The next Tab stop is "Reset".
    press_key(w, Key::Tab);
    press_text(w, "\n");
    assert!(close_to(handle(&rig), start));
}

#[test]
fn the_space_bar_is_left_out_in_two_clicks_and_saved_with_the_colour() {
    let mut before = jade();
    let lekker = KeySwitch::new("wooting/lekker-l60", "Lekker L60", [1.0, 0.94, 0.9]);
    before.keys.insert(KeyId::KeyW, lekker.clone());
    let rig = ready(before.clone());
    let (sw, w) = (rig.sw(), &rig.window);
    open(&rig, true);
    shown(&rig);
    assert_eq!(
        sw.get_cal_sub(),
        "Every key shows the result. Watch your keyboard, not the screen."
    );
    click(w, LEAVE_AT);
    assert!(sw.get_cal_choosing());
    click(w, BAR_AT);
    let sent = shown(&rig);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, [KeyId::Space], "plain white at once");
    assert_eq!(sw.get_cal_out(), "Space bar");
    assert_eq!(chosen_on_stage(w).len(), 1);
    click(w, MAIN_AT);
    assert!(!sw.get_cal_choosing());
    assert!(sw.get_cal_fine_title() == "Match the space bar");
    assert!(chosen_on_stage(w).is_empty());

    // The wheel keeps sending them.
    click(w, on_wheel(0.4, 0.0));
    settle();
    assert_eq!(shown(&rig).last().unwrap().1, [KeyId::Space]);

    // Saved: the space bar has no correction, W still has its own switch, and the file knows of neither.
    sw.invoke_cal_save();
    let setting = saved(&rig);
    assert_ne!(setting.gains, NEUTRAL);
    assert_eq!(setting.keys[&KeyId::Space], none());
    assert_eq!(setting.keys[&KeyId::KeyW], lekker);
    assert_eq!(setting.keys.len(), 2);
    let slug = setting.id.strip_prefix("yours/").unwrap();
    let file = std::fs::read_to_string(rig.yours.join(format!("{slug}.json"))).unwrap();
    assert!(!file.contains("Space") && !file.contains("none/none"));
    assert_eq!(
        rig.ui().get_switches().line,
        "Measured once, space bar left out, 1 key differs"
    );

    // Open again: it is still left out, in the rounds too. Leaving changes nothing.
    open(&rig, false);
    assert_eq!(shown(&rig)[0].1, [KeyId::Space]);
    assert!(sw.get_cal_sub().ends_with("The space bar is plain white."));
    sw.invoke_cal_by_hand();
    assert_eq!(sw.get_cal_out(), "Space bar");
    sw.invoke_cal_keys_none();
    settle();
    assert!(shown(&rig).last().unwrap().1.is_empty());
    rig.ui().invoke_leave();
    assert!(rig.take().is_empty(), "nothing is stored without a save");

    // Undo of the save puts the old colour and the old keys back.
    assert_eq!(shell(w).get_toast_action(), "Undo");
    shell(w).invoke_toast_clicked();
    assert_eq!(saved(&rig), before);
}

#[test]
fn keys_are_chosen_on_the_stage_and_esc_leads_back_first() {
    let rig = ready(with_space_out());
    let (sw, w) = (rig.sw(), &rig.window);
    open(&rig, true);
    shown(&rig);
    let layout = he60_plus();
    // Outside the choosing the stage is only a picture.
    click(w, key_at(w, &layout, KeyId::KeyA));
    assert_eq!(sw.get_cal_out(), "Space bar");

    sw.invoke_cal_choose_keys();
    settle();
    // As everywhere: a click chooses one, Shift adds, a box takes what is under it.
    click(w, key_at(w, &layout, KeyId::Escape));
    assert_eq!(sw.get_cal_out(), "Esc");
    let (q, r) = (
        key_at(w, &layout, KeyId::KeyQ),
        key_at(w, &layout, KeyId::KeyR),
    );
    drag(w, q, r);
    settle();
    assert_eq!(sw.get_cal_out(), "Q, W, E, R");
    assert!(!rig.ui().get_boxing(), "the box goes with the button");
    assert_eq!(shown(&rig).last().unwrap().1.len(), 4);
    click(w, BAR_AT);
    assert_eq!(sw.get_cal_out(), "5 keys");
    click(w, NONE_AT);
    assert_eq!(sw.get_cal_out(), "");

    // The keys alone: the stage has the focus, Space takes a key. Esc is the way back, then the way out.
    sw.invoke_cal_keys_done();
    settle();
    sw.invoke_cal_choose_keys();
    settle();
    press_key(w, Key::RightArrow);
    press_text(w, " ");
    assert_eq!(chosen_on_stage(w).len(), 1);
    press_key(w, Key::Escape);
    assert!(!sw.get_cal_choosing());
    assert_eq!(rig.ui().get_page(), KeyboardPage::Calibrate);
    let before = handle(&rig);
    press_key(w, Key::RightArrow);
    assert_ne!(handle(&rig), before, "the wheel has the focus again");
    // The arrow beside the title leads back the same way.
    sw.invoke_cal_choose_keys();
    settle();
    click(w, BACK_AT);
    assert!(!sw.get_cal_choosing());
    assert_eq!(rig.ui().get_page(), KeyboardPage::Calibrate);
    press_key(w, Key::Escape);
    assert_eq!(rig.ui().get_page(), KeyboardPage::Setup);
    assert!(rig.take().is_empty());
}

#[test]
fn another_switch_keeps_the_keys_left_out() {
    let rig = ready(with_space_out());
    let sw = rig.sw();
    let pick = |id: &str| {
        rig.ui().invoke_choose_switch();
        settle();
        sw.invoke_pick(id.into());
        saved(&rig)
    };
    assert_eq!(pick("wooting/lekker-l60").keys[&KeyId::Space], none());
    let off = pick("");
    assert_eq!(off.gains, NEUTRAL);
    assert_eq!(rig.ui().get_switches().line, "Colours are sent as they are");
    assert_eq!(pick("wooting/lekker-l60").keys[&KeyId::Space], none());

    // The page of the single keys shows the same.
    rig.ui().invoke_choose_switch();
    settle();
    sw.invoke_some_differ();
    let (_, tag) = rig.take_all().remove(0);
    rig.app
        .handle(Incoming::Reply(tag, Response::Layout(he60_plus())));
    settle();
    use slint::Model as _;
    let groups: Vec<_> = rig.ui().get_keys_groups().iter().collect();
    assert_eq!(groups.len(), 1);
    assert_eq!(
        (groups[0].keys.as_str(), groups[0].switch.as_str()),
        ("Space bar", "No correction")
    );
}

/// The pictures for the owner. The largest is 1920 x 1080 on a screen at 150 %.
#[test]
fn pictures_of_the_result_step() {
    let sizes = [
        ("900x600", PhysicalSize::new(900, 600), 1.0),
        ("1100x720", PhysicalSize::new(1100, 720), 1.0),
        ("1920x1080", PhysicalSize::new(1280, 720), 1.5),
    ];
    for (name, size, scale) in sizes {
        let rig = ready(jade());
        let (sw, w) = (rig.sw(), &rig.window);
        resize(size.width, size.height);
        set_scale(scale);
        settle();
        let shot = |what: &str| shot_both(&format!("white-{what}-{name}"), w);
        open(&rig, true);
        shot("1-start");
        sw.invoke_cal_turn(0.62, 0.3);
        settle();
        shot("2-wheel-moved");
        sw.invoke_cal_reset();
        sw.invoke_cal_choose_keys();
        settle();
        shot("3-choosing-keys");
        sw.invoke_cal_keys_space();
        settle();
        shot("3-choosing-space-bar");
        sw.invoke_cal_keys_done();
        settle();
        shot("4-space-bar-left-out");
        rig.take_all();
        sw.invoke_cal_save();
        saved(&rig);
        // The message of the save lies over the keys for a moment.
        shell(w).set_toast_open(false);
        settle();
        shot("5-setup");
        open(&rig, false);
        shot("6-round-space-bar-left-out");
        // Last, for the ring of the focus stays once a key was used.
        sw.invoke_cal_by_hand();
        settle();
        press_key(w, Key::RightArrow);
        shot("7-wheel-with-the-keys-alone");
        assert_eq!(render().width(), (size.width as f32 * scale) as u32);
    }
}
