//! What a layer is in its look, on every screen that says it: pictures for the eye, at the window sizes of the design.
//! What the screens do is tested with each of them.

use gui::{LayersUi, PickerUi, Screen, effect_list};
use led_core::{Direction, EffectKind, EffectSpec, Layer, Rgb, Role, Scene};
use slint::ComponentHandle as _;

use crate::{
    presets::samples::{board, open},
    support::{
        daemon::{Ctx, devices},
        go, resize, set_scale, settle, shot_both,
    },
};

/// A ripple and fireflies over a wave: one layer of each kind.
fn pile() -> Vec<Layer> {
    let mut wave = Layer::new(EffectSpec::Wave {
        colors: vec![Rgb::new(20, 60, 160), Rgb::new(60, 20, 120)],
        speed: 1.0,
        direction: Direction::Right,
        settings: Default::default(),
    });
    wave.name = "Night wave".into();
    let over = [EffectKind::Ripple, EffectKind::Scene(Scene::Fireflies)];
    let over = over.map(|kind| Layer::new(EffectSpec::default_for(kind)));
    over.into_iter().chain([wave]).collect()
}

/// `n` layers with a base: everything that moves or answers to typing lies over the wave.
fn full_pile(n: usize) -> Vec<Layer> {
    let over = effect_list::all().into_iter().map(|e| e.kind);
    let over = over.filter(|k| matches!(k.role(), Role::Animated | Role::Reactive));
    let over = over.step_by(2).take(n - 1);
    let mut layers: Vec<Layer> = over
        .map(|kind| Layer::new(EffectSpec::default_for(kind)))
        .collect();
    layers.extend(pile().pop());
    assert_eq!(layers.len(), n);
    layers
}

fn look(layers: Vec<Layer>, (width, height): (u32, u32), scale: f32) -> Ctx {
    let c = Ctx::new();
    {
        let mut fake = c.fake.borrow_mut();
        fake.saved[0].layers = layers;
        fake.devices = devices();
        fake.layout = board("60he-plus-ansi");
    }
    set_scale(scale);
    resize(width, height);
    c.pump();
    c
}

fn pictures(name: &str, size: (u32, u32), scale: f32) {
    let shoot = |c: &Ctx, what: &str| {
        c.pump();
        shot_both(&format!("roles-{what}-{name}"), &c.window);
    };
    let c = look(pile(), size, scale);
    shoot(&c, "lighting");
    go(&c.window, Screen::Layers);
    c.pump();
    // The stage draws the layers itself: the stand-in for the daemon knows only some effects.
    c.window.global::<LayersUi>().invoke_look_picked(0);
    settle();
    shoot(&c, "layers");
    c.window.global::<LayersUi>().invoke_choose(2);
    shoot(&c, "layers-base");
    go(&c.window, Screen::Customise);
    shoot(&c, "customise");
    go(&c.window, Screen::Layers);
    c.pump();
    c.window.global::<LayersUi>().invoke_add();
    for (chip, role) in ["base", "animated", "reactive", "painted"]
        .into_iter()
        .enumerate()
    {
        c.window.global::<PickerUi>().invoke_pick_chip(chip as i32);
        shoot(&c, &format!("picker-{role}"));
    }
    c.window.global::<PickerUi>().invoke_pick_tab(1);
    c.window.global::<PickerUi>().invoke_pick_chip(2);
    shoot(&c, "picker-presets");
    go(&c.window, Screen::Presets);
    shoot(&c, "presets");
    open(&c, "profile/ember-ripple");
    shoot(&c, "preset");

    let mut no_base = pile();
    no_base.pop();
    for (what, layers) in [
        ("layers-no-base", no_base),
        ("layers-8", full_pile(8)),
        ("layers-full", full_pile(16)),
    ] {
        let c = look(layers, size, scale);
        go(&c.window, Screen::Layers);
        c.pump();
        c.window.global::<LayersUi>().invoke_look_picked(0);
        settle();
        shoot(&c, what);
    }
}

#[test]
fn pictures_of_a_small_window() {
    pictures("900", (900, 600), 1.0);
}

#[test]
fn pictures_of_the_first_window() {
    pictures("1100", (1100, 720), 1.0);
}

#[test]
fn pictures_of_a_full_screen_at_150_percent() {
    pictures("1920", (1920, 1080), 1.5);
}
