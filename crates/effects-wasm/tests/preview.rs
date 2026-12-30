//! The shim renders exactly what the `effects` crate renders, and the frames stay the same
//! (golden files). `UPDATE_GOLDEN=1 cargo test -p effects-wasm` rewrites the golden files; check
//! the diff before you commit it.

use std::{fs, path::PathBuf, time::Duration};

use effects::{Compositor, KeyGrid, scale_brightness};
use effects_wasm::{Preview, parse_layout, parse_preset};
use led_core::{KeyDef, KeyEvent, KeyId, KeyState, Layout};

const LAYOUT: &str = "two-he-iso";
const PRESS_MS: u64 = 500;
const FRAME_MS: u64 = 1100;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn layout_text(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../provider-wooting/layouts/wooting")
        .join(format!("{name}.json"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn preset_text(name: &str) -> String {
    fs::read_to_string(fixtures().join(format!("{name}.json"))).unwrap()
}

fn hex(rgb: &[u8]) -> String {
    rgb.iter().map(|b| format!("{b:02x}")).collect()
}

/// Index of the key whose centre is nearest the layout's centre (the first on a tie): the key
/// the golden frames press for a reactive preset, as the preset index's CI does.
fn centre_key(layout: &Layout) -> usize {
    let [w, h] = layout.size;
    let dist = |k: &KeyDef| {
        let [x, y, kw, kh] = k.rect;
        (x + kw / 2.0 - w / 2.0).powi(2) + (y + kh / 2.0 - h / 2.0).powi(2)
    };
    let mut best = (0, f32::INFINITY);
    for (i, k) in layout.keys.iter().enumerate() {
        let d = dist(k);
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}

/// One render at the press time, the press of the centre key when a layer listens, one render at
/// the frame time.
fn shim_frame(preset: &str, layout: &str) -> (Option<usize>, Vec<u8>) {
    let mut preview = Preview::new(preset, layout).unwrap();
    preview.render(PRESS_MS as f64);
    let press = preview
        .needs_input()
        .then(|| centre_key(&parse_layout(layout).unwrap()));
    if let Some(index) = press {
        preview.press(index, true);
    }
    (press, preview.render(FRAME_MS as f64).to_vec())
}

/// The same frame straight from the compositor, as the app's engine calls it.
fn direct_frame(preset: &str, layout: &Layout, press: Option<usize>) -> Vec<u8> {
    let profile = parse_preset(preset).unwrap();
    let grid = KeyGrid::from_layout(layout);
    let mut compositor = Compositor::new(&profile.layers);
    let at = Duration::from_millis;
    compositor.render(&grid.ctx(at(PRESS_MS), Duration::ZERO, &[]));
    let events: Vec<KeyEvent> = press
        .map(|i| KeyEvent {
            key: layout.keys[i].id,
            state: KeyState::Down,
            t: at(PRESS_MS),
        })
        .into_iter()
        .collect();
    let (mut frame, _) =
        compositor.render(&grid.ctx(at(FRAME_MS), at(FRAME_MS - PRESS_MS), &events));
    scale_brightness(&mut frame, profile.brightness);
    frame.iter().flat_map(|c| [c.r, c.g, c.b]).collect()
}

fn golden(name: &str) {
    let (preset, layout_json) = (preset_text(name), layout_text(LAYOUT));
    let layout = Layout::from_json(&layout_json).unwrap();
    let (press, shim) = shim_frame(&preset, &layout_json);
    assert_eq!(shim.len(), layout.keys.len() * 3);
    assert_eq!(
        shim,
        direct_frame(&preset, &layout, press),
        "{name}: shim differs from Compositor"
    );

    let text = format!(
        "press {}\n{}\n",
        press.map_or("none".to_string(), |i| i.to_string()),
        hex(&shim)
    );
    let path = fixtures().join(format!("golden/{name}.{LAYOUT}.txt"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &text).unwrap();
    }
    let expected = fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{} missing: run with UPDATE_GOLDEN=1", path.display()));
    assert_eq!(
        text,
        expected.replace("\r\n", "\n"),
        "{name}: frame changed"
    );
}

#[test]
fn aurora_matches_compositor_and_golden() {
    golden("aurora");
}

#[test]
fn reactive_ember_ripple_matches_compositor_and_golden() {
    let preset = preset_text("ember-ripple");
    let mut quiet = Preview::new(&preset, &layout_text(LAYOUT)).unwrap();
    assert!(quiet.needs_input());
    let idle = quiet.render(FRAME_MS as f64).to_vec();
    assert!(idle.iter().all(|b| *b == 0), "no press, no ring");
    golden("ember-ripple");
    let (press, frame) = shim_frame(&preset, &layout_text(LAYOUT));
    assert!(
        press.is_some() && frame.iter().any(|b| *b != 0),
        "the press lights keys"
    );
}

#[test]
fn paint_wave_and_a_masked_ripple_match_compositor_and_golden() {
    // Paint names NumpadEnter, which this 60 % layout lacks: it is ignored, not an error.
    golden("compose");
    let layout = layout_text("60he-ansi");
    let preset = preset_text("compose");
    let (press, frame) = shim_frame(&preset, &layout);
    assert_eq!(
        frame,
        direct_frame(&preset, &Layout::from_json(&layout).unwrap(), press)
    );
}

#[test]
fn a_press_is_handed_over_once() {
    let (preset, layout) = (preset_text("ember-ripple"), layout_text(LAYOUT));
    let mut a = Preview::new(&preset, &layout).unwrap();
    a.render(500.0);
    a.press(0, true);
    let first = a.render(600.0).to_vec();
    assert!(first.iter().any(|b| *b != 0));
    // Rendering again at the same time with no new press must not add a second ring.
    assert_eq!(a.render(600.0), first.as_slice());
}

/// A page's clock can go back (a reload of its animation, a test harness); a press must not hang in the future.
#[test]
fn a_press_fades_although_the_clock_goes_back() {
    let mut p = Preview::new(&preset_text("ember-ripple"), &layout_text(LAYOUT)).unwrap();
    p.render(10_000.0);
    p.press(0, true);
    assert!(p.render(10_050.0).iter().any(|b| *b != 0));
    p.press(0, false);
    p.render(500.0);
    assert!(
        p.render(5_500.0).iter().all(|b| *b == 0),
        "still lit 5 s on"
    );
}

#[test]
fn a_press_on_one_space_bar_segment_lights_all_four() {
    let layout_json = layout_text("60he-plus-ansi");
    let layout = Layout::from_json(&layout_json).unwrap();
    let slots: Vec<usize> = [1, 2, 4, 5]
        .map(|n| layout.index_of(KeyId::SpaceLed(n)).unwrap())
        .to_vec();
    let mut p = Preview::new(&preset_text("ember-ripple"), &layout_json).unwrap();
    p.render(500.0);
    p.press(slots[2], true); // Space.4
    let frame = p.render(520.0).to_vec();
    let px = |i: usize| &frame[i * 3..i * 3 + 3];
    assert!(px(slots[0]).iter().any(|b| *b != 0), "Space.1 is lit");
    assert!(slots.iter().all(|&i| px(i) == px(slots[0])), "all 4 alike");
}
/// Looks saved when the bar had five slots, on a 60HE+ with four.
#[test]
fn a_look_from_a_bar_of_five_loads_on_a_bar_of_four() {
    let layout_json = layout_text("60he-plus-ansi");
    let layout = Layout::from_json(&layout_json).unwrap();
    let bar = |keys: &str| {
        let look = format!(
            r##"{{"schema":2,"kind":"profile","name":"x","brightness":1,
                "layers":[{{"effect":{{"type":"paint","keys":{{{keys}}}}}}}]}}"##
        );
        let mut p = Preview::new(&look, &layout_json).unwrap();
        let frame = p.render(500.0).to_vec();
        [1, 2, 4, 5].map(|n| color_of(&frame, &layout, KeyId::SpaceLed(n)).unwrap())
    };
    let (red, green, black) = ([255, 0, 0], [0, 255, 0], [0, 0, 0]);
    assert_eq!(bar(r##""Space":"#ff0000""##), [red; 4]);
    let five = r##""Space.1":"#ff0000","Space.2":"#ff0000","Space.3":"#0000ff",
                  "Space.4":"#00ff00","Space.5":"#00ff00""##;
    assert_eq!(bar(five), [red, red, green, green]);
    // The light this board lacks: nothing lights and nothing fails.
    assert_eq!(bar(r##""Space.3":"#ff0000""##), [black; 4]);
}

#[test]
fn bad_input_is_an_error_or_ignored_never_a_panic() {
    let layout = layout_text(LAYOUT);
    assert!(parse_preset("{").is_err());
    assert!(parse_preset(r#"{"schema":2,"name":"x","brightness":3,"layers":[]}"#).is_err());
    assert!(parse_preset(r#"{"schema":9,"name":"x","brightness":1,"layers":[]}"#).is_err());
    assert!(Preview::new(&preset_text("aurora"), "{}").is_err());
    assert!(Preview::new("nope", &layout).is_err());

    let mut p = Preview::new(&preset_text("aurora"), &layout).unwrap();
    p.press(10_000, true);
    for t in [f64::NAN, f64::INFINITY, -5.0, 0.0] {
        assert_eq!(p.render(t).len(), p.key_count() * 3);
    }
}

/// A time too large for a `Duration` used to panic, which in the wasm module leaves it unusable.
#[test]
fn a_huge_time_never_panics_for_any_effect() {
    let layout = layout_text(LAYOUT);
    for name in ["aurora", "compose", "ember-ripple"] {
        let mut p = Preview::new(&preset_text(name), &layout).unwrap();
        p.render(500.0);
        p.press(3, true);
        for t in [1e12, 1e300, f64::MAX] {
            assert_eq!(p.render(t).len(), p.key_count() * 3, "{name} at {t}");
        }
        p.press(3, false);
        assert_eq!(p.render(f64::MAX).len(), p.key_count() * 3);
    }
}

#[test]
fn every_shipped_layout_loads_and_renders() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../provider-wooting/layouts/wooting");
    let mut seen = 0;
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        let mut p = Preview::new(&preset_text("compose"), &text)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(p.render(1000.0).len(), p.key_count() * 3);
        seen += 1;
    }
    assert!(seen >= 25);
}

fn generic_layout_text(board: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../site/layouts/generic")
        .join(format!("{board}.json"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The colour of key `id` in a frame of `layout`; `None` when the layout lacks it.
fn color_of(frame: &[u8], layout: &Layout, id: KeyId) -> Option<[u8; 3]> {
    let i = layout.keys.iter().position(|k| k.id == id)?;
    Some([frame[i * 3], frame[i * 3 + 1], frame[i * 3 + 2]])
}

const SPLIT_PAINT: &str = r##"{"schema":2,"kind":"profile","name":"x","brightness":1,
  "layout":{"id":"wooting/60he-v2-ansi-split","name":"x"},
  "layers":[{"effect":{"type":"paint","keys":{"SpaceLeft":"#ff0000","SpaceRight":"#00ff00","Fn":"#0000ff","KeyW":"#ffffff"}}}]}"##;

#[test]
fn a_split_space_and_fn_light_the_keys_in_their_spot_on_a_generic_board() {
    let source = layout_text("60he-v2-ansi-split");
    let target_text = generic_layout_text("ansi-full");
    let target = Layout::from_json(&target_text).unwrap();

    // Without the source board only the keys the board has by name light.
    let mut plain = Preview::new(SPLIT_PAINT, &target_text).unwrap();
    let frame = plain.render(FRAME_MS as f64).to_vec();
    assert_eq!(color_of(&frame, &target, KeyId::Space), Some([0, 0, 0]));
    assert_eq!(
        color_of(&frame, &target, KeyId::KeyW),
        Some([255, 255, 255])
    );

    // With it, Space takes the colour of the half under its middle and Fn, the last key of its row, lands on right Ctrl.
    let mut fitted = Preview::new_fitted(SPLIT_PAINT, &target_text, Some(&source)).unwrap();
    let frame = fitted.render(FRAME_MS as f64).to_vec();
    let space = color_of(&frame, &target, KeyId::Space).unwrap();
    assert_ne!(space, [0, 0, 0], "Space lights: {space:?}");
    assert_eq!(
        color_of(&frame, &target, KeyId::KeyW),
        Some([255, 255, 255])
    );
    let fn_spot = color_of(&frame, &target, KeyId::ControlRight).unwrap();
    assert_eq!(fn_spot, [0, 0, 255], "the Fn key's spot");
}

/// A preset made on a split space bar, shown on a board whose bar is several slots (`Space.n`): every slot
/// takes the colour of the nearest half, so the whole bar lights (`docs/SPACE-LEDS.md`).
#[test]
fn a_split_space_lights_all_four_slots_of_a_60_percent_board() {
    let source = layout_text("60he-v2-ansi-split");
    let target_text = layout_text("60he-ansi");
    let target = Layout::from_json(&target_text).unwrap();
    let mut fitted = Preview::new_fitted(SPLIT_PAINT, &target_text, Some(&source)).unwrap();
    let frame = fitted.render(FRAME_MS as f64).to_vec();
    let slots: Vec<[u8; 3]> = [1, 2, 4, 5]
        .map(|n| color_of(&frame, &target, KeyId::SpaceLed(n)).unwrap())
        .to_vec();
    assert!(
        slots.iter().all(|c| *c != [0, 0, 0]),
        "every slot lights: {slots:?}"
    );
    assert_eq!(slots[0], [255, 0, 0], "the left end takes the left half");
    assert_eq!(slots[3], [0, 255, 0], "the right end takes the right half");
}

#[test]
fn a_source_board_without_painted_keys_changes_nothing() {
    let source = layout_text("60he-v2-ansi-split");
    let target = generic_layout_text("ansi-full");
    let preset = preset_text("aurora");
    let mut a = Preview::new(&preset, &target).unwrap();
    let mut b = Preview::new_fitted(&preset, &target, Some(&source)).unwrap();
    assert_eq!(a.render(900.0), b.render(900.0));
    assert!(Preview::new_fitted(&preset, &target, Some("{}")).is_err());
}
