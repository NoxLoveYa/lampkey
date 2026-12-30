//! A space bar of 4 slots `Space.n` (60 / 80 % boards) in the engine, with the real compositor: an old profile
//! that paints `Space`, a Raw Input `Space` press, the layout check, and a board with one space LED
//! (`docs/SPACE-LEDS.md`).

use std::collections::BTreeMap;

use effects::{Compositor, KeyGrid};
use led_core::{
    EffectSpec, KeyState, Layer, LayoutVariant, Settings,
    switches::{Correction, KeySwitch, NEUTRAL, SwitchSetting},
};

use super::{
    scheduler::{ripple, show},
    *,
};
use crate::engine::scene::compositor;

const BAR: [KeyId; 4] = [
    KeyId::SpaceLed(1),
    KeyId::SpaceLed(2),
    KeyId::SpaceLed(4),
    KeyId::SpaceLed(5),
];

/// `KeyA` and the 4 slots, in layout order.
fn bar_layout() -> led_core::Layout {
    let mut keys = vec![KeyId::KeyA];
    keys.extend(BAR);
    layout("bar", LayoutVariant::Ansi, &keys)
}

/// A board with the segmented bar, and `ansi` (one `Space`) beside it.
fn rig() -> Rig {
    let r = Rig::with_renderer(vec![board("A", "bar", LayoutStatus::Guessed)], compositor);
    r.fake.state().layouts = vec![
        bar_layout(),
        layout(
            "bar-split",
            LayoutVariant::AnsiSplit,
            &[KeyId::KeyA, KeyId::SpaceLeft, KeyId::SpaceRight],
        ),
        layout("ansi", LayoutVariant::Ansi, &[KeyId::KeyA, KeyId::Space]),
    ];
    r.plug("A");
    r
}

fn paint(keys: &[(KeyId, Rgb)]) -> Vec<Layer> {
    vec![Layer::new(EffectSpec::Paint {
        keys: keys.iter().copied().collect::<BTreeMap<_, _>>(),
    })]
}

#[test]
fn an_old_profile_painting_space_fills_all_four_slots() {
    let r = rig();
    show(&r, paint(&[(KeyId::Space, RED)]), None);
    assert_eq!(r.colors("A"), [Rgb::BLACK, RED, RED, RED, RED]);
    // Segments beat `Space` on their own slot.
    show(
        &r,
        paint(&[(KeyId::Space, RED), (KeyId::SpaceLed(2), BLUE)]),
        None,
    );
    assert_eq!(r.colors("A"), [Rgb::BLACK, RED, BLUE, RED, RED]);
}

#[test]
fn a_mask_and_a_switch_on_space_reach_the_four_lights_of_a_60he_plus() {
    let layout = led_core::Layout::from_json(include_str!(
        "../../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
    ))
    .unwrap();
    let grey = Rgb::new(100, 100, 100);
    let mut layers = paint(&[(KeyId::Space, grey), (KeyId::KeyV, grey)]);
    layers[0].mask = Some([KeyId::Space].into());
    let at = Duration::ZERO;
    let grid = KeyGrid::from_layout(&layout);
    let (mut frame, _) = Compositor::new(&layers).render(&grid.ctx(at, at, &[]));
    let lights: Vec<usize> = layout.slots(KeyId::Space).collect();
    assert_eq!(lights.len(), 4);
    for (i, color) in frame.iter().enumerate() {
        let want = if lights.contains(&i) {
            grey
        } else {
            Rgb::BLACK
        };
        assert_eq!(*color, want, "{}", layout.keys[i].id);
    }

    // "No correction" on the space bar, under a switch that halves the red of the board.
    let mut setting = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", [0.5, 1.0, 1.0]);
    let none = KeySwitch::new("tikken/other", "Other", NEUTRAL);
    setting.keys.insert(KeyId::Space, none);
    let v = layout.index_of(KeyId::KeyV).unwrap();
    frame.as_mut_slice()[v] = grey;
    Correction::new(Some(&setting), &layout).apply(frame.as_mut_slice(), 1.0);
    assert!(lights.iter().all(|&i| frame[i] == grey));
    assert_eq!(frame[v], Rgb::new(50, 100, 100));
}

#[test]
fn a_raw_input_space_press_lights_every_slot() {
    let r = rig();
    show(&r, vec![ripple()], None);
    let from = r.fake.writes_to("A").len();
    r.engine.key(KeyId::Space, KeyState::Down);
    r.wait_for("the key's frame", |r| r.fake.writes_to("A").len() > from);
    let colors = r.colors("A");
    assert_ne!(colors[1], Rgb::BLACK);
    assert!(colors[1..].iter().all(|c| *c == colors[1]), "{colors:?}");
}

#[test]
fn one_space_led_shows_the_average_of_the_segments() {
    let r = Rig::with_renderer(vec![board("A", "ansi", LayoutStatus::Exact)], compositor);
    r.fake.state().layouts = vec![layout(
        "ansi",
        LayoutVariant::Ansi,
        &[KeyId::KeyA, KeyId::Space],
    )];
    r.plug("A");
    show(
        &r,
        paint(&[(BAR[0], Rgb::new(100, 0, 0)), (BAR[3], Rgb::new(0, 100, 0))]),
        None,
    );
    assert_eq!(r.colors("A"), [Rgb::BLACK, Rgb::new(50, 50, 0)]);
}

#[test]
fn the_check_lights_all_four_slots_for_space_and_tells_split_from_whole() {
    let r = rig();
    let first = start_check(&r);
    assert_eq!(
        step_key(&first),
        KeyId::Space,
        "the whole bar is asked, not a half"
    );
    let lit = r.fake.last_write("A").unwrap();
    assert_eq!(lit.layout, "bar");
    assert_eq!(
        lit.colors,
        [DIM, Rgb::WHITE, Rgb::WHITE, Rgb::WHITE, Rgb::WHITE]
    );
    // "Space" pressed: the split layout is out; 4 slots and one key are told apart by no key press.
    assert_eq!(
        answer(&r, Some(KeyId::Space)),
        Response::LayoutCheck(LayoutCheckState::Inconclusive)
    );
    // "No key is lit": only the split layout has no `Space`.
    let r = rig();
    start_check(&r);
    let done = answer(&r, None);
    assert!(
        matches!(&done, Response::LayoutCheck(LayoutCheckState::Done { layout_id, .. }) if layout_id == "bar-split"),
        "{done:?}"
    );
}

/// `KeyA` and a space bar with these lights, each in its place of the matrix (`docs/SPACE-LEDS.md`).
fn placed_bar(id: &str, variant: LayoutVariant, lights: &[u8]) -> led_core::Layout {
    let mut keys = vec![KeyId::KeyA];
    keys.extend(lights.iter().map(|&n| KeyId::SpaceLed(n)));
    let mut layout = layout(id, variant, &keys);
    layout.keys[0].matrix = (2, 1);
    for (key, &n) in layout.keys[1..].iter_mut().zip(lights) {
        key.matrix = (5, 3 + n);
    }
    layout
}

#[test]
fn a_locked_space_bar_darkens_all_its_lights_whatever_the_layout_in_use() {
    let r = Rig::new(vec![board("A", "four", LayoutStatus::Guessed)]);
    let mut split = layout(
        "split",
        LayoutVariant::AnsiSplit,
        &[KeyId::KeyA, KeyId::SpaceLeft, KeyId::SpaceRight],
    );
    for (key, cell) in split.keys.iter_mut().zip([(2, 1), (5, 5), (5, 7)]) {
        key.matrix = cell;
    }
    r.fake.state().layouts = vec![
        placed_bar("four", LayoutVariant::Ansi, &[1, 2, 4, 5]),
        placed_bar("five", LayoutVariant::Iso, &[1, 2, 3, 4, 5]),
        split,
    ];
    r.plug("A");
    let on = Settings {
        lock_light: true,
        ..Settings::default()
    };
    assert_eq!(r.req(Request::SetSettings(on)), Response::Ok);
    let lit = r.colors("A")[0];
    let use_layout = |id: &str| {
        let device = Rig::id("A");
        let layout_id = Some(id.to_owned());
        let request = Request::SetLayoutOverride { device, layout_id };
        assert_eq!(r.req(request), Response::Ok);
        r.colors("A")
    };
    // The bar's switch is at (5, 6), where a bar of four has no light.
    r.lock(PID, (5, 6), true);
    let black = Rgb::BLACK;
    assert_eq!(r.colors("A"), [lit, black, black, black, black]);
    assert_eq!(use_layout("five"), [lit, black, black, black, black, black]);
    // A split bar has other switches beside that place: the lock does not move to them.
    assert_eq!(use_layout("split"), [lit; 3]);
    assert_eq!(use_layout("four"), [lit, black, black, black, black]);
    // What a typed Space says on the board's interface.
    r.lock(PID, (5, 6), false);
    assert_eq!(r.colors("A"), [lit; 5]);
}
