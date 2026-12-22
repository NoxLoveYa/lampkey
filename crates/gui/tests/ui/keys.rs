//! Keys: which keys a layer lights.

use std::collections::BTreeSet;

use gui::{KeysUi, Screen, Stage};
use led_core::KeyId;
use slint::{ComponentHandle, Model as _, platform::Key};

use crate::{
    customise::{
        board::key_at,
        shots::{assert_fits, boards, candy_on, shots},
    },
    support::{
        HEIGHT, WIDTH, click,
        daemon::{Ctx, held_keys},
        drag, go, press_key, press_text, resize, settle, shell, shot,
    },
};

fn ui(c: &Ctx) -> KeysUi<'_> {
    c.window.global()
}

fn mask(c: &Ctx) -> Option<BTreeSet<KeyId>> {
    c.draft().layers[1].mask.clone()
}

/// As one gets there: from Customise, which chose the wave.
fn keys_of_the_wave() -> Ctx {
    let c = Ctx::on(Screen::Customise);
    go(&c.window, Screen::Keys);
    c.pump();
    c
}

/// Presses the chip `name`.
fn set(c: &Ctx, name: &str) {
    let mut sets = ui(c).get_sets().iter().enumerate().collect::<Vec<_>>();
    sets.retain(|(_, s)| s.text == name);
    ui(c).invoke_set_clicked(sets[0].0 as i32);
}

/// A press takes a key out or adds it; the first key of a drag decides for all it crosses.
#[test]
fn keys_by_click_and_drag() {
    let c = keys_of_the_wave();
    let (window, ui) = (&c.window, ui(&c));
    assert_eq!(ui.get_title(), "Keys of Wave");
    assert_eq!(ui.get_count(), "61 of 61 keys", "the space bar is one key");
    assert_eq!(mask(&c), None);
    click(window, key_at(&c, KeyId::KeyA));
    assert_eq!(ui.get_count(), "60 of 61 keys");
    assert!(!mask(&c).unwrap().contains(&KeyId::KeyA));
    drag(window, key_at(&c, KeyId::KeyS), key_at(&c, KeyId::KeyG));
    settle();
    assert_eq!(ui.get_count(), "56 of 61 keys", "S, D, F and G went too");
    drag(window, key_at(&c, KeyId::KeyA), key_at(&c, KeyId::KeyH));
    settle();
    assert_eq!(ui.get_count(), "61 of 61 keys", "A was out: the drag adds");
    assert_eq!(mask(&c), None, "every key is no choice");
    // One light of the bar is the bar.
    let light = c
        .fake
        .borrow()
        .layout
        .keys
        .iter()
        .map(|k| k.id)
        .find(|k| k.base() == KeyId::Space);
    click(window, key_at(&c, light.unwrap()));
    assert_eq!(ui.get_count(), "60 of 61 keys");
    c.pump();
    // The rings and the light follow.
    let stage = window.global::<Stage>();
    let rings = |c: &Ctx| {
        let keys = c.window.global::<Stage>().get_keys();
        keys.iter().filter(|k| k.selected).count()
    };
    assert_eq!(rings(&c), stage.get_keys().row_count() - 1);
    let log = {
        ui.invoke_none();
        c.pump()
    };
    assert_eq!(ui.get_count(), "0 of 61 keys");
    assert_eq!(rings(&c), 0);
    let previews = Ctx::previews(&log);
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0].layers[1].mask, Some(BTreeSet::new()));
}

#[test]
fn keys_by_the_keyboard() {
    let c = keys_of_the_wave();
    let (window, ui) = (&c.window, ui(&c));
    // The keyboard on screen has the focus at once.
    press_key(window, Key::RightArrow);
    press_text(window, " ");
    assert_eq!(ui.get_count(), "60 of 61 keys");
    press_text(window, " ");
    assert_eq!(ui.get_count(), "61 of 61 keys");
    press_key(window, Key::DownArrow);
    press_text(window, "\n");
    assert_eq!(ui.get_count(), "60 of 61 keys");
    // Esc leads back to the layer.
    press_key(window, Key::Escape);
    assert_eq!(shell(window).get_screen(), Screen::Customise);
    let custom = window.global::<gui::CustomiseUi>();
    assert_eq!(custom.get_keys_text(), "60 keys");
    assert_eq!(custom.get_effect(), "Wave");
}

#[test]
fn sets_of_keys() {
    let c = keys_of_the_wave();
    let ui = ui(&c);
    let on = || {
        let (sets, on) = (ui.get_sets(), ui.get_sets_on());
        let marked = sets.iter().zip(on.iter()).filter(|(_, on)| *on);
        marked.map(|(s, _)| s.text.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(on(), ["All keys"]);
    // With every key on, a set begins a choice.
    set(&c, "WASD");
    assert_eq!(ui.get_count(), "4 of 61 keys");
    assert_eq!(on(), ["WASD"]);
    set(&c, "Letters");
    assert_eq!(ui.get_count(), "26 of 61 keys");
    assert_eq!(on(), ["Letters", "WASD"]);
    set(&c, "Numbers");
    assert_eq!(ui.get_count(), "36 of 61 keys");
    set(&c, "Letters");
    assert_eq!(ui.get_count(), "10 of 61 keys");
    ui.invoke_swap();
    assert_eq!(ui.get_count(), "51 of 61 keys");
    ui.invoke_none();
    assert!(!ui.get_any_chosen());
    ui.invoke_swap();
    assert_eq!(mask(&c), None);
    ui.invoke_none();
    set(&c, "All keys");
    assert_eq!(mask(&c), None);
    assert_eq!(on(), ["All keys"]);
    c.pump();
}

/// The rows of the keyboard know the keys that are down. The picture of the stage does not show them yet.
#[test]
fn held_keys_are_known() {
    let c = keys_of_the_wave();
    c.fake.borrow_mut().keys_down = vec![KeyId::KeyA, KeyId::KeyS, KeyId::KeyD];
    c.pushed_preview();
    assert_eq!(held_keys(&c.model()), 3);
    c.fake.borrow_mut().keys_down.clear();
    c.pushed_preview();
    assert_eq!(held_keys(&c.model()), 0);
}

#[test]
fn keys_on_three_boards() {
    for (board, layout) in boards() {
        let c = candy_on(&layout, Screen::Keys);
        shots(&c, &format!("keys-{board}"));
        set(&c, "Letters");
        c.pump();
        shots(&c, &format!("keys-some-{board}"));
        resize(900, 600);
        assert_fits(board);
        resize(WIDTH, HEIGHT);
    }
    let c = candy_on(&boards()[0].1, Screen::Keys);
    press_key(&c.window, Key::RightArrow);
    press_text(&c.window, " ");
    shot("keys-focus-dark");
}
