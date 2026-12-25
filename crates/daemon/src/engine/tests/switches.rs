//! Switch colour correction on the output: gains reach the board and nothing else, `SetSwitch` saves and applies,
//! and the device list carries the setting.

use led_core::{Settings, switches::SwitchSetting};

use super::*;

const WHITE200: Rgb = Rgb::new(200, 200, 200);
/// `DEFAULT_COLOR` through `jade`'s gains.
const DEFAULT_THROUGH_JADE: Rgb = Rgb::new(96, 91, 63);

fn jade() -> SwitchSetting {
    SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", [1.0, 0.5, 0.25])
}

/// `jade` with keys on gains of their own. The only place the tests build per-key entries.
fn jade_with_keys(entries: impl IntoIterator<Item = (KeyId, [f32; 3])>) -> SwitchSetting {
    let mut setting = jade();
    setting.keys.extend(entries.into_iter().map(|(key, gains)| {
        (
            key,
            led_core::switches::KeySwitch::new("tikken/other", "Other", gains),
        )
    }));
    setting
}

fn set_switch(r: &Rig, key: &str, switch: Option<SwitchSetting>) -> Response {
    r.req(Request::SetSwitch {
        device: Rig::id(key),
        switch,
    })
}

fn paint(r: &Rig, color: Rgb) {
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color
        }),
        Response::Ok
    );
}

fn set_brightness(r: &Rig, brightness: f32) {
    let settings = Settings {
        brightness,
        ..Settings::default()
    };
    assert_eq!(r.req(Request::SetSettings(settings)), Response::Ok);
}

fn one_board() -> Rig {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r
}

#[test]
fn a_neutral_correction_writes_the_frames_it_always_did() {
    let run = |switch: Option<SwitchSetting>| {
        let r = one_board();
        if let Some(switch) = switch {
            assert_eq!(set_switch(&r, "A", Some(switch)), Response::Ok);
        }
        set_brightness(&r, 0.5);
        paint(&r, Rgb::new(200, 100, 37));
        paint(&r, Rgb::new(255, 1, 0));
        r.fake.writes_to("A")
    };
    let plain = run(None);
    let neutral = run(Some(SwitchSetting::new("yours/flat", "Flat", [1.0; 3])));
    assert_eq!(plain, neutral, "same writes, same still flags");
    // Brightness alone: `(v * 0.5).round()`.
    assert_eq!(
        plain[plain.len() - 2].colors,
        vec![Rgb::new(100, 50, 19); 4]
    );
    assert_eq!(plain[plain.len() - 1].colors, vec![Rgb::new(128, 1, 0); 4]);
}

#[test]
fn gains_scale_the_board_but_not_the_preview() {
    let r = one_board();
    paint(&r, WHITE200);
    assert_eq!(r.req(Request::Subscribe(Topic::Preview)), Response::Ok);
    let previews = |r: &Rig| -> Vec<Vec<Rgb>> {
        r.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Preview { frame, .. } => Some(frame.to_vec()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(previews(&r), [vec![WHITE200; 4]]);

    assert_eq!(set_switch(&r, "A", Some(jade())), Response::Ok);
    assert_eq!(r.colors("A"), vec![Rgb::new(200, 100, 50); 4]);
    // `GetFrame` is the profile as drawn, what the GUI paints from: the board's colours would be corrected twice.
    let get_frame = || {
        r.req(Request::GetFrame {
            device: Rig::id("A"),
        })
    };
    assert_eq!(get_frame(), Response::Frame(frame_of(&[WHITE200; 4])));

    // Brightness multiplies with the gains and the correction stays when it changes back.
    set_brightness(&r, 0.5);
    assert_eq!(r.colors("A"), vec![Rgb::new(100, 50, 25); 4]);
    assert_eq!(
        get_frame(),
        Response::Frame(frame_of(&[WHITE200; 4])),
        "brightness stays out of it too"
    );
    set_brightness(&r, 1.0);
    assert_eq!(r.colors("A"), vec![Rgb::new(200, 100, 50); 4]);

    let after = previews(&r);
    assert!(
        after.iter().all(|f| *f == vec![WHITE200; 4]),
        "the preview is the profile as drawn: {after:?}"
    );
}

#[test]
fn a_new_frame_is_corrected_too_and_clearing_the_switch_restores_the_colors() {
    let r = one_board();
    set_switch(&r, "A", Some(jade()));
    paint(&r, GREEN);
    assert_eq!(r.colors("A"), vec![Rgb::new(0, 128, 0); 4]);
    paint(&r, BLUE);
    assert_eq!(r.colors("A"), vec![Rgb::new(0, 0, 64); 4]);

    assert_eq!(set_switch(&r, "A", None), Response::Ok);
    assert_eq!(r.colors("A"), vec![BLUE; 4]);
    assert!(remembered(&r).switches.is_empty());
}

#[test]
fn a_per_key_entry_replaces_the_base_gains_for_its_key_only() {
    let r = one_board();
    paint(&r, WHITE200);
    // ansi: KeyA, KeyZ, Enter, Space
    set_switch(
        &r,
        "A",
        Some(jade_with_keys([(KeyId::KeyZ, [0.25, 1.0, 1.0])])),
    );
    let base = Rgb::new(200, 100, 50);
    assert_eq!(r.colors("A"), [base, Rgb::new(50, 200, 200), base, base]);
}

#[test]
fn a_layout_change_moves_the_per_key_entries_with_their_keys() {
    let r = one_board();
    paint(&r, WHITE200);
    // Space is the 4th key of ansi and the 5th of iso.
    set_switch(&r, "A", Some(jade_with_keys([(KeyId::Space, [1.0; 3])])));
    assert_eq!(r.colors("A")[3], WHITE200);
    assert_eq!(
        r.req(Request::SetLayoutOverride {
            device: Rig::id("A"),
            layout_id: Some("iso".into())
        }),
        Response::Ok
    );
    let write = r.fake.last_write("A").unwrap();
    assert_eq!(write.layout, "iso");
    let base = Rgb::new(200, 100, 50);
    assert_eq!(write.colors, [base, base, base, base, WHITE200]);
}

#[test]
fn the_switch_is_saved_listed_and_still_there_after_a_restart() {
    let r = one_board();
    r.subscribe();
    r.events();
    assert_eq!(r.device("A").switch, None);
    assert_eq!(set_switch(&r, "A", Some(jade())), Response::Ok);

    assert_eq!(r.device("A").switch.as_deref(), Some(&jade()));
    let heard: Vec<_> = r
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::DeviceChanged(entry) => Some(entry.switch.as_deref().cloned()),
            _ => None,
        })
        .collect();
    assert_eq!(heard, [Some(jade())], "subscribers hear of the change");
    assert_eq!(remembered(&r).switch_of(&key_a()), Some(&jade()));
    assert_eq!(r.colors("A"), vec![DEFAULT_THROUGH_JADE; 4]);

    let r = r.restart();
    r.plug("A");
    assert_eq!(r.device("A").switch.as_deref(), Some(&jade()));
    assert_eq!(
        r.colors("A"),
        vec![DEFAULT_THROUGH_JADE; 4],
        "the first frame after the restart is already corrected"
    );
}

#[test]
fn a_switch_set_while_the_board_is_unplugged_applies_when_it_comes_back() {
    let r = one_board();
    paint(&r, WHITE200);
    r.unplug("A");
    let writes = r.fake.writes_to("A").len();

    assert_eq!(set_switch(&r, "A", Some(jade())), Response::Ok);
    assert_eq!(r.device("A").switch.as_deref(), Some(&jade()));
    assert_eq!(r.device("A").status, DeviceStatus::Disconnected);
    assert_eq!(r.fake.writes_to("A").len(), writes, "nothing to write to");
    assert_eq!(remembered(&r).switch_of(&key_a()), Some(&jade()));

    r.plug("A");
    assert_eq!(r.colors("A"), vec![Rgb::new(200, 100, 50); 4]);
}

#[test]
fn a_bad_switch_or_device_is_refused_and_nothing_is_saved() {
    let r = one_board();
    for gains in [[0.9, 0.5, 0.5], [1.0, 0.1, 1.0], [1.0, f32::NAN, 1.0]] {
        let bad = SwitchSetting::new("gateron/x", "X", gains);
        assert!(
            matches!(set_switch(&r, "A", Some(bad)), Response::Error(_)),
            "{gains:?}"
        );
    }
    let bad_id = SwitchSetting::new("no id", "X", [1.0; 3]);
    assert!(matches!(
        set_switch(&r, "A", Some(bad_id)),
        Response::Error(_)
    ));
    let too_many = jade_with_keys((0..=1024u16).map(|i| (KeyId::Grid(i), [1.0; 3])));
    assert!(matches!(
        set_switch(&r, "A", Some(too_many)),
        Response::Error(_)
    ));
    assert!(matches!(
        set_switch(&r, "ghost", Some(jade())),
        Response::Error(m) if m.contains("no such device")
    ));
    assert_eq!(r.device("A").switch, None);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
    assert!(!r.devices_file().exists());
}

/// The GUI takes an `Error` for a refusal and ends the "Undo" of the change, so a change that holds is never one.
#[test]
fn a_switch_that_holds_is_not_answered_as_refused_when_it_cannot_be_saved() {
    let r = one_board();
    // A folder where the file goes: it cannot be written.
    std::fs::create_dir_all(r.devices_file()).unwrap();
    let reply = set_switch(&r, "A", Some(jade()));
    assert!(
        matches!(&reply, Response::Applied(m) if m.contains("not saved")),
        "{reply:?}"
    );
    assert_eq!(r.device("A").switch.as_deref(), Some(&jade()));
}

#[test]
fn a_switch_that_holds_is_not_answered_as_refused_when_the_board_does_not_take_it() {
    let r = one_board();
    r.fake.state().write_error = Some("hid timeout".into());
    let reply = set_switch(&r, "A", Some(jade()));
    assert!(
        matches!(&reply, Response::Applied(m) if m.contains("hid timeout")),
        "{reply:?}"
    );
    assert_eq!(r.device("A").switch.as_deref(), Some(&jade()));
    assert_eq!(remembered(&r).switch_of(&key_a()), Some(&jade()));
}

#[test]
fn a_switch_does_not_disturb_the_remembered_layout() {
    let r = one_board();
    r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: Some("iso".into()),
    });
    set_switch(&r, "A", Some(jade()));
    r.req(Request::SetLayoutOverride {
        device: Rig::id("A"),
        layout_id: None,
    });
    let file = remembered(&r);
    assert!(file.devices.is_empty(), "the layout was forgotten");
    assert_eq!(
        file.switch_of(&key_a()),
        Some(&jade()),
        "the switch was not"
    );
}
