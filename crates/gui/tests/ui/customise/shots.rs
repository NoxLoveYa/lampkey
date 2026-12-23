//! Pictures of Customise in every state, `customise-<state>-<board>[-900x600]-{dark,light}.png`, beside
//! `mockup/v3/shots/app-customise*.png`; and that nothing leaves the dock.

use gui::{CustomiseTool, Screen};
use led_core::{
    Direction, EffectKind, EffectSpec, KeyId, Layer, Layout, Rgb, Scene, color::lookup_color,
};
use slint::{ComponentHandle as _, Model as _};

use super::{
    board::{ColourPart, key_at},
    ui, with_layers,
};
use crate::support::{
    HEIGHT, WIDTH, click,
    daemon::{Ctx, devices, pid, profile},
    drag, go, move_to, press_key, press_text, render, resize, set_dark, settle, shot, shot_both,
};

const SMALL: (u32, u32) = (900, 600);

fn layout(json: &str) -> Layout {
    Layout::from_json(json).unwrap()
}

/// The three boards of the design.
pub fn boards() -> [(&'static str, Layout); 3] {
    macro_rules! wooting {
        ($name:literal) => {
            layout(include_str!(concat!(
                "../../../../provider-wooting/layouts/wooting/",
                $name,
                ".json"
            )))
        };
    }
    [
        ("60he", wooting!("60he-plus-ansi")),
        ("80he", wooting!("80he-ansi")),
        ("full", wooting!("two-he-ansi")),
    ]
}

const PINK: Rgb = Rgb::new(0xff, 0x6f, 0xb5);
const PALE: Rgb = Rgb::new(0xff, 0xd1, 0xf0);
const SKY: Rgb = Rgb::new(0x8f, 0xd3, 0xff);

fn candy() -> Vec<Layer> {
    let mut wave = Layer::new(EffectSpec::Wave {
        speed: 0.8,
        direction: Direction::Right,
        colors: vec![PINK, PALE, SKY],
        settings: Default::default(),
    });
    wave.name = "Candy wave".into();
    vec![
        Layer::new(EffectSpec::Ripple {
            colors: vec![Rgb::WHITE],
            speed: 1.0,
            settings: Default::default(),
        }),
        wave,
        Layer::new(EffectSpec::solid(PALE)),
    ]
}

fn wasd() -> Vec<Layer> {
    let red = Rgb::new(0xff, 0x3b, 0x3b);
    let sky = Rgb::new(0x35, 0xc3, 0xf0);
    let mut keys = Layer::new(EffectSpec::Paint {
        keys: [
            (KeyId::Escape, red),
            (KeyId::KeyW, Rgb::WHITE),
            (KeyId::KeyA, Rgb::WHITE),
            (KeyId::KeyS, Rgb::WHITE),
            (KeyId::KeyD, Rgb::WHITE),
            (KeyId::ShiftLeft, sky),
            (KeyId::ControlLeft, sky),
            (KeyId::Space, sky),
        ]
        .into(),
    });
    keys.name = "Keys".into();
    vec![
        keys,
        Layer::new(EffectSpec::solid(Rgb::new(0x20, 0x2c, 0x50))),
    ]
}

/// `board` is connected and the look `name` has `layers`.
pub fn on_board(board: &Layout, name: &str, layers: Vec<Layer>, screen: Screen) -> Ctx {
    let c = Ctx::new();
    {
        let mut fake = c.fake.borrow_mut();
        fake.devices = devices();
        fake.layout = board.clone();
        fake.saved = vec![profile("gaming", name, layers)];
        fake.active = pid("gaming");
    }
    c.pump();
    for on_the_way in [Screen::Customise, screen] {
        go(&c.window, on_the_way);
        c.pump();
    }
    c
}

pub fn candy_on(board: &Layout, screen: Screen) -> Ctx {
    on_board(board, "Candy", candy(), screen)
}

/// Both sizes in both themes.
pub fn shots(c: &Ctx, name: &str) {
    shot_both(name, &c.window);
    resize(SMALL.0, SMALL.1);
    settle();
    shot_both(&format!("{name}-900x600"), &c.window);
    resize(WIDTH, HEIGHT);
    settle();
}

/// The free edge around the dock's content has nothing but the sheet in it.
pub fn assert_fits(what: &str) {
    settle();
    let picture = render();
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let (dock, pad, gutter) = if h <= 640 {
        (172, 14, 32)
    } else {
        (196, 20, 40)
    };
    let pixels = picture.as_slice();
    let sheet = pixels[(h - 8) * w + gutter / 2];
    // The window has a line of its own around it, and round corners.
    for y in h - dock + 2..h - 1 {
        let corner = if y > h - 12 { 12 } else { 1 };
        for x in corner..w - corner {
            // 4 px are for focus rings and the shadow of a control.
            let edge = x < gutter - 6 || x >= w - gutter + 6 || y >= h - pad + 5;
            assert!(
                !edge || pixels[y * w + x] == sheet,
                "{what}: something at {x}, {y} leaves the dock"
            );
        }
    }
}

#[test]
fn everything_fits_in_the_smallest_window() {
    for (board, layout) in boards() {
        let c = candy_on(&layout, Screen::Customise);
        resize(SMALL.0, SMALL.1);
        settle();
        let ui = ui(&c);
        while ui.get_can_remove() {
            ui.invoke_remove_colour(0);
        }
        for n in [1, 2, 8, 9, 16] {
            while ui.get_colours().row_count() < n {
                ui.invoke_add_colour();
            }
            for open in [true, false] {
                let i = n as i32 - 1;
                if !open {
                    ui.invoke_close_colour();
                } else if ui.get_open() != i {
                    ui.invoke_colour_clicked(i);
                }
                assert_fits(&format!("{board}, {n} colours, open: {open}"));
                // The last one is where the pointer finds it.
                click(
                    &c.window,
                    ColourPart::Swatch { i: n - 1, of: n }.at(&c.window, open),
                );
                assert_eq!(ui.get_open() >= 0, !open, "{board}, {n}, open: {open}");
                assert!(ui.get_open() < 0 || ui.get_open() == i);
            }
        }
        c.pump();
    }
    let c = on_board(&boards()[0].1, "WASD focus", wasd(), Screen::Customise);
    c.window.global::<gui::LayersUi>().invoke_choose(0);
    resize(SMALL.0, SMALL.1);
    c.pump();
    assert_fits("a painted layer");
}

#[test]
fn customise_on_three_boards() {
    for (board, layout) in boards() {
        let c = candy_on(&layout, Screen::Customise);
        let ui = ui(&c);
        shots(&c, &format!("customise-{board}"));
        ui.invoke_colour_clicked(0);
        ui.invoke_speed_edited(1.2);
        c.pump();
        shots(&c, &format!("customise-colour-{board}"));
    }
}

#[test]
fn customise_with_few_and_many_colours() {
    let (_, layout) = &boards()[0];
    let c = candy_on(layout, Screen::Customise);
    let ui = ui(&c);
    while ui.get_colours().row_count() > 1 {
        ui.invoke_remove_colour(1);
    }
    c.pump();
    shots(&c, "customise-one");
    ui.invoke_blend_clicked(5);
    while ui.get_can_add() {
        ui.invoke_add_colour();
        if ui.get_colours().row_count() == 9 {
            ui.invoke_close_colour();
            c.pump();
            shots(&c, "customise-nine");
        }
    }
    shots(&c, "customise-many-colour");
    ui.invoke_close_colour();
    c.pump();
    shots(&c, "customise-many");
}

#[test]
fn customise_painting() {
    let (_, layout) = &boards()[0];
    let c = on_board(layout, "WASD focus", wasd(), Screen::Customise);
    c.window.global::<gui::LayersUi>().invoke_choose(0);
    c.pump();
    let ui = ui(&c);
    shots(&c, "customise-paint");
    ui.invoke_tool_picked(CustomiseTool::Select);
    drag(
        &c.window,
        key_at(&c, KeyId::KeyI),
        key_at(&c, KeyId::Semicolon),
    );
    settle();
    move_to(&c.window, 550.0, 100.0);
    shots(&c, "customise-select");
    let keys = &c.draft().layers[0].effect;
    let EffectSpec::Paint { keys } = keys else {
        panic!()
    };
    assert_eq!(lookup_color(keys, KeyId::KeyI), None);
    ui.invoke_clear();
    ui.invoke_clear();
    c.pump();
    shot_both("customise-paint-none", &c.window);
    // The keyboard cursor on a key.
    ui.invoke_tool_picked(CustomiseTool::Brush);
    go(&c.window, Screen::Layers);
    go(&c.window, Screen::Customise);
    press_key(&c.window, slint::platform::Key::RightArrow);
    shot("customise-paint-focus-dark");
}

#[test]
fn customise_states() {
    let (_, layout) = &boards()[0];
    let c = candy_on(layout, Screen::Customise);
    let (window, ui) = (&c.window, ui(&c));
    // Hover and focus.
    move_to(window, 300.0, 575.0);
    shot("customise-hover-dark");
    press_key(window, slint::platform::Key::RightArrow);
    shot("customise-focus-dark");
    move_to(window, 122.0, 628.0);
    shot("customise-hover-effect-dark");
    // The menu "More" of the blends.
    click(window, (676.0, 664.0));
    shot_both("customise-ready", window);
    press_key(window, slint::platform::Key::Escape);
    // The menu of the head.
    click(window, (961.0, 83.0));
    shot_both("customise-menu", window);
    press_key(window, slint::platform::Key::Escape);
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        set_dark(window, dark);
        settle();
        ui.invoke_rename();
        shot(&format!("customise-rename-{theme}"));
        press_key(window, slint::platform::Key::Escape);
        settle();
    }
    // A wrong code.
    ui.invoke_colour_clicked(0);
    settle();
    click(window, ColourPart::Code.at(window, true));
    press_text(window, "x");
    press_text(window, "\n");
    assert!(ui.get_code_wrong());
    shot_both("customise-wrong-code", window);
    ui.invoke_close_colour();
    // No layers.
    let empty = with_layers(vec![], Screen::Customise);
    shot_both("customise-empty", &empty.window);
}

#[test]
fn customise_with_long_names() {
    let mut layers = candy();
    layers[1].name = "The very long name of a wave of colours".into();
    let name = "A look with a name as long as they come";
    let c = on_board(&boards()[0].1, name, layers, Screen::Customise);
    ui(&c).invoke_speed_edited(1.2);
    c.pump();
    shots(&c, "customise-long");
}

/// Scenes: with and without a direction; and an effect with one row less.
#[test]
fn customise_other_effects() {
    let (_, layout) = &boards()[0];
    for direction in [true, false] {
        let mut scenes = Scene::ALL.iter();
        let scene = *scenes.find(|s| s.uses_direction() == direction).unwrap();
        let layer = Layer::new(EffectSpec::default_for(EffectKind::Scene(scene)));
        let c = on_board(layout, "A scene", vec![layer], Screen::Customise);
        // The daemon of the tests draws no scenes: the window plays the layers itself.
        ui(&c).invoke_set_live(false);
        c.pump();
        let name = if direction { "with" } else { "without" };
        shot_both(&format!("customise-scene-{name}-direction"), &c.window);
    }
    let still = Layer::new(EffectSpec::solid(PINK));
    let c = on_board(layout, "Plain", vec![still], Screen::Customise);
    shots(&c, "customise-plain");
}
