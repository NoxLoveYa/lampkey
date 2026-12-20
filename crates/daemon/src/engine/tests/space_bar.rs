//! A space bar of 5 slots `Space.1..5` (60 / 80 % boards) in the engine, with the real compositor: an old profile
//! that paints `Space`, a Raw Input `Space` press, the layout check, and a board with one space LED
//! (`docs/SPACE-LEDS.md`).

use std::collections::BTreeMap;

use led_core::{EffectSpec, KeyState, Layer, LayoutVariant};

use super::{
    scheduler::{ripple, show},
    *,
};
use crate::engine::scene::compositor;

const BAR: [KeyId; 5] = [
    KeyId::SpaceLed(1),
    KeyId::SpaceLed(2),
    KeyId::SpaceLed(3),
    KeyId::SpaceLed(4),
    KeyId::SpaceLed(5),
];

/// `KeyA` and the 5 slots, in layout order.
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
fn an_old_profile_painting_space_fills_all_five_slots() {
    let r = rig();
    show(&r, paint(&[(KeyId::Space, RED)]), None);
    assert_eq!(r.colors("A"), [Rgb::BLACK, RED, RED, RED, RED, RED]);
    // Segments beat `Space` on their own slot.
    show(
        &r,
        paint(&[(KeyId::Space, RED), (KeyId::SpaceLed(2), BLUE)]),
        None,
    );
    assert_eq!(r.colors("A"), [Rgb::BLACK, RED, BLUE, RED, RED, RED]);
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
        paint(&[(BAR[0], Rgb::new(100, 0, 0)), (BAR[4], Rgb::new(0, 100, 0))]),
        None,
    );
    assert_eq!(r.colors("A"), [Rgb::BLACK, Rgb::new(50, 50, 0)]);
}

#[test]
fn the_check_lights_all_five_slots_for_space_and_tells_split_from_whole() {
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
        [
            DIM,
            Rgb::WHITE,
            Rgb::WHITE,
            Rgb::WHITE,
            Rgb::WHITE,
            Rgb::WHITE
        ]
    );
    // "Space" pressed: the split layout is out; 5 slots and one key are told apart by no key press.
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
