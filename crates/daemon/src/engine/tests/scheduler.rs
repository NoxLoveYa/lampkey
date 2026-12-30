//! The frame scheduler, Raw Input registration, the preview stream, pausing and exit behavior.
//!
//! The animated and reactive profiles come from `test_renderer`: `Wave` asks to run again at once, so only the
//! frame rate cap paces it, and each of its frames holds the time it was rendered at. No test sleeps: the engine
//! answers `armed()` after everything sent before, and polling is for events that need time to pass.

use std::{cell::RefCell, sync::atomic::Ordering};

use effects::{FrameCtx, Next};
use led_core::{
    BoardEvent, Direction, EffectSpec, KeyPress, KeyState, KeyUse, Layer, Place, Profile, Settings,
    settings::OnExit, switches::CalibrationPattern,
};
use platform::{raw_input::KeyNeeds, system_events::PowerEvent};

use super::*;
use crate::engine::{
    fake::OTHER_PID,
    legends::{AGAIN, EVERY, TRIES},
    scene::Renderer,
    test_renderer::{is_fading, wave_time},
};

fn one_board() -> Rig {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r
}

pub(super) fn saved(r: &Rig) -> Profile {
    let Response::Profiles(list) = r.req(Request::ListProfiles) else {
        panic!("expected Profiles")
    };
    match r.req(Request::GetProfile { id: list.active.id }) {
        Response::Profile(p) => p,
        other => panic!("{other:?}"),
    }
}

fn wave() -> Layer {
    Layer::new(EffectSpec::Wave {
        speed: 1.0,
        direction: Direction::default(),
        colors: vec![RED, BLUE],
        settings: Default::default(),
    })
}

pub(super) fn ripple() -> Layer {
    Layer::new(EffectSpec::Ripple {
        colors: vec![RED],
        speed: 1.0,
        settings: Default::default(),
    })
}

/// Shows `layers` as a draft, at `fps` when given.
pub(super) fn show(r: &Rig, layers: Vec<Layer>, fps: Option<u8>) {
    let mut draft = saved(r);
    draft.layers = layers;
    draft.fps = fps;
    assert_eq!(r.req(Request::PreviewProfile(draft)), Response::Ok);
}

fn set_settings(r: &Rig, change: impl FnOnce(&mut Settings)) {
    let mut settings = Settings::default();
    change(&mut settings);
    assert_eq!(r.req(Request::SetSettings(settings)), Response::Ok);
}

fn writes(r: &Rig) -> usize {
    r.fake.writes_to("A").len()
}

/// Polls until board A has `count` more writes than `from`.
fn wait_for_writes(r: &Rig, from: usize, count: usize) {
    r.wait_for("more frames", |r| writes(r) >= from + count);
}

/// The render times of the frames written to A since write number `from`.
fn frame_times(r: &Rig, from: usize) -> Vec<Duration> {
    r.fake
        .writes_to("A")
        .iter()
        .skip(from)
        .map(|w| wave_time(w.colors[0]))
        .collect()
}

fn assert_spaced(times: &[Duration], at_least: Duration) {
    assert!(times.len() >= 2);
    for pair in times.windows(2) {
        // The frames hold whole milliseconds.
        assert!(
            pair[1] >= pair[0] + at_least - Duration::from_millis(1),
            "frames at {:?} and {:?} are closer than {at_least:?}",
            pair[0],
            pair[1]
        );
    }
}

// --- the timer ----------------------------------------------------------------------------------------------------

#[test]
fn a_static_profile_arms_no_timer_and_writes_nothing_more() {
    let r = one_board();
    assert!(!r.engine.armed(), "no animation, no wakeups");
    let before = writes(&r);
    assert_eq!(before, 1);
    // Requests that change nothing on the board do not write either.
    r.req(Request::ListProfiles);
    r.req(Request::GetSettings);
    assert!(!r.engine.armed());
    assert_eq!(writes(&r), before);
}

#[test]
fn an_animated_profile_runs_at_the_capped_rate_and_stops_when_it_ends() {
    let r = one_board();
    set_settings(&r, |s| s.fps_cap = 15);
    let from = writes(&r);
    show(&r, vec![wave()], None);
    assert!(r.engine.armed());
    wait_for_writes(&r, from, 4);
    assert_spaced(&frame_times(&r, from), interval_of_fps(15));
    assert_eq!(
        *r.host.fine_timer.lock().unwrap(),
        [true],
        "the finer tick is on while animating"
    );

    // Back to the saved static profile: the timer goes.
    r.req(Request::RevertProfile);
    assert!(!r.engine.armed());
    // The host hears of it as the engine goes back to waiting, a moment after the reply.
    let deadline = Instant::now() + Duration::from_secs(10);
    while r.host.fine_timer.lock().unwrap().last() != Some(&false) {
        assert!(Instant::now() < deadline, "the finer tick stayed on");
        std::thread::yield_now();
    }
    let after = writes(&r);
    assert!(!r.engine.armed());
    assert_eq!(
        writes(&r),
        after,
        "nothing is written once the animation ended"
    );
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn the_lowest_of_the_settings_cap_the_profile_rate_and_the_device_rate_wins() {
    let r = one_board();
    // The fake board takes 60; the settings allow 60; the profile asks for 15.
    set_settings(&r, |s| s.fps_cap = 60);
    let from = writes(&r);
    show(&r, vec![wave()], Some(15));
    wait_for_writes(&r, from, 4);
    assert_spaced(&frame_times(&r, from), interval_of_fps(15));

    // The cap is applied live: the profile has no rate of its own now.
    set_settings(&r, |s| s.fps_cap = 30);
    show(&r, vec![wave()], None);
    let from = writes(&r);
    wait_for_writes(&r, from, 4);
    assert_spaced(&frame_times(&r, from), interval_of_fps(30));
}

fn interval_of_fps(fps: u32) -> Duration {
    super::super::scene::interval(fps)
}

#[test]
fn a_new_cap_applies_to_the_running_animation_without_showing_the_profile_again() {
    let r = one_board();
    set_settings(&r, |s| s.fps_cap = 15);
    show(&r, vec![wave()], None);
    wait_for_writes(&r, writes(&r), 2);

    // Faster: the frames after the change come at the new interval, well inside the old one.
    set_settings(&r, |s| s.fps_cap = 60);
    let from = writes(&r);
    wait_for_writes(&r, from, 8);
    let times = frame_times(&r, from);
    assert_spaced(&times, interval_of_fps(60));
    assert!(
        times
            .windows(2)
            .any(|p| p[1] - p[0] < interval_of_fps(15) - Duration::from_millis(5)),
        "still at the old rate: {times:?}"
    );

    // Slower: after the frame the change finds due, nothing comes sooner than the new interval.
    set_settings(&r, |s| s.fps_cap = 15);
    let from = writes(&r);
    wait_for_writes(&r, from, 4);
    assert_spaced(&frame_times(&r, from)[1..], interval_of_fps(15));
}

#[test]
fn a_reactive_profile_waits_for_keys_without_a_timer() {
    let r = one_board();
    show(&r, vec![ripple()], None);
    assert!(
        !r.engine.armed(),
        "OnInput blocks until a key event or a command"
    );
    let from = writes(&r);
    assert_eq!(r.colors("A"), vec![Rgb::BLACK; 4]);

    r.engine.key(KeyId::Space, KeyState::Down);
    r.wait_for("the key's frame", |r| writes(r) > from);
    assert_eq!(
        r.colors("A"),
        [Rgb::BLACK, Rgb::BLACK, Rgb::BLACK, Rgb::WHITE]
    );

    // The key is spent: waiting again.
    assert!(!r.engine.armed());
    let after = writes(&r);
    // The release is an event too: one more frame, then waiting again.
    r.engine.key(KeyId::Space, KeyState::Up);
    r.wait_for("the key's release", |r| writes(r) > after);
    assert_eq!(r.colors("A"), vec![Rgb::BLACK; 4]);
    assert!(!r.engine.armed());
}

fn fade() -> Layer {
    Layer::new(EffectSpec::Fade {
        colors: vec![RED],
        speed: 1.0,
        settings: Default::default(),
    })
}

/// The space bar's color in each frame written to A since write number `from`.
fn space_colors(r: &Rig, from: usize) -> Vec<Rgb> {
    r.fake
        .writes_to("A")
        .iter()
        .skip(from)
        .map(|w| w.colors[3])
        .collect()
}

#[test]
fn a_fading_key_renders_at_60_fps_under_a_15_fps_cap_and_the_engine_then_sleeps() {
    let r = one_board();
    set_settings(&r, |s| s.fps_cap = 15);
    show(&r, vec![fade()], None);
    r.engine.key(KeyId::Space, KeyState::Down);
    r.wait_for("the key to light", lit);
    assert!(!r.engine.armed(), "a held key has no timer");

    let from = writes(&r);
    r.engine.key(KeyId::Space, KeyState::Up);
    r.wait_for("the fade to end", nothing_held);
    let times: Vec<Duration> = space_colors(&r, from)
        .into_iter()
        .filter(|c| is_fading(*c))
        .map(wave_time)
        .collect();
    assert!(times.len() >= 6, "{times:?}");
    assert_spaced(&times, interval_of_fps(60));
    assert!(
        times
            .windows(2)
            .any(|p| p[1] - p[0] < Duration::from_millis(40)),
        "at the 15 fps cap: {times:?}"
    );
    assert!(!r.engine.armed(), "the fade is over: no wakeups");
    let after = writes(&r);
    r.req(Request::GetSettings);
    assert_eq!(writes(&r), after);
}

#[test]
fn a_wave_under_a_fade_goes_back_to_its_own_cadence_when_the_fade_ends() {
    let r = one_board();
    set_settings(&r, |s| s.fps_cap = 15);
    show(&r, vec![fade(), wave()], None);
    r.engine.key(KeyId::Space, KeyState::Down);
    r.wait_for("the key to light", lit);

    let from = writes(&r);
    r.engine.key(KeyId::Space, KeyState::Up);
    // The wave's color on the space bar: the fade is gone.
    r.wait_for("the fade to end", |r| {
        let c = r.colors("A")[3];
        c != Rgb::WHITE && !is_fading(c)
    });
    let ended = writes(&r) - 1;
    let during = frame_times(&r, from);
    assert!(
        during
            .windows(2)
            .any(|p| p[1] - p[0] < Duration::from_millis(40)),
        "the wave sped up with the fade: {during:?}"
    );

    wait_for_writes(&r, ended, 5);
    assert_spaced(&frame_times(&r, ended), interval_of_fps(15));
}

/// Moves for two renders (a timer), then stays on the color of the second: the frame that ends the motion equals the
/// one before it.
struct Settling {
    renders: u8,
}

impl Renderer for Settling {
    fn render(&mut self, ctx: &FrameCtx) -> (Frame, Next) {
        self.renders += 1;
        let v = self.renders.min(2) * 10;
        let next = if self.renders < 3 {
            Next::At(ctx.t)
        } else {
            Next::OnInput
        };
        (Frame::filled(ctx.keys.len(), Rgb::new(v, v, v)), next)
    }

    fn needs_input(&self) -> bool {
        false
    }
}

fn settling(_: &[Layer]) -> Box<dyn Renderer> {
    Box::new(Settling { renders: 0 })
}

fn stills(r: &Rig, from: usize) -> Vec<bool> {
    r.fake
        .writes_to("A")
        .iter()
        .skip(from)
        .map(|w| w.still)
        .collect()
}

#[test]
fn the_frame_that_ends_a_motion_is_written_still_even_when_equal_to_the_one_before() {
    let r = Rig::with_renderer(vec![board("A", "ansi", LayoutStatus::Exact)], settling);
    r.plug("A");
    r.wait_for("the third frame", |r| writes(r) >= 3);
    let written = r.fake.writes_to("A");
    assert_eq!(stills(&r, 0), [false, false, true]);
    assert_eq!(
        written[1].colors, written[2].colors,
        "the same 8-bit frame, written again as still"
    );
    // Nothing more once it stays.
    r.req(Request::GetSettings);
    assert!(!r.engine.armed());
    assert_eq!(writes(&r), 3);
}

#[test]
fn a_scene_that_stays_is_written_still_and_one_with_a_timer_is_not() {
    let r = one_board();
    assert_eq!(stills(&r, 0), [true], "a static profile");
    set_settings(&r, |s| s.brightness = 0.5);
    assert_eq!(
        stills(&r, 0),
        [true, true],
        "a brightness change rescales a still scene"
    );

    let from = writes(&r);
    show(&r, vec![wave()], None);
    wait_for_writes(&r, from, 3);
    assert!(
        stills(&r, from).iter().all(|s| !s),
        "{:?}",
        stills(&r, from)
    );
}

#[test]
fn keys_do_nothing_while_no_effect_reads_them() {
    let r = one_board();
    r.engine.key(KeyId::KeyA, KeyState::Down);
    assert!(!r.engine.armed());
    assert_eq!(writes(&r), 1);
    assert!(
        r.host.input.lock().unwrap().is_empty(),
        "Raw Input was never asked for"
    );
}

// --- Raw Input registration -----------------------------------------------------------------------------------------

fn registrations(r: &Rig) -> Vec<bool> {
    r.host.input.lock().unwrap().clone()
}

/// A board with a Caps Lock key, and where its light is.
fn caps_board() -> (Rig, usize) {
    let layout = crate::engine::fake::qwerty_layout();
    let at = layout.index_of(KeyId::CapsLock).unwrap();
    let fake = Fake::new(vec![board("A", "qwerty", LayoutStatus::Exact)]);
    fake.state().layouts = vec![layout];
    let r = Rig::start(fake, tempfile::tempdir().unwrap(), true);
    r.plug("A");
    (r, at)
}

fn turn_caps_lock(r: &Rig, on: bool) {
    // Windows changes it a moment after the key: the press and the release are still told the old state, so only
    // a later check can see the new one.
    r.host.caps.store(on, std::sync::atomic::Ordering::SeqCst);
    r.host
        .caps_late
        .store(2, std::sync::atomic::Ordering::SeqCst);
    r.engine.key(KeyId::CapsLock, KeyState::Down);
    r.engine.key(KeyId::CapsLock, KeyState::Up);
}

#[test]
fn the_caps_lock_key_is_lit_while_caps_lock_is_on() {
    let (r, at) = caps_board();
    let look = r.colors("A");
    let mut lit = look.clone();
    lit[at] = Settings::default().caps_color;
    r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
    r.req(Request::GetSettings);
    assert_eq!(r.colors("A"), look, "not turned on");
    assert!(registrations(&r).is_empty(), "no key is read for it");

    set_settings(&r, |s| s.caps_light = true);
    assert_eq!(r.colors("A"), lit, "it was on before");
    assert_eq!(registrations(&r), [true]);
    turn_caps_lock(&r, false);
    r.wait_for("the look to be back", |r| r.colors("A") == look);
    turn_caps_lock(&r, true);
    r.wait_for("the light", |r| r.colors("A") == lit);
    r.wait_for("the checks to end", |r| !r.engine.armed());

    lit[at] = BLUE;
    set_settings(&r, |s| {
        s.caps_light = true;
        s.caps_color = BLUE;
    });
    assert_eq!(r.colors("A"), lit, "the colour of the settings");
    set_settings(&r, |s| s.caps_light = false);
    assert_eq!(r.colors("A"), look);
    assert_eq!(registrations(&r), [true, false]);
}

/// Caps Lock pressed under an elevated window is never heard.
#[test]
fn any_key_press_mends_a_light_that_missed_caps_lock() {
    let (r, at) = caps_board();
    let look = r.colors("A");
    let mut lit = look.clone();
    lit[at] = Settings::default().caps_color;
    set_settings(&r, |s| s.caps_light = true);
    r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
    press(&r, KeyId::KeyA);
    r.wait_for("the light", |r| r.colors("A") == lit);
    r.wait_for("the check to end", |r| !r.engine.armed());
    // Windows is late with this one, as when it ends Caps Lock on Shift.
    r.host
        .caps
        .store(false, std::sync::atomic::Ordering::SeqCst);
    r.host
        .caps_late
        .store(1, std::sync::atomic::Ordering::SeqCst);
    press(&r, KeyId::ShiftLeft);
    r.wait_for("the look to be back", |r| r.colors("A") == look);
}

#[test]
fn a_board_that_comes_back_shows_caps_lock_as_it_is_now() {
    let (r, at) = caps_board();
    let look = r.colors("A");
    let mut lit = look.clone();
    lit[at] = Settings::default().caps_color;
    set_settings(&r, |s| s.caps_light = true);
    r.unplug("A");
    r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
    r.plug("A");
    r.wait_for("the light", |r| r.colors("A") == lit);
}

#[test]
fn a_key_whose_write_finds_the_board_gone_has_it_retried() {
    let (r, at) = caps_board();
    let mut lit = r.colors("A");
    lit[at] = Settings::default().caps_color;
    set_settings(&r, |s| s.caps_light = true);
    r.fake.state().drop_writes = 1;
    r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
    r.engine.key(KeyId::CapsLock, KeyState::Down);
    // No command follows: only the engine's own retry can write it again.
    r.wait_for("the light", |r| r.colors("A") == lit);
}

#[test]
fn a_board_without_a_caps_lock_key_reads_no_keys_for_its_light() {
    let r = one_board();
    let look = r.colors("A");
    r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
    set_settings(&r, |s| s.caps_light = true);
    assert!(registrations(&r).is_empty());
    assert_eq!(r.colors("A"), look);

    // Keys heard for the preview arm nothing either.
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    press(&r, KeyId::CapsLock);
    assert!(!r.engine.armed());
}

fn press(r: &Rig, key: KeyId) {
    r.engine.key(key, KeyState::Down);
    r.engine.key(key, KeyState::Up);
}

#[test]
fn caps_lock_is_checked_only_while_a_board_can_show_the_light() {
    let (r, at) = caps_board();
    let look = r.colors("A");
    let mut lit = look.clone();
    lit[at] = Settings::default().caps_color;
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    press(&r, KeyId::CapsLock);
    assert!(!r.engine.armed(), "the light is off");

    // Windows is late with the press and the release, so that only a check can light the key. No check is asserted to
    // be armed still: by the time this thread looks, all may have run.
    let late = |answers| {
        r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
        r.host
            .caps_late
            .store(answers, std::sync::atomic::Ordering::SeqCst);
    };
    set_settings(&r, |s| s.caps_light = true);
    late(2);
    press(&r, KeyId::CapsLock);
    r.wait_for("the light", |r| r.colors("A") == lit);
    set_settings(&r, |s| s.caps_light = false);
    assert!(!r.engine.armed(), "turned off: the checks go");

    for (pause, resume) in [
        (PowerEvent::SessionLocked, PowerEvent::SessionUnlocked),
        (PowerEvent::DisplayOff, PowerEvent::DisplayOn),
    ] {
        r.host
            .caps
            .store(false, std::sync::atomic::Ordering::SeqCst);
        set_settings(&r, |s| s.caps_light = true);
        assert_eq!(r.colors("A"), look);
        press(&r, KeyId::CapsLock);
        r.engine.power(pause);
        assert!(!r.engine.armed(), "{pause:?}: paused");
        let paused = writes(&r);
        r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
        press(&r, KeyId::CapsLock);
        assert!(!r.engine.armed(), "{pause:?}: a key arms nothing");
        assert_eq!(writes(&r), paused, "{pause:?}: nothing written");
        // The one question asked as the pause ends is answered late: only a check armed by its end sees the light.
        late(1);
        r.engine.power(resume);
        r.wait_for("the checks after the pause", |r| r.colors("A") == lit);
    }
}

fn needs(r: &Rig) -> (bool, bool) {
    let KeyNeeds {
        every_key,
        caps_lock,
        ..
    } = *r.host.needs.lock().unwrap();
    (every_key, caps_lock)
}

#[test]
fn only_an_effect_or_the_preview_asks_for_every_key() {
    let (r, _) = caps_board();
    set_settings(&r, |s| s.caps_light = true);
    assert_eq!(needs(&r), (false, true));
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(needs(&r), (true, true));
    r.engine.key(KeyId::KeyA, KeyState::Down);
    assert_eq!(r.req(Request::Unsubscribe(Topic::Preview)), Response::Ok);
    assert_eq!(needs(&r), (false, true));

    // The release of A is not heard now: it is not held for ever.
    r.events();
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(previews(&r).last().unwrap().1, []);
    assert_eq!(registrations(&r), [true], "registered all along");
}

#[test]
fn a_board_in_a_calibration_cannot_show_the_light() {
    let (r, at) = caps_board();
    set_settings(&r, |s| s.caps_light = true);
    let mut lit = r.colors("A");
    lit[at] = Settings::default().caps_color;
    let id = Rig::id("A");
    let show = Request::ShowCalibration {
        device: id.clone(),
        pattern: CalibrationPattern::Uniform { uv: [0.3, 0.3] },
        plain: Vec::new(),
    };
    assert_eq!(r.req(show), Response::Ok);
    assert_eq!(needs(&r), (false, false));
    r.host.caps.store(true, std::sync::atomic::Ordering::SeqCst);
    press(&r, KeyId::CapsLock);
    assert_eq!(r.req(Request::EndCalibration { device: id }), Response::Ok);
    assert_eq!(needs(&r), (false, true));
    assert_eq!(r.colors("A"), lit);
}

/// `look` with its first light, the key at the place `(0, 0)`, dark.
fn first_dark(look: &[Rgb]) -> Vec<Rgb> {
    let mut dark = look.to_vec();
    dark[0] = Rgb::BLACK;
    dark
}

#[test]
fn the_signs_listen_only_when_turned_on_and_leave_the_look_as_it_was() {
    let r = one_board();
    assert!(registrations(&r).is_empty());
    set_settings(&r, |s| {
        s.fn_layer = true;
        s.caps_light = true;
    });
    assert_eq!(registrations(&r), [true]);
    let needs = *r.host.needs.lock().unwrap();
    assert!(needs.fn_held && !needs.every_key, "no key is named for it");
    let look = r.colors("A");

    r.fn_held(&[PID]);
    assert_ne!(r.colors("A"), look, "Fn is held");
    r.fn_held(&[]);
    assert_eq!(r.colors("A"), look, "and let go");

    // A lock takes the release away.
    r.fn_held(&[PID]);
    r.engine.power(PowerEvent::SessionLocked);
    r.req(Request::GetSettings);
    assert_eq!(r.colors("A"), look);
    r.engine.power(PowerEvent::SessionUnlocked);

    // Turned off while held.
    r.fn_held(&[PID]);
    assert_ne!(r.colors("A"), look);
    set_settings(&r, |s| {
        s.fn_layer = false;
        s.caps_light = false;
    });
    assert_eq!(r.colors("A"), look);
    assert_eq!(registrations(&r), [true, false]);
}

/// A board's answer to a question about its layer: the key at the place `(0, 0)` in `colour`.
fn layer(colour: Rgb) -> Vec<((u8, u8), led_core::FnLight)> {
    vec![((0, 0), led_core::FnLight::Colour(colour))]
}

const GREEN: Rgb = Rgb::new(0, 255, 0);

#[test]
fn a_held_fn_shows_the_layer_the_board_tells() {
    let r = one_board();
    r.factory
        .tells_fn
        .store(true, std::sync::atomic::Ordering::SeqCst);
    *r.host.fn_layer.lock().unwrap() = layer(GREEN);
    set_settings(&r, |s| s.fn_layer = true);
    r.fn_held(&[PID]);
    r.wait_for("the layer to show", |r| r.colors("A")[0] == GREEN);
    assert_eq!(*r.host.fn_asked.lock().unwrap(), [(VID, PID)]);
}

#[test]
fn a_held_fn_shows_on_its_own_board_and_on_neither_of_two_of_one_model() {
    let ordering = std::sync::atomic::Ordering::SeqCst;
    let mut other = board("B", "ansi", LayoutStatus::Exact);
    other.pid = OTHER_PID;
    let r = Rig::new(vec![
        board("A", "ansi", LayoutStatus::Exact),
        other,
        board("C", "ansi", LayoutStatus::Exact),
    ]);
    r.factory.tells_fn.store(true, ordering);
    r.plug("A");
    r.plug("B");
    set_settings(&r, |s| s.fn_layer = true);
    let look = r.colors("A");
    *r.host.fn_layer.lock().unwrap() = layer(GREEN);

    // A is asked and never answers: that holds back its own picture alone.
    r.host.fn_slow.store(true, ordering);
    r.fn_held(&[PID]);
    assert_eq!(
        (r.colors("A"), r.colors("B")),
        (look.clone(), look.clone()),
        "no map built in meanwhile, and nothing on B"
    );
    r.host.fn_slow.store(false, ordering);
    r.fn_held(&[PID, OTHER_PID]);
    r.wait_for("B's layer", |r| r.colors("B")[0] == GREEN);
    assert_eq!(r.colors("A"), look);
    assert_eq!(
        *r.host.fn_asked.lock().unwrap(),
        [(VID, PID), (VID, OTHER_PID)]
    );

    let question = r.host.fn_waiting.lock().unwrap().pop().unwrap();
    question.answer.send(layer(GREEN)).unwrap();
    (question.answered)();
    r.wait_for("A's layer", |r| r.colors("A")[0] == GREEN);
    r.fn_held(&[PID]);
    assert_eq!(r.colors("B"), look, "let go on B");

    // C is a second board of A's model: which of them holds Fn cannot be told.
    r.plug("C");
    assert_eq!((r.colors("A"), r.colors("C")), (look.clone(), look));
}

#[test]
fn with_the_light_off_fn_neither_wakes_a_dark_board_nor_asks_it_anything() {
    let r = one_board();
    r.factory
        .tells_fn
        .store(true, std::sync::atomic::Ordering::SeqCst);
    sleeping(&r, 0, 1);
    idle_for(&r, 1);
    settle(&r);
    assert!(dark(&r.colors("A")));
    let from = writes(&r);
    assert!(!r.host.needs.lock().unwrap().fn_held);
    r.fn_held(&[PID]);
    assert!(!r.engine.armed(), "nothing fades back");
    assert_eq!(writes(&r), from);
    assert!(r.host.fn_asked.lock().unwrap().is_empty());
}

#[test]
fn a_held_fn_keeps_the_light_on_and_a_lost_release_ends_with_the_sleep_mode_s_bound() {
    let r = one_board();
    let look = r.colors("A");
    set_settings(&r, |s| {
        s.fn_layer = true;
        s.sleep = true;
        s.dim_after = 1;
        s.off_after = 0;
    });
    idle_for(&r, 1);
    settle(&r);
    assert!(light(&r.colors("A")) < light(&look), "dim");

    r.fn_held(&[PID]);
    settle(&r);
    let pictured = r.colors("A");
    assert_ne!(pictured, look);
    idle_for(&r, 5);
    assert_eq!(r.colors("A"), pictured, "held, so someone is there");

    // The release never comes.
    idle_for(&r, 6);
    settle(&r);
    let after = r.colors("A");
    assert!(
        after.iter().all(|&c| c == after[0]),
        "no picture: {after:?}"
    );
    assert!(light(&after) < light(&look), "and nothing keeps the light");
}

#[test]
fn a_replug_that_the_sdk_did_not_see_drops_the_question_and_the_layer() {
    let ordering = std::sync::atomic::Ordering::SeqCst;
    let r = one_board();
    r.factory.tells_fn.store(true, ordering);
    *r.host.fn_layer.lock().unwrap() = layer(GREEN);
    set_settings(&r, |s| s.fn_layer = true);
    let look = r.colors("A");
    // The board is still listed: the SDK has not seen it go.
    let replug = || {
        r.usb_event(r.usb_of("A", UsbEvent::Removed));
        r.usb_event(r.usb_of("A", UsbEvent::Arrived));
        r.devices();
    };
    r.fn_held(&[PID]);
    r.wait_for("the layer to show", |r| r.colors("A")[0] == GREEN);
    r.fn_held(&[]);

    replug();
    r.host.fn_slow.store(true, ordering);
    r.fn_held(&[PID]);
    assert_eq!(
        r.colors("A"),
        look,
        "what was told before the replug is gone"
    );
    let question = r.host.fn_waiting.lock().unwrap().pop().expect("asked anew");

    replug();
    assert!(question.called_off.load(ordering));
    // The late answer finds nobody.
    assert!(question.answer.send(layer(GREEN)).is_err());
}

#[test]
fn quitting_with_keep_while_fn_is_held_leaves_the_look() {
    let r = one_board();
    set_settings(&r, |s| {
        s.fn_layer = true;
        s.on_exit = OnExit::Keep;
    });
    let look = r.colors("A");
    r.fn_held(&[PID]);
    assert_ne!(r.colors("A"), look);
    r.engine.shutdown();
    assert_eq!(r.colors("A"), look);
}

#[test]
fn a_question_to_a_board_is_called_off_once_nobody_wants_its_answer() {
    let ordering = std::sync::atomic::Ordering::SeqCst;
    let r = one_board();
    r.factory.tells_fn.store(true, ordering);
    r.host.fn_slow.store(true, ordering);
    set_settings(&r, |s| s.fn_layer = true);
    let look = r.colors("A");
    let press = || {
        r.fn_held(&[PID]);
        let question = r.host.fn_waiting.lock().unwrap().pop();
        question.expect("the board is asked")
    };
    let called_off = |end: &dyn Fn(), undo: &dyn Fn()| {
        let question = press();
        assert!(!question.called_off.load(ordering));
        end();
        r.req(Request::GetSettings);
        assert!(question.called_off.load(ordering));
        undo();
        r.fn_held(&[]);
    };

    called_off(&|| set_settings(&r, |s| s.fn_layer = false), &|| {
        set_settings(&r, |s| s.fn_layer = true);
    });
    called_off(&|| r.engine.power(PowerEvent::SessionLocked), &|| {
        r.engine.power(PowerEvent::SessionUnlocked);
    });
    called_off(&|| r.engine.power(PowerEvent::DisplayOff), &|| {
        r.engine.power(PowerEvent::DisplayOn);
    });
    called_off(&|| r.unplug("A"), &|| r.plug("A"));
    r.wait_for("the look to be back", |r| r.colors("A") == look);

    // The look stays until the first answer, which comes as a word of its own.
    let question = press();
    assert_eq!(r.colors("A"), look, "no map built in meanwhile");
    question.answer.send(layer(GREEN)).unwrap();
    drop(question.answer);
    (question.answered)();
    r.wait_for("the layer to show", |r| r.colors("A")[0] == GREEN);
}

#[test]
fn a_question_that_never_comes_back_is_given_up_and_the_map_built_in_shows() {
    let ordering = std::sync::atomic::Ordering::SeqCst;
    let r = one_board();
    r.factory.tells_fn.store(true, ordering);
    r.host.fn_slow.store(true, ordering);
    set_settings(&r, |s| s.fn_layer = true);
    let look = r.colors("A");
    r.fn_held(&[PID]);
    let question = r.host.fn_waiting.lock().unwrap().pop().expect("asked");
    assert_eq!(r.colors("A"), look, "no map built in meanwhile");
    r.engine.pass(crate::engine::fn_queries::EXPIRY);
    assert_ne!(r.colors("A"), look);
    assert!(question.called_off.load(ordering));
}

#[test]
fn a_fn_dropped_at_a_lock_a_display_off_or_a_system_sleep_is_asked_about_anew() {
    let r = one_board();
    let asked = || r.host.fn_retold.load(std::sync::atomic::Ordering::SeqCst);
    let power = |event| {
        r.engine.power(event);
        r.req(Request::GetSettings);
    };
    power(PowerEvent::Resumed);
    assert_eq!(asked(), 0, "the light is off");
    set_settings(&r, |s| s.fn_layer = true);
    let events = [
        PowerEvent::Resumed,
        PowerEvent::SessionLocked,
        PowerEvent::DisplayOff,
    ];
    for (nth, event) in events.into_iter().enumerate() {
        r.fn_held(&[PID]);
        power(event);
        assert_eq!(asked(), nth + 1, "{event:?}");
    }
}

#[test]
fn a_fn_held_through_a_layout_check_shows_once_it_ends() {
    let ordering = std::sync::atomic::Ordering::SeqCst;
    let r = one_board();
    r.factory.tells_fn.store(true, ordering);
    *r.host.fn_layer.lock().unwrap() = layer(GREEN);
    set_settings(&r, |s| s.fn_layer = true);
    let device = Rig::id("A");
    let check = r.req(Request::StartLayoutCheck {
        device: device.clone(),
    });
    assert!(matches!(check, Response::LayoutCheck(_)), "{check:?}");
    r.fn_held(&[PID]);
    assert!(r.host.fn_asked.lock().unwrap().is_empty());
    assert_eq!(r.req(Request::CancelLayoutCheck { device }), Response::Ok);
    r.wait_for("the layer to show", |r| r.colors("A")[0] == GREEN);
}

#[test]
fn a_fn_held_as_a_calibration_times_out_shows_then() {
    let ordering = std::sync::atomic::Ordering::SeqCst;
    let idle = Duration::from_secs(60);
    let fake = Fake::new(vec![board("A", "qwerty", LayoutStatus::Exact)]);
    fake.state().layouts = vec![crate::engine::fake::qwerty_layout()];
    let dir = tempfile::tempdir().unwrap();
    let r = Rig::start_with(fake, dir, true, |config| config.calibration_idle = idle);
    r.plug("A");
    r.factory.tells_fn.store(true, ordering);
    // This board's first key, Tab, sits at (1, 0).
    *r.host.fn_layer.lock().unwrap() = vec![((1, 0), led_core::FnLight::Colour(GREEN))];
    set_settings(&r, |s| s.fn_layer = true);
    let show = Request::ShowCalibration {
        device: Rig::id("A"),
        pattern: CalibrationPattern::Uniform { uv: [0.3, 0.3] },
        plain: Vec::new(),
    };
    assert_eq!(r.req(show), Response::Ok);
    r.fn_held(&[PID]);
    r.engine.pass(idle);
    r.wait_for("the layer to show", |r| r.colors("A")[0] == GREEN);
}

#[test]
fn a_locked_key_goes_dark_until_its_board_says_otherwise() {
    let r = one_board();
    set_settings(&r, |s| s.lock_light = true);
    assert_eq!(registrations(&r), [true]);
    let needs = *r.host.needs.lock().unwrap();
    assert!(needs.locks && !needs.every_key, "no key is named for it");
    let look = r.colors("A");
    let place: &[(u8, u8)] = &[(0, 0)];
    r.locks(&[(PID, place)]);
    assert_eq!(r.colors("A"), first_dark(&look));
    r.locks(&[(PID, &[])]);
    assert_eq!(r.colors("A"), look);

    // Typing that reaches Raw Input may be another keyboard's: it mends nothing.
    r.locks(&[(PID, place)]);
    press(&r, KeyId::KeyA);
    r.devices();
    assert_eq!(r.colors("A"), first_dark(&look));

    // Off and on again starts over, also past what was on its way from before.
    set_settings(&r, |_| {});
    assert_eq!(registrations(&r).last(), Some(&false));
    r.locks(&[(PID, place)]);
    assert_eq!(r.colors("A"), look);
    set_settings(&r, |s| s.lock_light = true);
    assert_eq!(r.colors("A"), look);
    r.locks_of(needs.lock_round, &[(PID, place)]);
    assert_eq!(r.colors("A"), look, "of the round before");

    // With the only board unplugged none is wanted, and what was known is gone.
    r.locks(&[(PID, place)]);
    r.unplug("A");
    r.plug("A");
    r.wait_for("the look to be back", |r| r.colors("A") == look);
}

/// The labels the window was last told since the last call, if any, after all that is due has been done.
fn labels(r: &Rig) -> Option<Vec<String>> {
    r.engine.pass(Duration::ZERO);
    r.events().into_iter().rev().find_map(|event| match event {
        Event::Labels { labels, .. } => Some(labels.into_values().collect()),
        _ => None,
    })
}

#[test]
fn labels_are_asked_for_only_while_a_board_is_shown_and_read_again_for_another_profile() {
    let r = Rig::new(vec![
        board("A", "ansi", LayoutStatus::Exact),
        board("C", "ansi", LayoutStatus::Exact),
    ]);
    r.factory.tells_fn.store(true, Ordering::SeqCst);
    r.plug("A");
    let set = |name| {
        *r.host.key_map.lock().unwrap() = vec![((0, 0), KeyUse::Named(name))];
    };
    let told = |name: &str| Some(vec![name.to_owned()]);
    let none = || Some(Vec::<String>::new());
    let asked = || std::mem::take(&mut *r.host.labels_asked.lock().unwrap());
    let shown = || {
        r.req(Request::ShowLabels {
            device: Rig::id("A"),
        })
    };
    // The board answers what it was asked, and what the window is told then.
    let answer = || {
        // After what was sent before, so that its questions are there to be answered.
        r.engine.pass(Duration::ZERO);
        r.host.finish_labels(true);
        labels(&r)
    };
    // The next poll, answered.
    let later = || {
        r.engine.pass(EVERY);
        answer()
    };

    set("Mute");
    assert!(matches!(shown(), Response::Error(_)), "no preview");
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    later();
    assert!(asked().is_empty(), "no board is shown");
    assert_eq!(shown(), Response::Ok);
    assert_eq!(answer(), told("Mute"));
    assert_eq!(asked(), [true]);
    // The same profile: only its number is asked for, and nothing is told.
    assert_eq!(later(), None);
    assert_eq!(asked(), [false]);
    set("P1");
    r.host.profile.store(1, Ordering::SeqCst);
    // Another number: the keys are asked for at once.
    assert_eq!(later(), None);
    assert_eq!(answer(), told("P1"));
    assert_eq!(asked(), [false, true]);

    // Back from the vendor's app, in the same profile: the keys are asked for anew. While `Fn` is held, its layer's
    // are shown, also with the light for it off.
    set("Fn");
    *r.host.fn_map.lock().unwrap() = vec![((0, 0), KeyUse::Named("Stop"))];
    assert_eq!(shown(), Response::Ok);
    assert_eq!(answer(), told("Fn"));
    r.fn_held(&[PID]);
    assert_eq!(labels(&r), told("Stop"));
    assert!(r.host.fn_asked.lock().unwrap().is_empty(), "no light");
    r.fn_held(&[]);
    assert_eq!(labels(&r), told("Fn"));
    asked();

    // Back again while a read is under way, which may be from before the last change: another one follows it, and
    // none beside it.
    assert_eq!(shown(), Response::Ok);
    set("Home");
    assert_eq!(shown(), Response::Ok);
    assert_eq!(shown(), Response::Ok);
    assert_eq!(asked(), [true]);
    assert_eq!(answer(), told("Fn"));
    assert_eq!(asked(), [true]);
    assert_eq!(answer(), told("Home"));
    assert!(asked().is_empty());
    set("Fn");
    assert_eq!(shown(), Response::Ok);
    assert_eq!(answer(), told("Fn"));

    // A second board of its model: which is which cannot be told.
    r.plug("C");
    assert_eq!(labels(&r), none());
    asked();
    later();
    assert!(asked().is_empty());
    r.unplug("C");
    assert_eq!(answer(), told("Fn"));

    // Unplugged, nothing is kept.
    r.unplug("A");
    assert_eq!(labels(&r), none());
    r.plug("A");
    assert_eq!(answer(), told("Fn"));

    // One question without an answer keeps the labels, a second one in a row drops them.
    let unanswered = || {
        r.engine.pass(EVERY);
        r.host.finish_labels(false);
        labels(&r)
    };
    assert_eq!(unanswered(), None);
    assert_eq!(unanswered(), none());
    assert_eq!(later(), told("Fn"));
    asked();

    // Nothing is asked while locked; the keys are read again after.
    r.engine.power(PowerEvent::SessionLocked);
    later();
    assert!(asked().is_empty());
    set("P2");
    r.engine.power(PowerEvent::SessionUnlocked);
    assert_eq!(answer(), told("P2"));
    assert_eq!(asked(), [true]);

    // Nor once the window shows the keyboard no more.
    r.req(Request::Unsubscribe(Topic::Preview));
    later();
    assert!(asked().is_empty());
}

#[test]
fn a_board_without_a_key_map_is_then_asked_only_for_its_profile() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.factory.tells_fn.store(true, Ordering::SeqCst);
    r.host.no_key_map.store(true, Ordering::SeqCst);
    r.plug("A");
    let asked = || std::mem::take(&mut *r.host.labels_asked.lock().unwrap());
    let answer = || {
        r.engine.pass(Duration::ZERO);
        r.host.finish_labels(true);
        r.engine.pass(Duration::ZERO);
    };
    let later = || {
        r.engine.pass(EVERY);
        answer();
    };
    let show = || {
        let device = Rig::id("A");
        assert_eq!(r.req(Request::ShowLabels { device }), Response::Ok);
        answer();
    };

    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    show();
    assert_eq!(asked(), [true]);
    later();
    later();
    assert_eq!(asked(), [false, false]);
    // Another profile is read in full, once.
    r.host.profile.store(1, Ordering::SeqCst);
    later();
    answer();
    later();
    assert_eq!(asked(), [false, true, false]);
    // And so is the same one when the window becomes the active one again.
    show();
    later();
    assert_eq!(asked(), [true, false]);

    // A part that failed is tried once more, and no more than that.
    r.host.part_missed.store(true, Ordering::SeqCst);
    show();
    later();
    later();
    later();
    assert_eq!(asked(), [true, true, false, false]);
}

#[test]
fn a_profile_key_has_the_shown_board_asked_at_once() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.factory.tells_fn.store(true, Ordering::SeqCst);
    r.plug("A");
    let on = |number, name: &str| {
        r.host.profile.store(number, Ordering::SeqCst);
        *r.host.profile_name.lock().unwrap() = name.to_owned();
    };
    let asked = || std::mem::take(&mut *r.host.labels_asked.lock().unwrap());
    // What was sent has been handled. The test's clock stands still: no poll falls due.
    let handled = || r.engine.pass(Duration::ZERO);
    let told = || {
        handled();
        r.events().into_iter().rev().find_map(|event| match event {
            Event::Labels { profile, .. } => Some(profile.map(|p| p.name)),
            _ => None,
        })
    };
    let answer = || {
        handled();
        r.host.finish_labels(true);
        told()
    };
    let switch = |pid| {
        let board = (VID, pid);
        r.engine.board_event(BoardEvent::Profile { board });
    };
    let watched = || r.host.needs.lock().unwrap().profile_of;

    on(0, "Work");
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(watched(), None, "no board is shown");
    let device = Rig::id("A");
    assert_eq!(r.req(Request::ShowLabels { device }), Response::Ok);
    assert_eq!(answer(), Some(Some("Work".into())));
    assert_eq!(watched(), Some((VID, PID)));
    asked();
    switch(OTHER_PID);
    handled();
    assert!(asked().is_empty(), "another board's key");

    on(1, "Setas");
    switch(PID);
    // Nothing else is sent to the engine meanwhile.
    r.wait_for("its number, at once", |r| {
        !r.host.labels_asked.lock().unwrap().is_empty()
    });
    assert_eq!(asked(), [false]);
    // More of them while that is under way: none beside it, and the whole read that follows covers them.
    switch(PID);
    switch(PID);
    handled();
    assert!(asked().is_empty());
    answer();
    assert_eq!(asked(), [true]);
    // The profile changes again while its keys are read: what was read is not told, as the board says it is on
    // another one by then.
    on(2, "Racing");
    switch(PID);
    assert_eq!(answer(), None);
    assert_eq!(asked(), [false]);
    assert_eq!(answer(), None);
    assert_eq!(asked(), [true]);
    assert_eq!(answer(), Some(Some("Racing".into())));
    assert!(asked().is_empty());
    // A switch during a read that changes nothing: told once the board has said it is still on that profile.
    on(2, "Drift");
    let device = Rig::id("A");
    assert_eq!(r.req(Request::ShowLabels { device }), Response::Ok);
    assert_eq!(told(), Some(Some("Racing".into())), "what the window had");
    switch(PID);
    assert_eq!(answer(), None);
    assert_eq!(asked(), [true, false]);
    assert_eq!(answer(), Some(Some("Drift".into())));
    assert!(asked().is_empty());

    // A board that goes takes its profile along.
    r.unplug("A");
    assert_eq!(told(), Some(None));
    assert_eq!(watched(), None);
    r.plug("A");
    assert_eq!(answer(), Some(Some("Drift".into())));
    r.req(Request::Unsubscribe(Topic::Preview));
    assert_eq!(watched(), None, "the last viewer is gone");
}

#[test]
fn a_press_lights_where_it_was_made_on_its_own_board_and_what_it_types_on_another() {
    let mut other = board("B", "ansi", LayoutStatus::Exact);
    other.pid = OTHER_PID;
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact), other]);
    r.plug("A");
    r.plug("B");
    show(&r, vec![fade()], None);
    // Keys set to Enter, whose own cap is the third of each board, pressed on board A.
    let made = |col| {
        let at = Some(Place {
            reader: 1,
            board: (VID, PID),
            cell: (0, col),
        });
        KeyPress {
            key: KeyId::Enter,
            at,
        }
    };
    let lit = |key: &str| -> Vec<usize> {
        let colors = r.colors(key);
        (0..colors.len())
            .filter(|&i| colors[i] == Rgb::WHITE)
            .collect()
    };
    let now = |press: KeyPress, state, a: &[usize], b: &[usize]| {
        r.engine.key(press, state);
        r.wait_for("the keys lit", |_| lit("A") == a && lit("B") == b);
    };
    now(made(0), KeyState::Down, &[0], &[2]);
    // A second key set alike, and another keyboard: B's Enter goes down with the first and up with the last.
    now(made(1), KeyState::Down, &[0, 1], &[2]);
    now(KeyId::Enter.into(), KeyState::Down, &[0, 1, 2], &[2]);
    now(made(0), KeyState::Up, &[1, 2], &[2]);
    now(KeyId::Enter.into(), KeyState::Up, &[1], &[2]);
    now(made(1), KeyState::Up, &[], &[]);
}

#[test]
fn a_lock_whose_frame_finds_the_board_gone_is_shown_when_it_is_back() {
    let r = one_board();
    set_settings(&r, |s| s.lock_light = true);
    let look = r.colors("A");
    r.fake.state().drop_writes = 1;
    let round = r.host.needs.lock().unwrap().lock_round;
    r.engine.board_event(lock_event(round, &[(PID, &[(0, 0)])]));
    // Nothing else is asked of the engine: its own retry has to bring the frame.
    r.wait_for("the frame to be written again", |r| {
        r.colors("A") == first_dark(&look)
    });
}

#[test]
fn a_lock_shows_on_its_own_board_and_on_neither_of_two_of_one_model() {
    let mut other = board("B", "ansi", LayoutStatus::Exact);
    other.pid = OTHER_PID;
    let r = Rig::new(vec![
        board("A", "ansi", LayoutStatus::Exact),
        other,
        board("C", "ansi", LayoutStatus::Exact),
    ]);
    r.plug("A");
    r.plug("B");
    set_settings(&r, |s| s.lock_light = true);
    let look = r.colors("A");
    let dark = first_dark(&look);
    let place: &[(u8, u8)] = &[(0, 0)];
    r.locks(&[(PID, &[]), (OTHER_PID, place)]);
    assert_eq!((r.colors("A"), r.colors("B")), (look.clone(), dark.clone()));
    r.locks(&[(PID, place), (OTHER_PID, place)]);
    assert_eq!(r.colors("A"), dark);

    // C is a second board of A's model: which of them is which cannot be told.
    r.plug("C");
    assert_eq!((r.colors("A"), r.colors("C")), (look.clone(), look.clone()));
    r.locks(&[(PID, place), (OTHER_PID, place), (PID, &[(0, 1)])]);
    assert_eq!((r.colors("A"), r.colors("C")), (look.clone(), look.clone()));
    assert_eq!(r.colors("B"), dark, "the other model is told apart");

    // C goes: A's lock is the window's to keep, and the engine forgets nothing by itself.
    r.locks(&[(PID, place), (OTHER_PID, place)]);
    r.unplug("C");
    assert_eq!(r.colors("A"), dark);
}

#[test]
fn without_its_light_a_key_lock_neither_wakes_a_dark_board_nor_is_kept() {
    let r = one_board();
    let look = r.colors("A");
    sleeping(&r, 0, 1);
    idle_for(&r, 1);
    settle(&r);
    assert!(dark(&r.colors("A")));
    let from = writes(&r);
    let mut event = lock_event(0, &[(PID, &[(0, 0)])]);
    let BoardEvent::Locks { pressed, .. } = &mut event else {
        unreachable!("a lock event")
    };
    *pressed = Some(((VID, PID), (0, 0)));
    r.engine.board_event(event);
    r.devices();
    assert!(!r.host.needs.lock().unwrap().locks);
    assert!(!r.engine.armed(), "nothing fades back");
    assert_eq!(writes(&r), from);
    set_settings(&r, |s| s.lock_light = true);
    r.wait_for("the light, with no lock", |r| r.colors("A") == look);
}
#[test]
fn raw_input_is_registered_only_while_something_needs_keys() {
    let r = one_board();
    assert!(registrations(&r).is_empty());

    show(&r, vec![ripple()], None);
    assert_eq!(registrations(&r), [true]);
    // Another edit that still needs keys does not register again.
    show(&r, vec![ripple(), wave()], None);
    assert_eq!(registrations(&r), [true]);

    r.req(Request::RevertProfile);
    assert_eq!(registrations(&r), [true, false]);
}

#[test]
fn a_preview_subscriber_keeps_raw_input_registered_until_it_leaves() {
    let r = one_board();
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(registrations(&r), [true]);
    // A profile that needs keys as well changes nothing while someone watches.
    show(&r, vec![ripple()], None);
    r.req(Request::RevertProfile);
    assert_eq!(registrations(&r), [true]);

    assert_eq!(r.req(Request::Unsubscribe(Topic::Preview)), Response::Ok);
    assert_eq!(registrations(&r), [true, false]);
}

#[test]
fn a_closed_connection_ends_its_preview_and_the_registration() {
    let r = one_board();
    let gui = Client::new();
    assert_eq!(
        r.engine.request(&gui, Request::Subscribe(Topic::Preview)),
        Response::Ok
    );
    assert_eq!(registrations(&r), [true]);
    r.engine.client_gone(gui.id);
    assert!(!r.engine.armed());
    assert_eq!(registrations(&r), [true, false]);
}

#[test]
fn a_reactive_look_reads_keys_only_while_a_board_is_connected() {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    show(&r, vec![ripple()], None);
    assert!(registrations(&r).is_empty(), "no board can show it");

    r.plug("A");
    assert_eq!(registrations(&r), [true]);
    r.unplug("A");
    assert_eq!(registrations(&r), [true, false]);
    r.plug("A");
    assert_eq!(registrations(&r), [true, false, true]);

    // The preview is a reason of its own.
    r.unplug("A");
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(registrations(&r), [true, false, true, false, true]);
}

#[test]
fn a_reactive_look_reads_keys_only_while_the_provider_is_loaded() {
    let r = Rig::start(
        Fake::new(vec![board("A", "ansi", LayoutStatus::Exact)]),
        tempfile::tempdir().unwrap(),
        false,
    );
    r.plug("A");
    show(&r, vec![ripple()], None);
    assert!(registrations(&r).is_empty(), "the SDK is missing");

    let id = || "fake-rgb".to_owned();
    r.factory
        .installed
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(r.req(Request::ReloadProvider { id: id() }), Response::Ok);
    assert_eq!(registrations(&r), [true]);
    assert_eq!(r.req(Request::UnloadProvider { id: id() }), Response::Ok);
    assert_eq!(registrations(&r), [true, false]);
}

// --- the preview ------------------------------------------------------------------------------------------------------

fn previews(r: &Rig) -> Vec<(Vec<Rgb>, Vec<KeyId>)> {
    r.events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Preview {
                frame, keys_down, ..
            } => Some((frame.to_vec(), keys_down)),
            _ => None,
        })
        .collect()
}

#[test]
fn subscribing_sends_the_current_frame_before_brightness_and_key_changes_follow() {
    let r = one_board();
    set_settings(&r, |s| s.brightness = 0.5);
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(
        previews(&r),
        [(vec![DEFAULT_COLOR; 4], vec![])],
        "the preview shows the effect, not the dimmed board"
    );

    r.engine.key(KeyId::KeyA, KeyState::Down);
    r.engine.key(KeyId::Space, KeyState::Down);
    assert!(!r.engine.armed());
    let mut down = vec![KeyId::KeyA, KeyId::Space];
    down.sort();
    assert_eq!(
        previews(&r),
        [(vec![DEFAULT_COLOR; 4], down)],
        "the newest state of the keys, with no new write to the board"
    );
    r.engine.key(KeyId::KeyA, KeyState::Up);
    r.engine.armed();
    assert_eq!(previews(&r), [(vec![DEFAULT_COLOR; 4], vec![KeyId::Space])]);

    // Unsubscribing clears what the engine knew of the keys: a new subscriber starts from none.
    r.req(Request::Unsubscribe(Topic::Preview));
    r.req(Request::Subscribe(Topic::Preview));
    assert_eq!(previews(&r), [(vec![DEFAULT_COLOR; 4], vec![])]);
}

#[test]
fn the_preview_follows_the_frame_rate_cap_and_stops_on_unsubscribe() {
    let r = one_board();
    set_settings(&r, |s| s.fps_cap = 15);
    show(&r, vec![wave()], None);
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);

    // Poll the outbox, which keeps only the newest preview: each different frame is a different render.
    let times = RefCell::new(Vec::<Duration>::new());
    r.wait_for("four different previews", |r| {
        let mut times = times.borrow_mut();
        for (frame, _) in previews(r) {
            let t = wave_time(frame[0]);
            if times.last() != Some(&t) {
                times.push(t);
            }
        }
        times.len() >= 4
    });
    assert_spaced(&times.borrow(), interval_of_fps(15));

    // After the reply nothing more is pushed, though the board goes on.
    assert_eq!(r.req(Request::Unsubscribe(Topic::Preview)), Response::Ok);
    previews(&r);
    let from = writes(&r);
    wait_for_writes(&r, from, 3);
    assert!(previews(&r).is_empty());
}

// --- sleep ----------------------------------------------------------------------------------------------------------------

/// `units` of the sleep mode's time go by, and the fade they start comes to its end.
fn idle_for(r: &Rig, units: u32) {
    r.engine.pass(UNIT * units);
    r.engine.pass(UNIT / 30);
}

/// The sleep mode on, with these idle times.
fn sleeping(r: &Rig, dim_after: u8, off_after: u8) {
    set_settings(r, |s| {
        s.sleep = true;
        s.dim_after = dim_after;
        s.off_after = off_after;
    });
}

fn light(colors: &[Rgb]) -> u32 {
    colors
        .iter()
        .map(|c| u32::from(c.r) + u32::from(c.g) + u32::from(c.b))
        .sum()
}

fn dark(colors: &[Rgb]) -> bool {
    light(colors) == 0
}

/// The frames written to A since write number `from`.
fn frames(r: &Rig, from: usize) -> Vec<Vec<Rgb>> {
    let all = r.fake.writes_to("A");
    all.into_iter().skip(from).map(|w| w.colors).collect()
}

/// Until nothing is left to write.
fn settle(r: &Rig) {
    r.wait_for("the last frame", |r| !r.engine.armed());
}

#[test]
fn without_a_key_the_light_dims_then_goes_out_and_a_key_brings_it_back() {
    let r = one_board();
    let look = r.colors("A");
    sleeping(&r, 1, 5);
    assert_eq!(registrations(&r), [true], "it listens for the key");
    let from = writes(&r);
    idle_for(&r, 1);
    settle(&r);
    let dim = r.colors("A");
    assert!(!dark(&dim) && light(&dim) < light(&look), "{dim:?}");
    idle_for(&r, 4);
    settle(&r);
    assert!(dark(&r.colors("A")));
    let down: Vec<u32> = frames(&r, from).iter().map(|f| light(f)).collect();
    assert!(down.windows(2).all(|w| w[1] <= w[0]), "only down: {down:?}");

    press(&r, KeyId::KeyA);
    r.wait_for("the light to come back", |r| r.colors("A") == look);
}

#[test]
fn a_dark_keyboard_moves_nothing_until_a_key() {
    let r = asleep(|_| {});
    assert!(dark(&r.colors("A")));
    let from = writes(&r);
    r.engine.key(KeyId::KeyA, KeyState::Down);
    assert!(r.engine.armed(), "it goes on");
    wait_for_writes(&r, from, 2);
}

/// The wave, on a keyboard that is dark by now.
fn asleep(change: impl FnOnce(&mut led_core::Settings)) -> Rig {
    let r = one_board();
    show(&r, vec![wave()], None);
    set_settings(&r, |s| {
        s.sleep = true;
        s.dim_after = 0;
        s.off_after = 1;
        change(s);
    });
    idle_for(&r, 1);
    settle(&r);
    r
}

#[test]
fn the_display_and_an_unlock_wake_only_where_the_settings_say_so() {
    let turns = [
        (PowerEvent::DisplayOff, PowerEvent::DisplayOn),
        (PowerEvent::SessionLocked, PowerEvent::SessionUnlocked),
    ];
    for (screen, unlock) in [(true, false), (false, true)] {
        for ((away, back), wakes) in turns.into_iter().zip([screen, unlock]) {
            let r = asleep(|s| {
                s.wake_screen = screen;
                s.wake_unlock = unlock;
            });
            r.engine.power(away);
            r.engine.power(back);
            assert_eq!(r.engine.armed(), wakes, "{back:?}, {screen}, {unlock}");
            r.engine.key(KeyId::KeyA, KeyState::Down);
            assert!(r.engine.armed(), "a key always does");
        }
    }
}

#[test]
fn the_mouse_wakes_only_when_asked_to() {
    let r = asleep(|_| {});
    assert_eq!(*r.host.idle_asked.lock().unwrap(), 0, "nothing is asked");
    let r = asleep(|s| s.wake_mouse = true);
    let from = writes(&r);
    *r.host.idle.lock().unwrap() = Some(Duration::ZERO);
    wait_for_writes(&r, from, 2);
}

#[test]
fn without_a_keyboard_nothing_is_timed_and_the_first_one_back_is_lit() {
    let r = one_board();
    let look = r.colors("A");
    set_settings(&r, |s| {
        s.sleep = true;
        s.dim_after = 0;
        s.off_after = 1;
        s.wake_mouse = true;
    });
    idle_for(&r, 1);
    settle(&r);
    assert!(dark(&r.colors("A")));
    r.unplug("A");
    assert!(!r.engine.pass(Duration::ZERO), "no timer and no question");
    r.engine.pass(UNIT * 5);
    let from = writes(&r);
    r.plug("A");
    r.wait_for("a frame", |r| writes(r) > from);
    settle(&r);
    for frame in frames(&r, from) {
        assert_eq!(frame, look, "lit from the first frame on");
    }
    assert!(r.engine.pass(Duration::ZERO), "the time runs again");
}

#[test]
fn a_fade_writes_no_more_often_than_the_board_takes_frames() {
    let mut slow = board("A", "ansi", LayoutStatus::Exact);
    slow.max_fps = 10;
    let r = Rig::new(vec![slow]);
    r.plug("A");
    show(&r, vec![wave()], None);
    sleeping(&r, 0, 1);
    let from = writes(&r);
    wait_for_writes(&r, from, 1);
    r.engine.pass(UNIT);
    r.wait_for("the board to be dark and quiet", |r| {
        // Waking for something else does not bring a step forward.
        r.engine.pass(Duration::ZERO);
        !r.engine.armed()
    });
    let all = r.fake.writes_to("A");
    assert!(dark(&all.last().unwrap().colors));
    for pair in all[from..].windows(2) {
        let gap = pair[1].at - pair[0].at;
        assert!(gap >= Duration::from_millis(90), "two writes {gap:?} apart");
    }
}

/// A rescan sends the frame again, between two steps of a fade: the next step waits from there.
#[test]
fn a_frame_sent_again_during_a_fade_keeps_the_boards_frame_rate() {
    let mut slow = board("A", "ansi", LayoutStatus::Exact);
    slow.max_fps = 4;
    // A fade of 20 s: no stall of this test outlasts it.
    let unit = Duration::from_secs(600);
    let r = Rig::with_sleep_unit(vec![slow], unit);
    r.plug("A");
    sleeping(&r, 0, 1);
    r.engine.pass(unit);
    // To the middle of the fade, where every step changes the light.
    r.engine.pass(unit / 60);
    let from = writes(&r);
    wait_for_writes(&r, from, 1);
    let step = r.fake.last_write("A").unwrap().at;
    // Well into the wait for the next one.
    r.wait_for("half a step", |_| {
        step.elapsed() > Duration::from_millis(150)
    });
    r.plug("A");
    // Only the frame sent again is a still one while the fade goes on.
    let after_again = |r: &Rig| {
        let all = r.fake.writes_to("A");
        let again = all.iter().skip(from).position(|w| w.still)? + from;
        Some(all.get(again + 1)?.at - all[again].at)
    };
    r.wait_for("the next step", |r| after_again(r).is_some());
    let gap = after_again(&r).unwrap();
    assert!(
        gap >= Duration::from_millis(240),
        "two writes {gap:?} apart"
    );
}

/// A sleep unit whose fades outlast any stall of a test: they end only when the test moves the time on.
const LONG_UNIT: Duration = Duration::from_secs(3600);

/// A colour that is dragged makes the scene anew at every step; the board's frame rate holds all the same.
#[test]
fn a_look_changed_during_a_fade_keeps_the_boards_frame_rate_and_the_last_one_arrives() {
    let mut slow = board("A", "ansi", LayoutStatus::Exact);
    slow.max_fps = 10;
    let r = Rig::with_sleep_unit(vec![slow], LONG_UNIT);
    r.plug("A");
    sleeping(&r, 1, 0);
    let paint = |color| {
        let layer = Layer::new(EffectSpec::Static {
            colors: vec![color],
            direction: Default::default(),
            settings: Default::default(),
        });
        show(&r, vec![layer], None);
    };
    paint(RED);
    let from = writes(&r);
    r.engine.pass(LONG_UNIT);
    // The first of these brings the light back, and all of them come while it does.
    for color in [GREEN, BLUE, RED, GREEN, BLUE] {
        paint(color);
    }
    // The fade comes to its end, and one more change follows right behind its last frame.
    r.engine.pass(LONG_UNIT / 30);
    settle(&r);
    assert_eq!(r.colors("A"), vec![BLUE; 4], "held back, then sent");
    paint(RED);
    settle(&r);
    assert_eq!(r.colors("A"), vec![RED; 4], "the last one");
    let all = r.fake.writes_to("A");
    for pair in all[from..].windows(2) {
        let gap = pair[1].at - pair[0].at;
        assert!(gap >= Duration::from_millis(90), "two writes {gap:?} apart");
    }
}

#[test]
fn a_resting_keyboard_gets_the_sleep_light_in_one_still_write() {
    let r = one_board();
    show(&r, vec![wave()], None);
    sleeping(&r, 0, 1);
    r.engine.power(PowerEvent::SessionLocked);
    r.engine.armed();
    let from = writes(&r);
    r.engine.pass(UNIT);
    let written = r.fake.writes_to("A").split_off(from);
    assert_eq!(written.len(), 1, "{written:?}");
    assert!(dark(&written[0].colors) && written[0].still, "{written:?}");
    assert!(!r.engine.armed(), "and nothing more");

    // With "Rest while you are away" off, it moves on and fades as usual.
    set_settings(&r, |s| {
        s.sleep = true;
        s.dim_after = 1;
        s.off_after = 0;
        s.pause_when_locked = false;
    });
    idle_for(&r, 0);
    let from = writes(&r);
    r.engine.pass(UNIT);
    wait_for_writes(&r, from, 3);
    assert!(r.fake.writes_to("A").iter().skip(from).all(|w| !w.still));
}

/// The board is gone as the fade's dark frame reaches it, with no word from USB: only the engine's retry brings it
/// back.
#[test]
fn a_board_lost_as_it_goes_dark_comes_back_lit() {
    let r = one_board();
    let look = r.colors("A");
    sleeping(&r, 0, 1);
    // Armed before the fade starts: the board takes light until the fade first writes none.
    r.fake.state().drop_dark = true;
    r.engine.pass(UNIT);
    // The fade ends by itself: moving the time on again could start a round that sees the board gone.
    r.wait_for("the dark frame to fail", |r| !r.fake.state().drop_dark);
    // No request is sent meanwhile: the round after one would see the board gone by itself.
    r.wait_for("the retry and all it brings", |r| !r.engine.armed());
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert_eq!(r.colors("A"), look);
}

#[test]
fn a_screen_that_only_dimmed_does_not_wake_the_keyboard() {
    let r = asleep(|s| s.wake_screen = true);
    // Windows says "on" as it dims the screen: it was never off.
    r.engine.power(PowerEvent::DisplayOn);
    assert!(!r.engine.armed());
}

#[test]
fn after_the_pc_slept_the_frame_goes_out_again() {
    let r = one_board();
    let (look, from) = (r.colors("A"), writes(&r));
    r.engine.power(PowerEvent::Resumed);
    r.engine.armed();
    assert_eq!(frames(&r, from), [look]);
    assert_eq!(r.fake.state().forgotten, 1, "also past what was last sent");
}

/// A brand may set its board's mode of light anew after it, which a board may save.
#[test]
fn nothing_but_a_system_sleep_forgets_what_was_sent() {
    let r = one_board();
    for event in [
        PowerEvent::SessionLocked,
        PowerEvent::SessionUnlocked,
        PowerEvent::DisplayOff,
        PowerEvent::DisplayOn,
    ] {
        r.engine.power(event);
    }
    sleeping(&r, 0, 1);
    r.engine.pass(UNIT);
    assert_eq!(r.req(Request::SetLight(false)), Response::Ok);
    assert_eq!(r.req(Request::SetLight(true)), Response::Ok);
    assert_eq!(r.fake.state().forgotten, 0);
}

#[test]
fn after_the_pc_slept_a_test_pattern_goes_out_again() {
    let check = Rig::new(vec![board("A", "ansi", LayoutStatus::Guessed)]);
    check.plug("A");
    let device = Rig::id("A");
    let started = check.req(Request::StartLayoutCheck { device });
    assert!(matches!(started, Response::LayoutCheck(_)), "{started:?}");
    let (calibration, _) = caps_board();
    let show = Request::ShowCalibration {
        device: Rig::id("A"),
        pattern: CalibrationPattern::Uniform { uv: [0.5, 0.5] },
        plain: vec![],
    };
    assert_eq!(calibration.req(show), Response::Ok);

    for r in [check, calibration] {
        settle(&r);
        let (shown, from) = (r.fake.last_write("A").unwrap(), writes(&r));
        r.engine.power(PowerEvent::Resumed);
        r.engine.armed();
        assert_eq!(r.fake.writes_to("A").split_off(from), [shown]);
    }
}

#[test]
fn quitting_while_dim_or_dark_leaves_the_look_at_full() {
    for units in [1, 5] {
        let r = one_board();
        let look = r.colors("A");
        set_settings(&r, |s| {
            s.sleep = true;
            s.dim_after = 1;
            s.off_after = 5;
            s.on_exit = OnExit::Keep;
        });
        idle_for(&r, units);
        settle(&r);
        assert_ne!(r.colors("A"), look);
        r.engine.shutdown();
        let last = r.fake.last_write("A").unwrap();
        assert_eq!((last.colors, last.still), (look, true), "after {units}");
    }
}

#[test]
fn quitting_tries_again_when_the_board_does_not_take_the_full_light() {
    let r = one_board();
    let look = r.colors("A");
    set_settings(&r, |s| {
        s.sleep = true;
        s.dim_after = 0;
        s.off_after = 1;
        s.on_exit = OnExit::Keep;
    });
    idle_for(&r, 1);
    settle(&r);
    r.fake.state().drop_writes = 1;
    r.engine.shutdown();
    assert_eq!(r.colors("A"), look);
}

#[test]
fn a_key_stuck_as_down_does_not_keep_the_light_for_ever() {
    use led_core::settings::SleepEffect;
    // Named, as for the light that comes from the key, and not.
    for effect in [SleepEffect::Key, SleepEffect::Fade] {
        let r = one_board();
        let look = r.colors("A");
        set_settings(&r, |s| {
            s.sleep = true;
            s.dim_after = 0;
            s.off_after = 1;
            s.sleep_effect = effect;
        });
        r.engine.key(KeyId::KeyA, KeyState::Down);
        idle_for(&r, 2);
        settle(&r);
        assert_eq!(r.colors("A"), look, "{effect:?}: someone holds it");
        idle_for(&r, 10);
        settle(&r);
        assert!(dark(&r.colors("A")), "{effect:?}: no word of it too long");
    }
}

#[test]
fn a_held_key_keeps_the_light_as_long_as_windows_says_it_is_held() {
    let r = one_board();
    let look = r.colors("A");
    sleeping(&r, 0, 1);
    r.engine.pressed();
    for _ in 0..3 {
        idle_for(&r, 6);
        r.engine.still_held();
    }
    settle(&r);
    assert_eq!(r.colors("A"), look, "held for 18 units");
    assert_eq!(
        *r.host.held_checks.lock().unwrap(),
        0,
        "the input window asks about a key it does not name"
    );
    r.engine.all_up();
    idle_for(&r, 2);
    settle(&r);
    assert!(dark(&r.colors("A")));
}

#[test]
fn a_key_the_window_lets_go_of_is_no_sign_that_someone_is_there() {
    let r = one_board();
    set_settings(&r, |s| {
        s.sleep = true;
        s.dim_after = 0;
        s.off_after = 1;
        s.sleep_effect = led_core::settings::SleepEffect::Key;
    });
    r.engine.key(KeyId::KeyA, KeyState::Down);
    // No word of the key for too long: dark, though it still counts as down.
    idle_for(&r, 10);
    settle(&r);
    assert!(dark(&r.colors("A")));
    r.engine.let_go(KeyId::KeyA);
    assert!(!r.engine.armed(), "nothing wakes");
    assert!(dark(&r.colors("A")));
    r.events();
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(previews(&r).last().unwrap().1, [], "and it is up");
}

#[test]
fn a_frame_sent_again_on_a_keys_way_that_finds_the_board_gone_has_it_retried() {
    let r = one_board();
    let look = r.colors("A");
    sleeping(&r, 0, 1);
    // The board takes no frame as the light goes out: that one is still owed.
    r.fake.state().write_error = Some("busy".into());
    idle_for(&r, 1);
    settle(&r);
    let from = writes(&r);
    {
        let mut state = r.fake.state();
        state.write_error = None;
        state.drop_writes = 1;
    }
    r.engine.pressed();
    // No command follows: only the engine's own retry can write it again.
    r.wait_for("the light", |r| writes(r) > from && r.colors("A") == look);
}

// --- pausing --------------------------------------------------------------------------------------------------------------

#[test]
fn a_locked_session_or_an_off_display_pauses_animation_with_no_wakeups() {
    let r = one_board();
    show(&r, vec![wave()], None);
    assert!(r.engine.armed());

    for (pause, resume) in [
        (PowerEvent::SessionLocked, PowerEvent::SessionUnlocked),
        (PowerEvent::DisplayOff, PowerEvent::DisplayOn),
    ] {
        r.engine.power(pause);
        assert!(!r.engine.armed(), "{pause:?}: nothing is scheduled");
        let paused = writes(&r);
        assert!(!r.engine.armed());
        assert_eq!(writes(&r), paused);

        r.engine.power(resume);
        assert!(r.engine.armed(), "{resume:?}: animation goes on");
        wait_for_writes(&r, paused, 2);
    }

    // Both reasons must end before it runs again.
    r.engine.power(PowerEvent::SessionLocked);
    r.engine.power(PowerEvent::DisplayOff);
    r.engine.power(PowerEvent::SessionUnlocked);
    assert!(!r.engine.armed());
    r.engine.power(PowerEvent::DisplayOn);
    assert!(r.engine.armed());
}

#[test]
fn pausing_can_be_turned_off_and_takes_effect_at_once() {
    let r = one_board();
    show(&r, vec![wave()], None);
    set_settings(&r, |s| s.pause_when_locked = false);
    r.engine.power(PowerEvent::SessionLocked);
    assert!(r.engine.armed(), "the setting is off: lock changes nothing");

    set_settings(&r, |s| s.pause_when_locked = true);
    assert!(!r.engine.armed(), "turning it on pauses a locked session");
    set_settings(&r, |s| s.pause_when_locked = false);
    assert!(r.engine.armed(), "and turning it off resumes");
}

#[test]
fn a_paused_reactive_profile_ignores_keys() {
    let r = one_board();
    show(&r, vec![ripple()], None);
    r.engine.power(PowerEvent::DisplayOff);
    let from = writes(&r);
    r.engine.key(KeyId::KeyA, KeyState::Down);
    assert!(!r.engine.armed());
    assert_eq!(writes(&r), from);
}

fn lit(r: &Rig) -> bool {
    r.colors("A")[3] == Rgb::WHITE
}

/// A fade layer with the space bar down and lit.
fn fade_with_space_held(r: &Rig) {
    show(
        r,
        vec![Layer::new(EffectSpec::Fade {
            colors: vec![RED],
            speed: 1.0,
            settings: Default::default(),
        })],
        None,
    );
    r.engine.key(KeyId::Space, KeyState::Down);
    r.wait_for("the key to light", lit);
}

fn nothing_held(r: &Rig) -> bool {
    r.colors("A") == vec![Rgb::BLACK; 4]
}

#[test]
fn a_session_lock_releases_the_keys_that_were_down() {
    let r = one_board();
    fade_with_space_held(&r);
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    assert_eq!(previews(&r)[0].1, [KeyId::Space]);

    // Win+L: the release never reaches us.
    r.engine.power(PowerEvent::SessionLocked);
    r.engine.power(PowerEvent::SessionUnlocked);
    r.wait_for("the key to fade", nothing_held);
    r.req(Request::GetSettings);
    assert_eq!(previews(&r).last().unwrap().1, [], "no key is down");
}

/// A release that goes to an elevated window never arrives: the input source is asked about the keys down.
#[test]
fn the_keys_down_are_asked_about_only_while_one_is_down() {
    let r = one_board();
    let checks = |r: &Rig| *r.host.held_checks.lock().unwrap();
    assert_eq!(checks(&r), 0);
    fade_with_space_held(&r);
    r.wait_for("a second check", |r| checks(r) >= 2);
    // The source found the key up and says so.
    r.engine.key(KeyId::Space, KeyState::Up);
    r.req(Request::GetSettings);
    let done = checks(&r);
    r.wait_for("the key to fade", nothing_held);
    assert_eq!(checks(&r), done, "no key is down: nothing is armed");
}

/// Key reading ends with the board, so the release is never heard.
#[test]
fn a_key_held_when_the_board_goes_away_is_not_lit_when_it_returns() {
    let r = one_board();
    fade_with_space_held(&r);
    r.unplug("A");
    r.plug("A");
    r.wait_for("the key to fade", nothing_held);
}

#[test]
fn a_release_during_a_pause_still_reaches_the_effect() {
    let r = one_board();
    fade_with_space_held(&r);
    r.engine.power(PowerEvent::DisplayOff);
    r.engine.key(KeyId::Space, KeyState::Up);
    r.engine.power(PowerEvent::DisplayOn);
    r.wait_for("the key to fade", nothing_held);
}

#[test]
fn an_unchanged_preview_is_not_sent_again() {
    let r = one_board();
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    let pushed = || {
        r.client
            .outbox
            .events_pushed
            .load(std::sync::atomic::Ordering::Relaxed)
    };
    let before = pushed();
    r.engine.key(KeyId::Space, KeyState::Down);
    r.req(Request::GetSettings); // the engine has handled the key
    assert_eq!(pushed(), before + 1, "a key going down is news");
    // The same state again, from a repeat or a reconcile, is not.
    r.engine.key(KeyId::Space, KeyState::Down);
    r.req(Request::GetSettings);
    assert_eq!(pushed(), before + 1);
    r.engine.key(KeyId::Space, KeyState::Up);
    r.req(Request::GetSettings);
    assert_eq!(pushed(), before + 2);
}

// --- a busy engine ---------------------------------------------------------------------------------------------------

#[test]
fn a_steady_stream_of_requests_does_not_starve_the_frames() {
    let r = one_board();
    set_settings(&r, |s| s.fps_cap = 30);
    let from = writes(&r);
    show(&r, vec![wave()], Some(30));
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(200) {
        r.req(Request::GetSettings);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        writes(&r) >= from + 5,
        "{} frames in 200 ms",
        writes(&r) - from
    );
}

// --- the light switched off -------------------------------------------------------------------------------------------------

fn switch_light(r: &Rig, on: bool) {
    assert_eq!(r.req(Request::SetLight(on)), Response::Ok);
}

#[test]
fn the_light_switched_off_is_dark_and_still_and_comes_back_as_it_was() {
    let r = one_board();
    show(&r, vec![wave()], None);
    r.subscribe();
    r.events();
    switch_light(&r, false);
    let last = r.fake.last_write("A").unwrap();
    assert!(dark(&last.colors) && last.still, "{last:?}");
    assert!(!r.engine.armed(), "nothing moves in the dark");
    let tray = r.host.tray.lock().unwrap().last().cloned().unwrap();
    assert!(tray.light_off && tray.status.ends_with("light off"));
    assert_eq!(r.events(), [Event::Light(false)]);

    let from = writes(&r);
    switch_light(&r, false);
    assert!(r.events().is_empty(), "no change, no news");
    assert_eq!(writes(&r), from);

    switch_light(&r, true);
    assert!(!dark(&r.colors("A")));
    assert!(r.engine.armed(), "the wave goes on");
    assert!(!r.host.tray.lock().unwrap().last().unwrap().light_off);
    assert_eq!(r.events(), [Event::Light(true)]);
}

/// Each of these brings light to a keyboard that is merely asleep, or shows another picture.
#[test]
fn only_the_switch_brings_the_light_back() {
    let r = one_board();
    sleeping(&r, 1, 5);
    set_settings(&r, |s| {
        s.sleep = true;
        s.off_after = 1;
        s.dim_after = 0;
        s.wake_mouse = true;
        s.brightness = 0.5;
    });
    switch_light(&r, false);
    assert!(
        !r.engine.pass(UNIT * 3),
        "no time runs and nothing is asked"
    );
    press(&r, KeyId::KeyA);
    show(&r, vec![Layer::new(EffectSpec::solid(RED))], None);
    for event in [
        PowerEvent::SessionLocked,
        PowerEvent::SessionUnlocked,
        PowerEvent::DisplayOff,
        PowerEvent::DisplayOn,
        PowerEvent::Resumed,
    ] {
        r.engine.power(event);
    }
    r.unplug("A");
    r.plug("A");
    set_settings(&r, |s| s.brightness = 1.0);
    assert!(dark(&r.colors("A")), "{:?}", r.colors("A"));
    let writes = frames(&r, 0);
    let off = writes.iter().position(|f| dark(f)).unwrap();
    assert!(writes[off..].iter().all(|f| dark(f)), "no flash of light");

    switch_light(&r, true);
    assert_eq!(r.colors("A"), vec![RED; 4], "with all that was set");
}

#[test]
fn no_sign_shows_and_no_key_is_read_for_one_while_the_light_is_off() {
    let (r, at) = caps_board();
    *r.host.fn_layer.lock().unwrap() = layer(GREEN);
    r.host.caps.store(true, Ordering::SeqCst);
    let signs = |s: &mut Settings| {
        s.caps_light = true;
        s.fn_layer = true;
    };
    set_settings(&r, signs);
    assert_eq!(r.colors("A")[at], Settings::default().caps_color);
    switch_light(&r, false);
    assert_eq!(registrations(&r).last(), Some(&false));
    r.host.caps.store(false, Ordering::SeqCst);
    r.engine.key(KeyId::CapsLock, KeyState::Down);
    r.fn_held(&[PID]);
    assert!(dark(&r.colors("A")));
    assert!(!r.engine.armed(), "Windows is not asked about Caps Lock");
    r.fn_held(&[]);
    switch_light(&r, true);
    assert_eq!(r.colors("A")[at], DEFAULT_COLOR, "as Caps Lock is by now");
}

#[test]
fn the_light_is_on_after_a_restart_and_on_a_keyboard_that_keeps_the_look() {
    let r = one_board();
    let look = r.colors("A");
    set_settings(&r, |s| s.on_exit = OnExit::Keep);
    switch_light(&r, false);
    assert!(dark(&r.colors("A")));
    let r = r.restart();
    assert_eq!(r.colors("A"), look, "the daemon left it lit");
    r.usb_event(r.usb_of("A", UsbEvent::Arrived));
    r.subscribe();
    assert_eq!(r.colors("A"), look);
    let light = |e: &Event| matches!(e, Event::Light(_));
    assert!(!r.events().iter().any(light), "nothing to tell a window");
}

#[test]
fn a_window_that_opens_hears_that_the_light_is_off() {
    let r = one_board();
    switch_light(&r, false);
    r.subscribe();
    assert_eq!(r.events(), [Event::Light(false)]);
}

#[test]
fn a_switch_the_board_did_not_get_still_holds() {
    let r = one_board();
    r.fake.state().write_error = Some("hid timeout".into());
    assert!(matches!(
        r.req(Request::SetLight(false)),
        Response::Applied(_)
    ));
    r.fake.state().write_error = None;
    r.devices();
    assert!(dark(&r.colors("A")), "it goes out again");
}

// --- leaving ------------------------------------------------------------------------------------------------------------------

#[test]
fn on_exit_restore_hands_the_board_back_and_keep_leaves_the_colors() {
    let restore = one_board();
    restore.engine.shutdown();
    assert_eq!(
        restore.fake.state().released,
        1,
        "Restore releases the provider"
    );

    let keep = one_board();
    set_settings(&keep, |s| s.on_exit = OnExit::Keep);
    keep.engine.shutdown();
    assert_eq!(keep.fake.state().released, 0, "Keep does not release");
    assert!(keep.fake.state().restored.is_empty());
    assert!(!keep.fake.state().closed);
    assert_eq!(keep.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn the_wait_for_a_due_time_is_a_whole_number_of_milliseconds_and_never_short() {
    let due = Instant::now() + Duration::from_millis(40) + Duration::from_micros(300);
    let wait = wait_until(due);
    assert_eq!(wait.subsec_nanos() % 1_000_000, 0, "{wait:?}");
    assert!(wait <= Duration::from_millis(41), "{wait:?}");
    assert_eq!(
        wait_until(Instant::now()),
        Duration::ZERO,
        "a time that has come waits no longer"
    );
}

// --- the light for profiles ---------------------------------------------------------------------------------------

/// Board A, which can be asked, with the keys of the first three profiles on its first three keys while `Fn` is held.
fn profile_rig() -> Rig {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.factory.tells_fn.store(true, Ordering::SeqCst);
    let key = |col, number| ((0, col), KeyUse::Profile(number));
    *r.host.fn_map.lock().unwrap() = vec![key(0, 0), key(1, 1), key(2, 2)];
    r.plug("A");
    r
}

/// The board answers what it was asked by now.
fn answer(r: &Rig) {
    r.engine.pass(Duration::ZERO);
    r.host.finish_labels(true);
    r.engine.pass(Duration::ZERO);
}

/// A key that switches the profile is let go on board A.
fn switch_key(r: &Rig) {
    r.engine
        .board_event(BoardEvent::Profile { board: (VID, PID) });
    r.engine.pass(Duration::ZERO);
}

/// The board goes to the profile `number` by one of its keys, and says so at once.
fn take_profile(r: &Rig, number: u32) {
    r.host.profile.store(number, Ordering::SeqCst);
    switch_key(r);
    answer(r);
    // The number first, then the keys of that profile.
    answer(r);
}

fn asked(r: &Rig) -> Vec<bool> {
    std::mem::take(&mut *r.host.labels_asked.lock().unwrap())
}

/// Which keys of A are dark or white, as a blinking one is.
fn blinking(r: &Rig) -> Vec<(usize, Rgb)> {
    let colors = r.colors("A").into_iter().enumerate();
    colors
        .filter(|(_, c)| [Rgb::BLACK, Rgb::WHITE].contains(c))
        .collect()
}

/// The light for profiles on, and the first question answered.
fn watch_profiles(r: &Rig) {
    set_settings(r, |s| s.profile_light = true);
    answer(r);
    asked(r);
}

#[test]
fn a_new_profile_blinks_its_key_as_that_profile_has_it_and_then_all_is_quiet() {
    let r = profile_rig();
    let look = r.colors("A");
    r.engine.pass(EVERY);
    assert!(asked(&r).is_empty(), "off: nothing is asked");
    assert!(!r.host.needs.lock().unwrap().every_profile);

    set_settings(&r, |s| s.profile_light = true);
    answer(&r);
    assert_eq!(asked(&r), [true]);
    assert_eq!(r.colors("A"), look, "the first answer is no news");
    let needs = *r.host.needs.lock().unwrap();
    assert!(needs.every_profile && !needs.every_key, "{needs:?}");

    // The profile it goes to has its key elsewhere than the one before.
    r.host.fn_map.lock().unwrap()[2] = ((0, 3), KeyUse::Profile(2));
    take_profile(&r, 2);
    assert_eq!(asked(&r), [false, true]);
    assert_eq!(blinking(&r), [(3, Rgb::BLACK)]);
    r.engine.pass(Duration::from_millis(125));
    assert_eq!(blinking(&r), [(3, Rgb::WHITE)]);
    r.engine.pass(Duration::from_millis(775));
    assert_eq!(r.colors("A"), look);

    let written = writes(&r);
    assert!(!r.engine.armed());
    r.engine.pass(EVERY * 4);
    assert!(asked(&r).is_empty(), "no poll with no window");
    assert_eq!(writes(&r), written);
}

#[test]
fn a_profile_that_no_key_of_the_board_stands_for_blinks_nothing() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    take_profile(&r, 1);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
    // One without a key, and one linked to a program, whose number is that of no key. The blink of the one the board
    // has left stops.
    for number in [3, 1 << 24] {
        take_profile(&r, number);
        assert_eq!(r.colors("A"), look, "{number}");
    }
    // A key that needs no `Fn` is one as well, and goes before the one that does.
    *r.host.key_map.lock().unwrap() = vec![((0, 3), KeyUse::Profile(1))];
    take_profile(&r, 1);
    assert_eq!(blinking(&r), [(3, Rgb::BLACK)]);
}

#[test]
fn only_a_key_that_takes_the_board_elsewhere_blinks() {
    let r = Rig::new(vec![
        board("A", "ansi", LayoutStatus::Exact),
        board("C", "ansi", LayoutStatus::Exact),
    ]);
    r.factory.tells_fn.store(true, Ordering::SeqCst);
    *r.host.fn_map.lock().unwrap() = vec![((0, 1), KeyUse::Profile(1))];
    r.plug("A");
    let look = r.colors("A");
    let quiet = |what: &str| {
        answer(&r);
        answer(&r);
        assert_eq!(r.colors("A"), look, "{what}");
    };

    // Turned on as the key is let go: what the board says first may be either.
    set_settings(&r, |s| s.profile_light = true);
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    quiet("before the board was heard");
    for _ in 0..TRIES {
        r.engine.pass(AGAIN);
        quiet("it was on that one");
    }
    asked(&r);

    // The key of the profile it is on: asked a few times, as it may be about to leave it, and no longer.
    switch_key(&r);
    for _ in 0..=TRIES {
        quiet("the same profile");
        r.engine.pass(AGAIN);
    }
    r.engine.pass(AGAIN);
    assert_eq!(asked(&r), vec![false; usize::from(TRIES) + 1]);

    // With no key heard, as Wootility switches it, then plugged in again, woken and unlocked on another one.
    r.host.profile.store(0, Ordering::SeqCst);
    r.engine.pass(EVERY);
    assert!(asked(&r).is_empty());
    r.unplug("A");
    r.host.profile.store(1, Ordering::SeqCst);
    r.plug("A");
    quiet("plugged in");
    for (away, back) in [
        (PowerEvent::Resumed, None),
        (PowerEvent::SessionLocked, Some(PowerEvent::SessionUnlocked)),
    ] {
        r.host.profile.fetch_xor(1, Ordering::SeqCst);
        r.engine.power(away);
        back.into_iter().for_each(|back| r.engine.power(back));
        quiet("after being away");
    }

    // A second board of its model: whose key it was cannot be told.
    r.plug("C");
    asked(&r);
    r.host.profile.store(0, Ordering::SeqCst);
    switch_key(&r);
    quiet("two of a model");
    assert!(asked(&r).is_empty());
}

#[test]
fn a_board_that_tells_the_profile_it_is_leaving_is_asked_again_up_to_the_last_try() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    switch_key(&r);
    for _ in 1..TRIES {
        answer(&r);
        r.engine.pass(AGAIN);
    }
    // The last but one is under way, and tells the old one still: the last one is the first to see the new one.
    r.host.profile.store(1, Ordering::SeqCst);
    answer(&r);
    assert_eq!(r.colors("A"), look);
    r.engine.pass(AGAIN);
    answer(&r);
    answer(&r);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
    let mut expected = vec![false; usize::from(TRIES) + 1];
    expected.push(true);
    assert_eq!(asked(&r), expected);
}

/// The boards give no key map: `passing` when it fails this time only, else they have none.
fn no_map(r: &Rig, passing: bool) {
    r.host.no_key_map.store(true, Ordering::SeqCst);
    r.host.part_missed.store(passing, Ordering::SeqCst);
}

/// The boards give their maps again.
fn map_again(r: &Rig) {
    r.host.no_key_map.store(false, Ordering::SeqCst);
    r.host.part_missed.store(false, Ordering::SeqCst);
}

/// A window shows board A.
fn show_a(r: &Rig, client: &Client) {
    let preview = Request::Subscribe(Topic::Preview);
    assert_eq!(r.engine.request(client, preview), Response::Ok);
    let device = Rig::id("A");
    let shown = r.engine.request(client, Request::ShowLabels { device });
    assert_eq!(shown, Response::Ok);
}

#[test]
fn a_blink_on_its_way_is_for_the_profile_the_key_led_to() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    // Wootility goes to a third one before the maps of the second are asked for.
    r.host.profile.store(2, Ordering::SeqCst);
    answer(&r);
    answer(&r);
    assert_eq!(r.colors("A"), look, "no key led there");

    // And before the one more try at a map that failed.
    r.host.profile.store(0, Ordering::SeqCst);
    switch_key(&r);
    no_map(&r, true);
    answer(&r);
    answer(&r);
    map_again(&r);
    r.host.profile.store(1, Ordering::SeqCst);
    r.engine.pass(EVERY);
    answer(&r);
    assert_eq!(r.colors("A"), look, "nor there");
}

#[test]
fn a_window_that_comes_while_a_blink_is_on_its_way_leaves_it() {
    let r = profile_rig();
    watch_profiles(&r);
    // As the board is asked which profile it is on.
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    show_a(&r, &r.client);
    answer(&r);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);

    // Another window, as the keys of the new one are read.
    r.host.profile.store(2, Ordering::SeqCst);
    switch_key(&r);
    answer(&r);
    show_a(&r, &Client::new());
    answer(&r);
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);
}

#[test]
fn a_map_that_fails_to_come_is_waited_for_through_one_more_try() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    // A key leads to the profile `number`, whose maps are then asked for.
    let switch_to = |number| {
        r.host.profile.store(number, Ordering::SeqCst);
        switch_key(&r);
        answer(&r);
    };
    let retried = || {
        map_again(&r);
        r.engine.pass(AGAIN);
        answer(&r);
    };

    // A part that failed.
    no_map(&r, true);
    switch_to(1);
    answer(&r);
    assert_eq!(r.colors("A"), look);
    retried();
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
    r.engine.pass(Duration::from_secs(1));

    // No answer at all.
    switch_to(2);
    r.host.finish_labels(false);
    r.engine.pass(Duration::ZERO);
    retried();
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);
    r.engine.pass(Duration::from_secs(1));

    // The one more try fails too, then the board has no map: either way it is over, and a map that a window gets
    // later blinks nothing.
    for (number, passing) in [(0, true), (1, false)] {
        no_map(&r, passing);
        switch_to(number);
        answer(&r);
        if passing {
            r.engine.pass(AGAIN);
            answer(&r);
        }
        map_again(&r);
        asked(&r);
        r.engine.pass(EVERY);
        assert!(asked(&r).is_empty(), "no other try");
        show_a(&r, &r.client);
        answer(&r);
        assert_eq!(r.colors("A"), look, "{number}");
        let preview = Request::Unsubscribe(Topic::Preview);
        assert_eq!(r.req(preview), Response::Ok);
    }
}

#[test]
fn unplugging_ends_a_blink_though_the_board_is_back_before_its_sdk_knows() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    take_profile(&r, 1);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
    // The SDK lists the board still, and USB has it again.
    r.usb_event(r.usb_of("A", UsbEvent::Removed));
    r.devices();
    assert_eq!(r.colors("A"), look);
    r.engine.pass(Duration::from_millis(125));
    assert_eq!(r.colors("A"), look);
}

#[test]
fn with_no_window_only_the_maps_are_read() {
    let r = profile_rig();
    *r.host.profile_name.lock().unwrap() = "Work".into();
    let whole = || r.host.full_reads.load(Ordering::SeqCst);
    watch_profiles(&r);
    take_profile(&r, 1);
    assert_eq!(whole(), 0);

    // A window gets the rest.
    r.events();
    show_a(&r, &r.client);
    answer(&r);
    assert_eq!(whole(), 1);
    let named = r.events().into_iter().rev().find_map(|event| match event {
        Event::Labels { profile, .. } => Some(profile.map(|p| p.name)),
        _ => None,
    });
    assert_eq!(named, Some(Some("Work".into())));

    assert_eq!(r.req(Request::Unsubscribe(Topic::Preview)), Response::Ok);
    take_profile(&r, 2);
    assert_eq!(whole(), 1, "nor once it is gone");
}

#[test]
fn profile_keys_are_asked_for_only_while_a_board_can_blink() {
    let r = Rig::new(vec![
        board("A", "ansi", LayoutStatus::Exact),
        board("C", "ansi", LayoutStatus::Exact),
    ]);
    r.factory.tells_fn.store(true, Ordering::SeqCst);
    r.plug("A");
    let asks = || r.host.needs.lock().unwrap().every_profile;
    watch_profiles(&r);
    assert!(asks());
    r.plug("C");
    assert!(!asks(), "two of a model");
    r.unplug("C");
    assert!(asks());
    answer(&r);
    asked(&r);

    let device = Rig::id("A");
    let check = r.req(Request::StartLayoutCheck {
        device: device.clone(),
    });
    assert!(matches!(check, Response::LayoutCheck(_)), "{check:?}");
    assert!(!asks(), "a layout check");
    assert_eq!(r.req(Request::CancelLayoutCheck { device }), Response::Ok);
    assert!(asks());
    // A key let go meanwhile was not heard: the board is asked once it can be.
    answer(&r);
    assert_eq!(asked(&r), [false]);
}

#[test]
fn a_profile_key_of_a_board_that_cannot_blink_wakes_no_light() {
    let mut other = board("B", "ansi", LayoutStatus::Exact);
    other.pid = OTHER_PID;
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact), other]);
    r.factory.tells_fn.store(true, Ordering::SeqCst);
    r.plug("A");
    r.plug("B");
    let look = r.colors("B");
    set_settings(&r, |s| {
        s.profile_light = true;
        s.sleep = true;
        s.dim_after = 0;
        s.off_after = 1;
    });
    answer(&r);
    let device = Rig::id("A");
    let check = r.req(Request::StartLayoutCheck { device });
    assert!(matches!(check, Response::LayoutCheck(_)), "{check:?}");
    idle_for(&r, 1);
    settle(&r);
    assert!(dark(&r.colors("B")));

    // The one in the check, then the other one.
    switch_key(&r);
    idle_for(&r, 0);
    settle(&r);
    assert!(dark(&r.colors("B")));
    let board = (VID, OTHER_PID);
    r.engine.board_event(BoardEvent::Profile { board });
    idle_for(&r, 0);
    r.wait_for("the light", |r| r.colors("B") == look);
}

#[test]
fn of_profiles_taken_in_a_row_only_the_last_blinks() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    // The second key while the keys of the first one's profile are read.
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    answer(&r);
    r.host.profile.store(2, Ordering::SeqCst);
    switch_key(&r);
    for _ in 0..3 {
        assert_eq!(r.colors("A"), look, "not the key of the one left");
        answer(&r);
    }
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);
    // And one while a key still blinks takes its place.
    take_profile(&r, 1);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
}

#[test]
fn a_keyboard_gone_dark_wakes_to_show_its_new_profile() {
    let r = profile_rig();
    let look = r.colors("A");
    set_settings(&r, |s| {
        s.profile_light = true;
        s.sleep = true;
        s.dim_after = 0;
        s.off_after = 1;
    });
    answer(&r);
    idle_for(&r, 1);
    settle(&r);
    assert!(dark(&r.colors("A")));
    take_profile(&r, 1);
    // The fade back ends, a third of a second into the blink, and one phase later the key is white. The frames of a
    // fade go out as the engine's frame timer has room for them.
    idle_for(&r, 0);
    r.engine.pass(Duration::from_millis(125));
    r.wait_for("the light back, with the key white", |r| {
        let lit = r.colors("A");
        (lit[0], lit[1]) == (look[0], Rgb::WHITE)
    });
}

#[test]
fn turning_the_light_for_profiles_off_ends_a_blink_and_the_questions() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    take_profile(&r, 1);
    asked(&r);
    set_settings(&r, |_| {});
    assert_eq!(r.colors("A"), look);
    assert!(!r.host.needs.lock().unwrap().every_profile);
    switch_key(&r);
    r.engine.pass(EVERY);
    assert!(asked(&r).is_empty());
}

#[test]
fn the_light_switched_off_takes_every_blink_with_it_and_brings_none_back() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    // One under way ends.
    take_profile(&r, 1);
    switch_light(&r, false);
    assert!(!r.host.needs.lock().unwrap().every_profile);
    switch_light(&r, true);
    assert_eq!(r.colors("A"), look, "it ended");
    answer(&r);

    // One that waits for the maps of the new profile is given up.
    r.host.profile.store(2, Ordering::SeqCst);
    switch_key(&r);
    answer(&r);
    switch_light(&r, false);
    asked(&r);
    // Nothing is asked in the dark, and a key that switches the profile is nobody's.
    r.host.profile.store(0, Ordering::SeqCst);
    switch_key(&r);
    r.engine.pass(EVERY);
    answer(&r);
    assert!(asked(&r).is_empty());
    assert!(dark(&r.colors("A")));
    switch_light(&r, true);
    answer(&r);
    answer(&r);
    assert_eq!(r.colors("A"), look, "nothing old");

    // The next change blinks as ever.
    take_profile(&r, 1);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
}

#[test]
fn a_window_that_hears_a_profile_key_in_the_dark_starts_no_blink() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    show_a(&r, &r.client);
    answer(&r);
    switch_light(&r, false);
    take_profile(&r, 1);
    switch_light(&r, true);
    assert_eq!(r.colors("A"), look);
    take_profile(&r, 2);
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);
}

#[test]
fn a_newer_key_takes_back_the_blink_the_one_before_left_waiting() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    // The maps of the second profile are on their way as the third one's key is let go, and the board says at first
    // that it is on the second still.
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    answer(&r);
    switch_key(&r);
    answer(&r);
    answer(&r);
    assert_eq!(r.colors("A"), look, "not the key of the one before");
    r.host.profile.store(2, Ordering::SeqCst);
    r.engine.pass(AGAIN);
    answer(&r);
    answer(&r);
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);
    r.engine.pass(Duration::from_secs(1));

    // The next key leads nowhere, as the board was on it.
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    answer(&r);
    switch_key(&r);
    for _ in 0..=TRIES {
        answer(&r);
        answer(&r);
        assert_eq!(r.colors("A"), look);
        r.engine.pass(AGAIN);
    }

    // Nor does the number on its way tell where the newer key leads.
    r.host.profile.store(0, Ordering::SeqCst);
    switch_key(&r);
    switch_key(&r);
    answer(&r);
    answer(&r);
    assert_eq!(r.colors("A"), look, "asked before the newer key");
    r.host.profile.store(2, Ordering::SeqCst);
    r.engine.pass(AGAIN);
    answer(&r);
    answer(&r);
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);

    r.engine.pass(Duration::from_secs(1));

    // Nor does a read of the maps on its way, as a window that comes has them read.
    take_profile(&r, 0);
    r.engine.pass(Duration::from_secs(1));
    r.host.profile.store(1, Ordering::SeqCst);
    show_a(&r, &r.client);
    switch_key(&r);
    answer(&r);
    answer(&r);
    assert_eq!(r.colors("A"), look, "read before the newer key");
    r.host.profile.store(2, Ordering::SeqCst);
    r.engine.pass(AGAIN);
    answer(&r);
    answer(&r);
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);
}
#[test]
fn a_question_that_cannot_be_sent_is_tried_once_more_as_one_without_an_answer() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    let unsent = |on| r.host.labels_unsent.store(on, Ordering::SeqCst);
    // The maps of the new profile cannot be asked for, this time.
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    unsent(true);
    answer(&r);
    unsent(false);
    r.engine.pass(AGAIN);
    answer(&r);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
    r.engine.pass(Duration::from_secs(1));

    // Nor at the one more try: a window that reads the map soon after blinks nothing.
    r.host.profile.store(2, Ordering::SeqCst);
    switch_key(&r);
    unsent(true);
    answer(&r);
    r.engine.pass(AGAIN);
    unsent(false);
    show_a(&r, &r.client);
    answer(&r);
    assert_eq!(r.colors("A"), look);
}

#[test]
fn a_window_that_closes_takes_its_read_and_its_poll_with_it() {
    let r = profile_rig();
    let close = || assert_eq!(r.req(Request::Unsubscribe(Topic::Preview)), Response::Ok);
    let off = || {
        let asked = r.host.labels_off.lock().unwrap();
        asked
            .iter()
            .map(|off| off.load(Ordering::SeqCst))
            .collect::<Vec<_>>()
    };
    // Before the board has said what it is on, which a key needs to be seen to lead elsewhere.
    set_settings(&r, |s| s.profile_light = true);
    show_a(&r, &r.client);
    asked(&r);
    close();
    assert_eq!(off(), [true, true, false]);
    assert_eq!(asked(&r), [true]);
    assert_eq!(
        r.host.full_reads.load(Ordering::SeqCst),
        1,
        "the maps alone"
    );
    answer(&r);
    take_profile(&r, 1);
    assert_eq!(blinking(&r), [(1, Rgb::BLACK)]);
    r.engine.pass(Duration::from_secs(1));

    // With that known, nothing is asked again, then or later.
    show_a(&r, &r.client);
    asked(&r);
    close();
    assert_eq!(off().last(), Some(&true));
    r.engine.pass(EVERY);
    assert!(asked(&r).is_empty());

    // As a blink waits for the maps of the new profile: they are asked for again.
    show_a(&r, &r.client);
    answer(&r);
    r.host.profile.store(2, Ordering::SeqCst);
    switch_key(&r);
    answer(&r);
    asked(&r);
    let whole = r.host.full_reads.load(Ordering::SeqCst);
    close();
    assert_eq!(asked(&r), [true]);
    assert_eq!(r.host.full_reads.load(Ordering::SeqCst), whole);
    answer(&r);
    assert_eq!(blinking(&r), [(2, Rgb::BLACK)]);
}

#[test]
fn a_blink_that_would_come_long_after_its_key_is_dropped() {
    let r = profile_rig();
    let look = r.colors("A");
    watch_profiles(&r);
    r.host.profile.store(1, Ordering::SeqCst);
    switch_key(&r);
    // The board is slow to answer.
    r.engine.pass(Duration::from_secs(3));
    answer(&r);
    answer(&r);
    assert_eq!(r.colors("A"), look);
}
