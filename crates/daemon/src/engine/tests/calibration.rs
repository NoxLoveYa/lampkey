//! The calibration override: the pattern on the board, the cross-fade, who may run it and what ends it.
//!
//! The pacing of the fade and of the sliders, and the idle time, are tested with made-up times in
//! `engine/calibration.rs`; here the engine runs them for real. Nothing sleeps: the tests wait on the board's
//! writes, which is what the fade ends with.

use led_core::{
    Direction, EffectSpec, Layer, Layout, LayoutVariant,
    settings::OnExit,
    switches::{
        CalibrationPattern, KeySwitch, MAX_OVERRIDE_KEYS, NEUTRAL, SwitchSetting, cal_blocks,
    },
};

use super::{
    scheduler::{ripple, show as show_layers},
    *,
};
use crate::engine::{fake::qwerty_layout, test_renderer::wave_time};

const PROFILE: Rgb = Rgb::new(200, 40, 40);

fn grid(center: [f32; 2]) -> CalibrationPattern {
    CalibrationPattern::Grid { center, step: 0.4 }
}

fn uniform(uv: [f32; 2]) -> CalibrationPattern {
    CalibrationPattern::Uniform { uv }
}

/// `qwerty` and the same with an ISO key: a layout check on it has a question to ask.
fn layouts() -> Vec<Layout> {
    let mut iso = qwerty_layout();
    iso.id = "qwerty-iso".into();
    iso.variant = LayoutVariant::Iso;
    let mut extra = iso.keys[0].clone();
    extra.id = KeyId::IntlBackslash;
    iso.keys.push(extra);
    vec![qwerty_layout(), iso]
}

fn fake_board() -> Fake {
    let fake = Fake::new(vec![board("A", "qwerty", LayoutStatus::Exact)]);
    fake.state().layouts = layouts();
    fake
}

/// A plugged board with the qwerty layout, showing `PROFILE` through a switch that must not reach the pattern.
fn qwerty_rig() -> Rig {
    let r = Rig::start(fake_board(), tempfile::tempdir().unwrap(), true);
    r.plug("A");
    set_profile(&r);
    r
}

fn set_profile(r: &Rig) {
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color: PROFILE
        }),
        Response::Ok
    );
    assert_eq!(r.req(Request::SetSettings(dim())), Response::Ok);
    assert_eq!(
        r.req(Request::SetSwitch {
            device: Rig::id("A"),
            switch: Some(SwitchSetting::new("gateron/x", "X", [1.0, 0.5, 0.5])),
        }),
        Response::Ok
    );
}

fn dim() -> led_core::Settings {
    led_core::Settings {
        brightness: 0.5,
        ..led_core::Settings::default()
    }
}

/// What board A shows for `PROFILE`: brightness 0.5, gains (1, 0.5, 0.5).
fn profile_frame(layout: &Layout) -> Vec<Rgb> {
    vec![Rgb::new(100, 10, 10); layout.keys.len()]
}

/// The frame `pattern` makes, built from the blocks `cal_blocks` finds and the colours the pattern says.
fn pattern_frame(pattern: &CalibrationPattern) -> Vec<Rgb> {
    let layout = qwerty_layout();
    if matches!(pattern, CalibrationPattern::Uniform { .. }) {
        return vec![pattern.colors()[0]; layout.keys.len()];
    }
    let mut frame = vec![Rgb::BLACK; layout.keys.len()];
    for (keys, color) in cal_blocks(&layout).iter().zip(pattern.colors()) {
        for key in keys {
            frame[layout.index_of(*key).unwrap()] = color;
        }
    }
    frame
}

fn show(r: &Rig, pattern: CalibrationPattern) -> Response {
    show_plain(r, pattern, vec![])
}

fn show_plain(r: &Rig, pattern: CalibrationPattern, plain: Vec<KeyId>) -> Response {
    r.req(Request::ShowCalibration {
        device: Rig::id("A"),
        pattern,
        plain,
    })
}

fn end(r: &Rig) -> Response {
    r.req(Request::EndCalibration {
        device: Rig::id("A"),
    })
}

/// Waits until the board's last write is `frame` as a still frame.
fn wait_for_still(r: &Rig, frame: &[Rgb]) {
    r.wait_for("the still frame", |r| {
        r.fake
            .last_write("A")
            .is_some_and(|w| w.still && w.colors == frame)
    });
}

fn writes(r: &Rig) -> usize {
    r.fake.writes_to("A").len()
}

fn is_profile(r: &Rig) -> bool {
    r.fake
        .last_write("A")
        .is_some_and(|w| w.still && w.colors == profile_frame(&qwerty_layout()))
}

#[test]
fn the_pattern_fades_in_and_ends_on_one_still_frame_with_no_timer_left() {
    let r = qwerty_rig();
    assert!(is_profile(&r), "the set-up shows the corrected profile");
    let before = writes(&r);

    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    let target = pattern_frame(&grid([0.0, 0.0]));
    wait_for_still(&r, &target);

    // Brightness (0.5) and the stored gains stay out of the pattern: the cells are the pattern's own colours.
    let lit = target.iter().filter(|c| **c != Rgb::BLACK).count();
    assert!(lit >= 9, "{lit} lit keys");
    let fade = &r.fake.writes_to("A")[before..];
    let (last, moving) = fade.split_last().unwrap();
    assert!(last.still);
    assert!(
        (2..=25).contains(&moving.len()),
        "{} frames in 280 ms at 60 fps",
        moving.len()
    );
    assert!(moving.iter().all(|w| !w.still));
    // The keys outside the blocks only go dark: a monotone fade from the profile to black.
    let space = qwerty_layout().index_of(KeyId::Space).unwrap();
    let reds: Vec<u8> = moving.iter().map(|w| w.colors[space].r).collect();
    assert!(reds.windows(2).all(|p| p[1] <= p[0]), "{reds:?}");
    assert!(reds.iter().all(|r| *r < 100));
    assert_eq!(last.colors[space], Rgb::BLACK);

    // The engine asks for nothing more: no frame timer, no further write.
    assert!(!r.engine.armed());
    let done = writes(&r);
    r.req(Request::ListDevices);
    assert!(!r.engine.armed());
    assert_eq!(writes(&r), done);
}

#[test]
fn a_new_pattern_cross_fades_from_the_old_one() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    let first = pattern_frame(&grid([0.0, 0.0]));
    wait_for_still(&r, &first);
    let before = writes(&r);

    let next = grid([0.4, -0.4]);
    show(&r, next);
    let second = pattern_frame(&next);
    assert_ne!(first, second);
    wait_for_still(&r, &second);

    let fade = &r.fake.writes_to("A")[before..];
    let (_, moving) = fade.split_last().unwrap();
    assert!(!moving.is_empty());
    for w in moving {
        assert!(!w.still);
        for (i, c) in w.colors.iter().enumerate() {
            let between = |a: u8, b: u8, v: u8| v >= a.min(b) && v <= a.max(b);
            assert!(
                between(first[i].r, second[i].r, c.r)
                    && between(first[i].g, second[i].g, c.g)
                    && between(first[i].b, second[i].b, c.b),
                "key {i}: {c:?} is not between {:?} and {:?}",
                first[i],
                second[i]
            );
        }
        // The lit cells never go dark on the way.
        assert!(
            first
                .iter()
                .zip(&w.colors)
                .all(|(a, c)| *a == Rgb::BLACK || *c != Rgb::BLACK)
        );
    }
}

#[test]
fn slider_updates_do_not_fade_and_do_not_outrun_30_frames_a_second() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));
    show(&r, uniform([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&uniform([0.0, 0.0])));
    let before = writes(&r);

    let started = Instant::now();
    let moves = 40;
    for i in 1..=moves {
        assert_eq!(show(&r, uniform([i as f32 * 0.02, 0.1])), Response::Ok);
    }
    let last = pattern_frame(&uniform([moves as f32 * 0.02, 0.1]));
    wait_for_still(&r, &last);
    let elapsed = started.elapsed();

    let slider = &r.fake.writes_to("A")[before..];
    assert!(
        slider.iter().all(|w| w.still),
        "a slider move is not a fade"
    );
    let lit = |c: &Vec<Rgb>| c.iter().filter(|c| **c != Rgb::BLACK).count();
    let first_lit = lit(&slider[0].colors);
    assert!(
        slider.iter().all(|w| lit(&w.colors) == first_lit),
        "no key goes on or off"
    );
    let allowed = 2 + (elapsed.as_secs_f32() * 30.0) as usize;
    assert!(
        slider.len() <= allowed,
        "{} frames in {elapsed:?} is more than 30 a second",
        slider.len()
    );
}

/// Leaving the space bar out: it goes plain at once, without a fade, and what is saved then keeps it uncorrected.
#[test]
fn a_key_left_out_is_plain_white_during_the_calibration_and_uncorrected_after_it() {
    let r = qwerty_rig();
    let space = qwerty_layout().index_of(KeyId::Space).unwrap();
    let result = uniform([0.3, 0.3]);
    show(&r, result);
    wait_for_still(&r, &pattern_frame(&result));
    let before = writes(&r);

    assert_eq!(
        show_plain(&r, result, vec![KeyId::Space, KeyId::Numpad5]),
        Response::Ok
    );
    let mut want = pattern_frame(&result);
    want[space] = Rgb::new(160, 160, 160);
    wait_for_still(&r, &want);
    assert_eq!(writes(&r), before + 1, "one frame, no fade");

    let mut setting = SwitchSetting::new("yours/x", "X", [1.0, 0.5, 0.5]);
    let none = KeySwitch::new("none/none", "No correction", NEUTRAL);
    setting.keys.insert(KeyId::Space, none);
    let saved = Request::SetSwitch {
        device: Rig::id("A"),
        switch: Some(setting),
    };
    assert_eq!(r.req(saved), Response::Ok);
    assert_eq!(end(&r), Response::Ok);
    let mut want = profile_frame(&qwerty_layout());
    want[space] = Rgb::new(100, 20, 20);
    assert_eq!(r.fake.last_write("A").unwrap().colors, want);
}

#[test]
fn nothing_else_is_written_meanwhile_and_the_end_restores_the_profile_with_the_correction() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    let target = pattern_frame(&grid([0.0, 0.0]));
    wait_for_still(&r, &target);
    let during = writes(&r);

    // The profile and the switch change under the pattern: the board does not follow yet.
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color: GREEN
        }),
        Response::Ok
    );
    assert_eq!(
        r.req(Request::SetSwitch {
            device: Rig::id("A"),
            switch: Some(SwitchSetting::new("gateron/x", "X", [1.0, 1.0, 0.5])),
        }),
        Response::Ok
    );
    assert_eq!(writes(&r), during);

    assert_eq!(end(&r), Response::Ok);
    let w = r.fake.last_write("A").unwrap();
    assert!(w.still);
    assert_eq!(
        w.colors,
        vec![Rgb::new(0, 128, 0); qwerty_layout().keys.len()],
        "the active profile, with the brightness and the switch as they are now"
    );
    assert_eq!(writes(&r), during + 1);
    assert_eq!(end(&r), Response::Ok, "ending twice is fine");
    assert_eq!(writes(&r), during + 1);
}

#[test]
fn a_pattern_that_is_not_valid_is_refused_and_the_board_is_left_alone() {
    let r = qwerty_rig();
    let before = writes(&r);
    for pattern in [
        CalibrationPattern::Grid {
            center: [0.0, 0.0],
            step: 0.01,
        },
        CalibrationPattern::Grid {
            center: [0.0, 0.0],
            step: 0.9,
        },
        CalibrationPattern::Grid {
            center: [2.0, 0.0],
            step: 0.4,
        },
        uniform([0.0, f32::NAN]),
        uniform([0.0, -2.1]),
    ] {
        assert!(
            matches!(show(&r, pattern), Response::Error(_)),
            "{pattern:?}"
        );
    }
    let many = vec![KeyId::Space; MAX_OVERRIDE_KEYS + 1];
    assert!(matches!(
        show_plain(&r, uniform([0.0, 0.0]), many),
        Response::Error(_)
    ));
    assert_eq!(writes(&r), before);
    // None of it started a calibration: the layout check is allowed.
    assert!(matches!(
        r.req(Request::StartLayoutCheck {
            device: Rig::id("A")
        }),
        Response::LayoutCheck(LayoutCheckState::Step { .. })
    ));
}

#[test]
fn a_board_without_letter_keys_or_an_unknown_one_cannot_be_calibrated() {
    // The standard fake layouts have no Q row.
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    let before = writes(&r);
    assert_eq!(
        show(&r, grid([0.0, 0.0])),
        Response::Error("This keyboard has no letter keys to calibrate on.".into())
    );
    assert_eq!(writes(&r), before);

    let ghost = Request::ShowCalibration {
        device: Rig::id("ghost"),
        pattern: grid([0.0, 0.0]),
        plain: vec![],
    };
    assert!(matches!(r.req(ghost), Response::Error(m) if m.contains("no such device")));
    assert!(matches!(
        r.req(Request::EndCalibration {
            device: Rig::id("ghost")
        }),
        Response::Error(m) if m.contains("no such device")
    ));
}

#[test]
fn a_board_that_is_unplugged_cannot_start_one() {
    let r = qwerty_rig();
    r.unplug("A");
    assert!(matches!(
        show(&r, grid([0.0, 0.0])),
        Response::Error(m) if m.contains("not connected")
    ));
}

#[test]
fn a_layout_check_and_a_calibration_exclude_each_other() {
    let r = qwerty_rig();
    // Check first: the calibration is refused and the check goes on.
    let step = r.req(Request::StartLayoutCheck {
        device: Rig::id("A"),
    });
    assert!(matches!(
        step,
        Response::LayoutCheck(LayoutCheckState::Step { .. })
    ));
    let during = writes(&r);
    assert_eq!(
        show(&r, grid([0.0, 0.0])),
        Response::Error("Finish the layout check first.".into())
    );
    assert_eq!(writes(&r), during);
    assert_eq!(
        r.req(Request::CancelLayoutCheck {
            device: Rig::id("A")
        }),
        Response::Ok
    );

    // Calibration first: the check is refused and the pattern stays.
    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    let target = pattern_frame(&grid([0.0, 0.0]));
    wait_for_still(&r, &target);
    let during = writes(&r);
    assert_eq!(
        r.req(Request::StartLayoutCheck {
            device: Rig::id("A")
        }),
        Response::Error("Finish the calibration first.".into())
    );
    assert_eq!(writes(&r), during);
    assert_eq!(end(&r), Response::Ok);
    assert!(is_profile(&r));
    assert!(matches!(
        r.req(Request::StartLayoutCheck {
            device: Rig::id("A")
        }),
        Response::LayoutCheck(LayoutCheckState::Step { .. })
    ));
}

#[test]
fn another_connection_is_refused_and_cannot_end_it() {
    let r = qwerty_rig();
    let other = Client::new();
    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));
    let during = writes(&r);

    let busy = Response::Error("Calibration is already running from another window.".into());
    let show_other = Request::ShowCalibration {
        device: Rig::id("A"),
        pattern: grid([0.4, 0.4]),
        plain: vec![],
    };
    assert_eq!(r.engine.request(&other, show_other), busy);
    let end_other = Request::EndCalibration {
        device: Rig::id("A"),
    };
    assert_eq!(r.engine.request(&other, end_other.clone()), busy);
    assert_eq!(writes(&r), during, "the pattern stays as it was");

    // The owner still can, and then the other window may start its own.
    assert_eq!(end(&r), Response::Ok);
    assert!(is_profile(&r));
    let show_other = Request::ShowCalibration {
        device: Rig::id("A"),
        pattern: grid([0.4, 0.4]),
        plain: vec![],
    };
    assert_eq!(r.engine.request(&other, show_other), Response::Ok);
    assert_eq!(r.engine.request(&other, end_other), Response::Ok);
}

#[test]
fn closing_the_connection_restores_the_profile() {
    let r = qwerty_rig();
    let gui = Client::new();
    let show_gui = Request::ShowCalibration {
        device: Rig::id("A"),
        pattern: grid([0.0, 0.0]),
        plain: vec![],
    };
    assert_eq!(r.engine.request(&gui, show_gui), Response::Ok);
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));

    // Another connection closing changes nothing.
    r.engine.client_gone(Client::new().id);
    r.req(Request::ListDevices);
    assert!(!is_profile(&r));

    r.engine.client_gone(gui.id);
    r.req(Request::ListDevices);
    assert!(is_profile(&r));
    assert!(!r.engine.armed());
}

#[test]
fn unplugging_ends_it_and_the_replug_shows_the_profile() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));

    r.unplug("A");
    assert_eq!(r.device("A").status, DeviceStatus::Disconnected);
    assert!(!r.engine.armed());
    r.plug("A");
    assert!(is_profile(&r), "the profile, not the pattern");

    // Nothing of it is left: the board can calibrate again, from any window.
    let other = Client::new();
    let show_other = Request::ShowCalibration {
        device: Rig::id("A"),
        pattern: grid([0.0, 0.0]),
        plain: vec![],
    };
    assert_eq!(r.engine.request(&other, show_other), Response::Ok);
}

/// A plugged qwerty board showing `PROFILE` plain (no brightness, no switch), on an engine whose calibrations
/// time out after `idle`. A real run waits 10 minutes.
fn idle_rig(idle: Duration) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("cfg");
    let fake = fake_board();
    let host = Arc::new(RecordingHost::default());
    let (engine, factory) = spawn_engine_with(&fake, true, |config| {
        config.devices_file = Some(cfg.join("devices.json"));
        config.calibration_idle = idle;
        config.host = host.clone();
    });
    let r = Rig {
        engine,
        fake,
        factory,
        client: Client::new(),
        dir,
        host,
    };
    r.plug("A");
    let start = Request::SetStaticColor {
        device: Rig::id("A"),
        color: PROFILE,
    };
    assert_eq!(r.req(start), Response::Ok);
    r
}

fn plain_profile() -> Vec<Rgb> {
    vec![PROFILE; qwerty_layout().keys.len()]
}

/// Another window may start a calibration: none runs.
fn assert_none_runs(r: &Rig) {
    let other = Client::new();
    let show_other = Request::ShowCalibration {
        device: Rig::id("A"),
        pattern: grid([0.0, 0.0]),
        plain: vec![],
    };
    assert_eq!(r.engine.request(&other, show_other), Response::Ok);
}

/// Whether keys are read, each time the engine changed its mind.
fn reading_keys(r: &Rig) -> Vec<bool> {
    r.host.input.lock().unwrap().clone()
}

/// A board that shows a test pattern or a lit check key shows no effect, so no key is read for it.
#[test]
fn a_board_in_a_calibration_or_a_layout_check_reads_no_keys_until_that_ends() {
    let r = qwerty_rig();
    show_layers(&r, vec![ripple()], None);
    let mut want = vec![true];
    assert_eq!(reading_keys(&r), want);
    let mut then = |read: bool, when: &str| {
        want.push(read);
        assert_eq!(reading_keys(&r), want, "{when}");
    };
    let device = || Rig::id("A");
    let start_check = || r.req(Request::StartLayoutCheck { device: device() });

    start_check();
    then(false, "a layout check");
    r.req(Request::CancelLayoutCheck { device: device() });
    then(true, "cancelled");

    start_check();
    then(false, "a layout check");
    let done = r.req(Request::LayoutCheckAnswer {
        device: device(),
        pressed: Some(KeyId::IntlBackslash),
    });
    assert!(matches!(
        done,
        Response::LayoutCheck(LayoutCheckState::Done { .. })
    ));
    then(true, "finished");

    show(&r, grid([0.0, 0.0]));
    then(false, "a calibration");
    end(&r);
    then(true, "ended");

    let gui = Client::new();
    r.engine.request(
        &gui,
        Request::ShowCalibration {
            device: device(),
            pattern: grid([0.0, 0.0]),
            plain: vec![],
        },
    );
    then(false, "a calibration of another window");
    r.engine.client_gone(gui.id);
    r.devices();
    then(true, "that window gone");

    start_check();
    then(false, "a layout check");
    r.unplug("A");
    r.plug("A");
    then(true, "replugged");
}

#[test]
fn keys_are_still_read_for_the_board_beside_the_one_in_calibration() {
    let fake = Fake::new(vec![
        board("A", "qwerty", LayoutStatus::Exact),
        board("B", "qwerty", LayoutStatus::Exact),
    ]);
    fake.state().layouts = layouts();
    let r = Rig::start(fake, tempfile::tempdir().unwrap(), true);
    r.plug("A");
    r.plug("B");
    show_layers(&r, vec![ripple()], None);
    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    assert_eq!(reading_keys(&r), [true]);
}

#[test]
fn keys_are_read_again_when_a_calibration_times_out() {
    let r = idle_rig(Duration::from_millis(60));
    show_layers(&r, vec![ripple()], None);
    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    // Nothing is asked of the engine meanwhile: its own timer ends the calibration.
    r.wait_for("keys to be read again", |r| reading_keys(r).len() >= 3);
    assert_eq!(reading_keys(&r), [true, false, true]);
}

#[test]
fn a_calibration_with_no_request_for_the_idle_time_ends() {
    let r = idle_rig(Duration::from_millis(60));
    let before = writes(&r);

    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    r.wait_for("the calibration to end", |r| {
        writes(r) > before
            && r.fake
                .last_write("A")
                .is_some_and(|w| w.still && w.colors == plain_profile())
    });
    assert_eq!(end(&r), Response::Ok, "none runs any more");
    assert_none_runs(&r);
}

#[test]
fn a_settled_pattern_ends_on_the_deadline_alone() {
    // Longer than the 280 ms fade: when the pattern has settled nothing else wakes the engine.
    let idle = Duration::from_millis(700);
    let r = idle_rig(idle);
    let started = Instant::now();
    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));
    assert!(
        !r.engine.armed(),
        "settled: no frame timer, only the deadline"
    );

    r.wait_for("the deadline to end it", |r| {
        r.fake
            .last_write("A")
            .is_some_and(|w| w.still && w.colors == plain_profile())
    });
    assert!(started.elapsed() >= idle, "not before the idle time");
    assert_none_runs(&r);
}

#[test]
fn a_layout_change_ends_it_and_the_profile_follows_the_new_layout() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));

    assert_eq!(
        r.req(Request::SetLayoutOverride {
            device: Rig::id("A"),
            layout_id: Some("qwerty-iso".into())
        }),
        Response::Ok
    );
    let w = r.fake.last_write("A").unwrap();
    assert_eq!(w.layout, "qwerty-iso");
    assert!(w.still);
    assert_eq!(w.colors, profile_frame(&layouts()[1]));
    assert_eq!(end(&r), Response::Ok);
    assert!(!r.engine.armed());
}

#[test]
fn a_layout_id_that_is_refused_leaves_a_calibration_and_a_check_running() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));
    let during = writes(&r);

    // Another window asks for a layout this keyboard does not have.
    let bad = Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("nope".into()),
    };
    assert!(matches!(r.req(bad.clone()), Response::Error(_)));
    assert_eq!(writes(&r), during, "the board is not touched");
    assert_eq!(
        r.req(Request::StartLayoutCheck {
            device: Rig::id("A")
        }),
        Response::Error("Finish the calibration first.".into())
    );
    assert_eq!(end(&r), Response::Ok);
    assert!(is_profile(&r));

    let step = r.req(Request::StartLayoutCheck {
        device: Rig::id("A"),
    });
    assert!(matches!(
        step,
        Response::LayoutCheck(LayoutCheckState::Step { .. })
    ));
    let during = writes(&r);
    assert!(matches!(r.req(bad), Response::Error(_)));
    assert_eq!(writes(&r), during);
    assert_eq!(
        show(&r, grid([0.0, 0.0])),
        Response::Error("Finish the layout check first.".into())
    );
}

#[test]
fn a_write_error_during_a_fade_does_not_leave_the_pattern_on_the_board() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));

    // The next fade's first frame fails: the calibration ends, and handing the board back fails too.
    r.fake.state().write_error = Some("transient".into());
    show(&r, grid([0.4, 0.4]));
    r.wait_for("the failed calibration to end", |r| !r.engine.armed());
    assert!(!is_profile(&r));

    // The board takes writes again. The dialog's `EndCalibration` finds nothing running, and still the profile
    // reaches the board.
    r.fake.state().write_error = None;
    assert_eq!(end(&r), Response::Ok);
    assert!(is_profile(&r), "the pattern is gone");
}

#[test]
fn a_rescan_shows_the_pattern_again_and_the_calibration_goes_on() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    let target = pattern_frame(&grid([0.0, 0.0]));
    wait_for_still(&r, &target);
    let before = writes(&r);

    // A rescan may have reset the board's lighting.
    r.usb_event(Rig::usb(UsbEvent::Arrived));
    r.devices();
    assert_eq!(writes(&r), before + 1);
    let w = r.fake.last_write("A").unwrap();
    assert!(w.still && w.colors == target);
    assert_eq!(
        r.req(Request::StartLayoutCheck {
            device: Rig::id("A")
        }),
        Response::Error("Finish the calibration first.".into())
    );
    assert_eq!(end(&r), Response::Ok);
    assert!(is_profile(&r));
}

#[test]
fn a_rescan_that_changes_the_layout_ends_it_and_shows_the_profile() {
    let r = qwerty_rig();
    show(&r, grid([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));

    // The test pattern is drawn for one layout.
    r.fake.state().boards[0].layout = "qwerty-iso";
    r.usb_event(Rig::usb(UsbEvent::Arrived));
    r.devices();
    let w = r.fake.last_write("A").unwrap();
    assert_eq!(w.layout, "qwerty-iso");
    assert!(w.still);
    assert_eq!(w.colors, profile_frame(&layouts()[1]));
    assert!(!r.engine.armed());
    assert_none_runs(&r);
}

#[test]
fn an_animated_profile_moves_again_after_the_calibration() {
    let r = Rig::start(fake_board(), tempfile::tempdir().unwrap(), true);
    r.plug("A");
    let Response::Profiles(list) = r.req(Request::ListProfiles) else {
        panic!("expected Profiles")
    };
    let Response::Profile(mut draft) = r.req(Request::GetProfile { id: list.active.id }) else {
        panic!("expected a Profile")
    };
    draft.layers = vec![Layer::new(EffectSpec::Wave {
        speed: 1.0,
        direction: Direction::default(),
        colors: vec![RED, BLUE],
        settings: Default::default(),
    })];
    assert_eq!(r.req(Request::PreviewProfile(draft)), Response::Ok);
    let from = writes(&r);
    r.wait_for("moving frames", |r| writes(r) >= from + 3);

    let target = pattern_frame(&grid([0.0, 0.0]));
    assert_eq!(show(&r, grid([0.0, 0.0])), Response::Ok);
    wait_for_still(&r, &target);
    let during = writes(&r);
    assert_eq!(end(&r), Response::Ok);

    // The profile's own frames come back: the one handed back (still), then moving ones, each later than the last.
    r.wait_for("moving frames again", |r| writes(r) >= during + 5);
    let after = &r.fake.writes_to("A")[during..];
    assert!(after[0].still && after[1..].iter().all(|w| !w.still));
    let times: Vec<Duration> = after.iter().map(|w| wave_time(w.colors[0])).collect();
    assert!(times.windows(2).all(|p| p[1] > p[0]), "{times:?}");
    assert!(r.engine.armed(), "the animation has its timer back");
}

#[test]
fn exiting_with_keep_does_not_leave_a_pattern_or_a_check_key_on_the_board() {
    let keep = |r: &Rig| {
        let mut settings = dim();
        settings.on_exit = OnExit::Keep;
        assert_eq!(r.req(Request::SetSettings(settings)), Response::Ok);
    };
    let r = qwerty_rig();
    keep(&r);
    show(&r, grid([0.0, 0.0]));
    wait_for_still(&r, &pattern_frame(&grid([0.0, 0.0])));
    r.engine.shutdown();
    assert!(is_profile(&r), "the test pattern outlived the daemon");

    let r = qwerty_rig();
    keep(&r);
    let step = r.req(Request::StartLayoutCheck {
        device: Rig::id("A"),
    });
    assert!(matches!(
        step,
        Response::LayoutCheck(LayoutCheckState::Step { .. })
    ));
    assert!(!is_profile(&r));
    r.engine.shutdown();
    assert!(is_profile(&r), "the lit key outlived the daemon");
}
