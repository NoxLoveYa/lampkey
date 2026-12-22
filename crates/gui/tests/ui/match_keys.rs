//! Choose keys: where the painted keys of a preset go on a keyboard that lacks them.

use std::collections::BTreeSet;

use crate::{
    presets::samples::{STUDIO, board, go_to, on_board, open},
    support::{
        HEIGHT, WIDTH, click,
        daemon::{Ctx, devices, paint_keys},
        press_key, resize, settle, shell, shot, shot_both,
    },
};
use gui::{MainWindow, MatchUi, Screen, app::LookState, client::Incoming};
use led_core::{
    EffectSpec, KeyId, Layer, Rgb,
    device::Event,
    ipc::Request,
    preset::{LayoutRef, Meta, Preset},
};
use slint::{
    ComponentHandle, Model as _, SharedString,
    platform::{Key, WindowEvent},
};

/// A key held down: the first press, then the repeats the platform sends.
fn hold_key(window: &MainWindow, key: Key, repeats: usize) {
    let text = SharedString::from(key);
    let send = |event| window.window().dispatch_event(event);
    send(WindowEvent::KeyPressed { text: text.clone() });
    for _ in 0..repeats {
        send(WindowEvent::KeyPressRepeated { text: text.clone() });
    }
    send(WindowEvent::KeyReleased { text });
    settle();
}

fn painted(name: &str, on: &str, keys: &[KeyId]) -> String {
    let color = Rgb::new(255, 120, 40);
    let layer = Layer::new(EffectSpec::Paint {
        keys: keys.iter().map(|&k| (k, color)).collect(),
    });
    let layout = LayoutRef {
        id: format!("wooting/{on}"),
        name: None,
    };
    let preset = Preset::from_layer(&layer, name, Meta::default(), Some(layout));
    preset.to_json().unwrap()
}

/// "Synthwave grid": 48 painted keys of the full-size ISO board.
fn synthwave() -> String {
    use KeyId::*;
    let keys = [
        F1,
        F2,
        F3,
        F4,
        F5,
        F6,
        F7,
        F8,
        F9,
        F10,
        F11,
        F12,
        PrintScreen,
        ScrollLock,
        Pause,
        Insert,
        Home,
        PageUp,
        Delete,
        End,
        PageDown,
        ArrowUp,
        ArrowLeft,
        ArrowDown,
        ArrowRight,
        NumLock,
        NumpadDivide,
        NumpadMultiply,
        NumpadSubtract,
        Numpad7,
        Numpad8,
        Numpad9,
        NumpadAdd,
        Numpad4,
        Numpad5,
        Numpad6,
        Numpad1,
        Numpad2,
        Numpad3,
        NumpadEnter,
        Numpad0,
        NumpadDecimal,
        Backquote,
        IntlBackslash,
        KeyW,
        KeyA,
        KeyS,
        KeyD,
    ];
    painted("Synthwave grid", "two-he-iso", &keys)
}

/// "Tactical": 13 painted keys of the 60 % board.
fn tactical() -> String {
    use KeyId::*;
    let keys = [
        Escape,
        Digit1,
        Digit2,
        Digit3,
        Digit4,
        Digit5,
        KeyW,
        KeyA,
        KeyS,
        KeyD,
        ShiftLeft,
        ControlLeft,
        Space,
    ];
    painted("Tactical", "60he-ansi", &keys)
}

/// The screen with the preset `json` open, on the keyboard `on`.
fn choose(on: &str, json: &str) -> Ctx {
    let c = on_board(on, &[("it.json", json)]);
    open(&c, "yours/it.json");
    go_to(&c, Screen::Match);
    assert_eq!(shell(&c.window).get_screen(), Screen::Match);
    settle();
    c
}

fn ui(c: &Ctx) -> MatchUi<'_> {
    c.window.global::<MatchUi>()
}

fn chips(c: &Ctx) -> Vec<(String, String)> {
    let chips = ui(c).get_chips();
    chips
        .iter()
        .map(|k| (k.label.to_string(), k.note.to_string()))
        .collect()
}

fn note(c: &Ctx, label: &str) -> String {
    let chip = chips(c).into_iter().find(|(l, _)| l == label);
    chip.unwrap_or_else(|| panic!("no chip {label}: {:?}", chips(c)))
        .1
}

fn chosen(c: &Ctx) -> Option<String> {
    let chip = ui(c).get_chips().iter().find(|k| k.chosen);
    chip.map(|k| k.label.to_string())
}

fn pick(c: &Ctx, label: &str) {
    let at = chips(c).iter().position(|(l, _)| l == label).expect(label);
    ui(c).invoke_chip_picked(at as i32);
    settle();
}

fn left_out(c: &Ctx) -> usize {
    chips(c).iter().filter(|(_, n)| n == "left out").count()
}

/// The middle of the keys 5 and 6 on the stage of a 60 % board in a window of 1100 by 700.
const FIVE: (f32, f32) = (430.0, 193.0);
const SIX: (f32, f32) = (490.0, 193.0);

#[test]
fn a_key_is_chosen_and_placed_with_the_mouse() {
    let c = choose("60he-plus-ansi", STUDIO.1);
    let m = ui(&c);
    assert_eq!(m.get_title(), "Choose keys for Studio keys");
    assert_eq!(
        m.get_sub(),
        "Made on a Wooting Two HE. 13 painted keys are not on your 60HE+."
    );
    assert_eq!(m.get_heading(), "13 keys without a place");
    let names: Vec<String> = chips(&c).into_iter().map(|(l, _)| l).collect();
    let wanted = [
        "F1", "F2", "F3", "F4", "F5", "F6", "Home", "Del", "End", "Up", "Left", "Down", "Right",
    ];
    assert_eq!(names, wanted);
    assert_eq!(chosen(&c).as_deref(), Some("F1"), "the first is chosen");
    assert_eq!(m.get_hint(), "Click a key above to put F1 there.");
    shot_both("match-start", &c.window);

    pick(&c, "F5");
    click(&c.window, FIVE);
    settle();
    assert_eq!(note(&c, "F5"), "on 5");
    assert_eq!(
        chosen(&c).as_deref(),
        Some("F6"),
        "the next without a place"
    );
    assert_eq!(m.get_heading(), "12 keys without a place");
    shot_both("match-some", &c.window);

    // Another place moves it; the place it has takes it away.
    pick(&c, "F5");
    click(&c.window, SIX);
    assert_eq!(note(&c, "F5"), "on 6");
    pick(&c, "F5");
    click(&c.window, SIX);
    assert_eq!(note(&c, "F5"), "");

    // Leave one out, take it back, leave out the rest, start over.
    assert_eq!(m.get_leave(), "Leave out F5");
    m.invoke_leave_chosen();
    assert_eq!(note(&c, "F5"), "left out");
    assert_eq!(chosen(&c).as_deref(), Some("F6"));
    pick(&c, "F5");
    assert_eq!(m.get_leave(), "Take F5 back");
    m.invoke_leave_chosen();
    assert_eq!(note(&c, "F5"), "");
    m.invoke_leave_rest();
    assert_eq!(left_out(&c), 13);
    assert_eq!(m.get_heading(), "Every key has a place");
    assert!(!m.get_can_leave_rest() && !m.get_can_place() && m.get_can_reset());
    m.invoke_start_over();
    assert_eq!((left_out(&c), chosen(&c).as_deref()), (0, Some("F1")));
    assert!(!m.get_can_reset());

    // "Place them for me", and Use: what has a place is on the keyboard, the rest is left out.
    assert!(m.get_can_place());
    m.invoke_place_all();
    settle();
    // On the board it was made for F1 lies over the 2.
    assert_eq!(note(&c, "F1"), "on 2");
    shot_both("match-placed", &c.window);
    let placed = chips(&c).into_iter().filter(|(_, n)| n.starts_with("on "));
    let placed = placed.count();
    assert!(m.get_can_use());
    m.invoke_use();
    let log = c.pump();
    let sent = |r: &Request| matches!(r, Request::SetActiveProfile { .. });
    assert!(log.iter().any(sent), "{log:?}");
    assert_eq!(shell(&c.window).get_screen(), Screen::Lighting);
    let key = "yours/it.json".to_owned();
    assert_eq!(c.app.look_head().state, LookState::Preset { key });
    // Its 18 painted keys stay for another board, each place is one more.
    assert_eq!(paint_keys(&c.draft(), 0), 18 + placed);
}

#[test]
fn the_keyboard_alone_places_a_key() {
    let c = choose("60he-plus-ansi", STUDIO.1);
    // The first chip has the focus. Right to F2, Enter chooses it, and the stage takes the keys.
    press_key(&c.window, Key::RightArrow);
    press_key(&c.window, Key::Return);
    assert_eq!(chosen(&c).as_deref(), Some("F2"));
    shot("match-key-on-stage-dark");
    // A key of the stage has the cursor at once, so Enter puts F2 there; the arrows go on from it with F3.
    press_key(&c.window, Key::Return);
    let first = note(&c, "F2");
    press_key(&c.window, Key::RightArrow);
    press_key(&c.window, Key::Return);
    let second = note(&c, "F3");
    assert!(
        first.starts_with("on ") && second.starts_with("on "),
        "{first}, {second}"
    );
    assert_ne!(first, second);

    // Esc lets go of the chosen key; held down it does not go on to leave the screen. The next Esc leaves.
    assert!(chosen(&c).is_some());
    hold_key(&c.window, Key::Escape, 3);
    assert_eq!(chosen(&c), None);
    assert_eq!(shell(&c.window).get_screen(), Screen::Match);
    press_key(&c.window, Key::Escape);
    c.pump();
    assert_eq!(shell(&c.window).get_screen(), Screen::Preset);
    assert_eq!(
        c.app.look_head().state,
        LookState::Saved,
        "nothing was used"
    );

    // It starts afresh the next time.
    go_to(&c, Screen::Match);
    assert_eq!(
        (note(&c, "F2").as_str(), chosen(&c).as_deref()),
        ("", Some("F1"))
    );
}

#[test]
fn delete_leaves_the_chosen_key_out() {
    let c = choose("60he-plus-ansi", STUDIO.1);
    press_key(&c.window, Key::Delete);
    assert_eq!(note(&c, "F1"), "left out");
}

#[test]
fn a_full_size_look_on_a_small_board_counts_what_is_missing() {
    let c = choose("60he-ansi", &synthwave());
    let m = ui(&c);
    assert_eq!(chips(&c).len(), 44);
    // Backquote and the ISO key lie where Esc and Shift are: they are placed from the start.
    assert_eq!(m.get_heading(), "42 keys without a place");
    assert_eq!(note(&c, "`"), "on Esc");
    assert_eq!(note(&c, "<"), "on Shift");
    assert!(m.get_can_use() && !m.get_can_reset());
    shot_both("match-many", &c.window);
    m.invoke_leave_rest();
    m.invoke_use();
    c.pump();
    // The 42 left out are gone; Esc and Shift are the two that were placed.
    assert_eq!(paint_keys(&c.draft(), 0), 48 - 42 + 2);
}

#[test]
fn the_chips_wrap_in_every_window() {
    let c = choose("60he-ansi", &synthwave());
    let m = ui(&c);
    let lines = || {
        let spots = m.get_spots();
        let tops: BTreeSet<i32> = spots.iter().map(|s| s.y as i32).collect();
        tops.len()
    };
    let wide = lines();
    resize(900, 600);
    settle();
    assert_eq!(m.get_spots().row_count(), 44);
    assert!(lines() >= wide && wide > 1, "{wide} and {}", lines());
    shot_both("match-many-900x600", &c.window);
    // The last chip is scrolled to when it gets the focus.
    for _ in 0..43 {
        press_key(&c.window, Key::RightArrow);
    }
    settle();
    shot("match-many-last-900x600-dark");
    press_key(&c.window, Key::Return);
    let last = chips(&c).pop().map(|(label, _)| label);
    assert_eq!(chosen(&c), last);
    resize(WIDTH, HEIGHT);
}

#[test]
fn a_larger_board_lights_its_extra_keys_or_not() {
    let c = choose("two-he-iso", &tactical());
    let m = ui(&c);
    assert_eq!(
        m.get_sub(),
        "Made on a Wooting 60HE. Every painted key is on your Two HE."
    );
    assert_eq!(m.get_heading(), "Every key has a place");
    assert_eq!(chips(&c).len(), 13);
    assert!(m.get_fill_shown() && m.get_fill() && !m.get_can_place());
    assert_eq!(
        (note(&c, "Esc"), note(&c, "Shift")),
        ("on `".into(), "on <".into())
    );
    shot_both("match-larger-board", &c.window);
    m.invoke_fill_toggled(false);
    assert_eq!(
        (note(&c, "Esc"), note(&c, "Shift")),
        (String::new(), String::new())
    );
    m.invoke_fill_toggled(true);
    assert_eq!(note(&c, "Esc"), "on `");
    m.invoke_use();
    c.pump();
    assert_eq!(paint_keys(&c.draft(), 0), 15);
}

#[test]
fn a_missing_space_of_a_segmented_bar_is_one_key() {
    let keys = [KeyId::Escape, KeyId::KeyW, KeyId::Space];
    let c = choose("60he-v2-ansi-split", &painted("Bar", "80he-ansi", &keys));
    let names: Vec<String> = chips(&c).into_iter().map(|(l, _)| l).collect();
    assert_eq!(names, ["Space"]);
    let on = note(&c, "Space");
    assert!(on.starts_with("on "), "its parts take the colour: {on}");
}

#[test]
fn another_keyboard_starts_its_own_plan_and_the_first_one_keeps_its_edits() {
    let c = choose("60he-plus-ansi", STUDIO.1);
    let connect = |id: &str| {
        c.fake.borrow_mut().layout = board(id);
        let changed = Event::DeviceChanged(devices().remove(0));
        c.app.handle(Incoming::Event(changed));
        c.pump();
        settle();
    };
    pick(&c, "F5");
    click(&c.window, FIVE);
    assert_eq!(note(&c, "F5"), "on 5");
    connect("80he-ansi");
    assert_eq!(shell(&c.window).get_screen(), Screen::Match);
    assert_eq!(
        ui(&c).get_sub(),
        "Made on a Wooting Two HE. Every painted key is on your 80HE."
    );
    connect("60he-plus-ansi");
    assert_eq!(note(&c, "F5"), "on 5");
    assert_eq!(ui(&c).get_heading(), "12 keys without a place");
}
