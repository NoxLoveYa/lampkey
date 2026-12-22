//! "Mix": how the chosen layer meets the ones below it.

use led_core::{
    BlendMode::{self, Add, Blend, Contrast, Cover, CutOut, Tint},
    Direction, EffectKind, EffectSpec, Layer, Rgb, Scene,
};

use super::*;
use crate::support::{ctrl, set_scale};

/// The owner's: Galaxy over a Wave in candy colours.
fn galaxy_over_candy() -> Vec<Layer> {
    let candy = [(0xff, 0x6f, 0xb5), (0xff, 0xd1, 0xf0), (0x8f, 0xd3, 0xff)];
    let mut wave = Layer::new(EffectSpec::Wave {
        colors: candy.map(|(r, g, b)| Rgb::new(r, g, b)).to_vec(),
        speed: 1.0,
        direction: Direction::Right,
    });
    wave.name = "Candy wave".into();
    let galaxy = EffectSpec::default_for(EffectKind::Scene(Scene::Galaxy));
    vec![Layer::new(galaxy), wave]
}

/// From the chosen card back over Add, "..." and the keys to "Mix", and Enter.
fn open_by_keys(c: &Ctx) {
    ui(c).set_called(chosen(c) as i32);
    settle();
    for _ in 0..4 {
        press_key(&c.window, Key::Backtab);
    }
    press_text(&c.window, "\n");
}

/// The button "Mix" in the window of 1100 x 700.
const BUTTON: (f32, f32) = (770.0, 540.0);

/// Row `i` of its open menu.
fn row(i: usize) -> (f32, f32) {
    (640.0, 160.0 + 47.0 * i as f32)
}

fn modes(c: &Ctx) -> Vec<BlendMode> {
    c.draft().layers.iter().map(|l| l.blend).collect()
}

#[test]
fn the_mouse_chooses_and_undo_changes_takes_it_back() {
    let c = look(galaxy_over_candy());
    assert_eq!(ui(&c).get_mix(), "Blend");
    assert!(ui(&c).get_can_mix());
    assert!(
        ui(&c).get_mix_rows().iter().next().is_none(),
        "not drawn yet"
    );
    click(&c.window, BUTTON);
    let rows: Vec<_> = ui(&c).get_mix_rows().iter().collect();
    assert_eq!(rows.len(), 8);
    assert!(
        rows.iter()
            .all(|r| r.picture.size().width > 0 && !r.sub.is_empty())
    );
    assert!(rows[0].checked && !rows[2].checked);
    c.pump();
    click(&c.window, row(2));
    let log = c.pump();
    assert_eq!(modes(&c), [Add, Blend]);
    assert_eq!(ui(&c).get_mix(), "Add");
    let shown = Ctx::previews(&log).last().unwrap().layers[0].blend;
    assert_eq!(shown, Add, "the keyboard follows at once");
    // The menu knows the mode when it opens again.
    click(&c.window, BUTTON);
    assert!(ui(&c).get_mix_rows().row_data(2).unwrap().checked);
    press_key(&c.window, Key::Escape);
    ui(&c).invoke_look_picked(1);
    c.pump();
    assert_eq!(modes(&c), [Blend, Blend]);
    assert_eq!(ui(&c).get_mix(), "Blend");
}

#[test]
fn keys_alone_choose_and_save_keeps_it() {
    let mut layers = galaxy_over_candy();
    layers[0].blend = CutOut;
    let c = look(layers);
    open_by_keys(&c);
    // It begins at the mode in use, so one down is the next one.
    press_key(&c.window, Key::DownArrow);
    press_text(&c.window, "\n");
    assert_eq!(modes(&c), [Contrast, Blend]);
    // The focus is back on the button.
    press_text(&c.window, " ");
    press_key(&c.window, Key::Home);
    press_key(&c.window, Key::DownArrow);
    press_text(&c.window, " ");
    assert_eq!(modes(&c), [Cover, Blend]);
    ctrl(&c.window, "s");
    c.pump();
    let fake = c.fake.borrow();
    assert_eq!(fake.saved(&fake.active).unwrap().layers[0].blend, Cover);
}

#[test]
fn a_row_shows_on_the_stage_what_it_would_do_and_leaves_nothing_behind() {
    let c = look(galaxy_over_candy());
    c.pump();
    let before = c.picture();
    click(&c.window, BUTTON);
    assert!(c.picture() == before, "opening alone tries nothing");
    let mut seen = vec![before.clone()];
    for i in [1, 7] {
        move_to(&c.window, row(i).0, row(i).1);
        let now = c.picture();
        assert!(!seen.contains(&now), "row {i}");
        seen.push(now);
    }
    press_key(&c.window, Key::Escape);
    let log = c.pump();
    assert!(Ctx::previews(&log).is_empty(), "only the picture tried it");
    assert_eq!(modes(&c), [Blend, Blend]);
    assert!(c.picture() == before);
    // The same with keys, and a click beside the menu.
    open_by_keys(&c);
    press_key(&c.window, Key::DownArrow);
    assert!(c.picture() != before);
    click(&c.window, (30.0, 300.0));
    c.pump();
    assert_eq!(modes(&c), [Blend, Blend]);
    assert!(c.picture() == before);
}

#[test]
fn there_is_nothing_to_mix_with_below_the_lowest_visible_layer() {
    let mut layers = galaxy_over_candy();
    layers[1].blend = Tint;
    let c = look(layers.clone());
    click(&c.window, at(1));
    assert!(!ui(&c).get_can_mix());
    assert_eq!(ui(&c).get_mix(), "Tint", "it is kept for a better place");
    assert_eq!(cards(&c)[1].mix, "", "and does nothing here");
    click(&c.window, BUTTON);
    assert!(ui(&c).get_mix_rows().iter().next().is_none(), "it is off");
    move_to(&c.window, BUTTON.0, BUTTON.1);
    shot_both("mix-nothing-below", &c.window);
    // The layer below is hidden: Galaxy is the lowest one now.
    ui(&c).invoke_eye(1);
    click(&c.window, at(0));
    assert!(!ui(&c).get_can_mix());
    ui(&c).invoke_eye(1);
    settle();
    assert!(ui(&c).get_can_mix());

    // One layer has no "Mix", like Strength: the place of the button is empty.
    let c = look(layers[..1].to_vec());
    assert!(!ui(&c).get_can_mix());
    click(&c.window, BUTTON);
    assert!(ui(&c).get_mix_rows().iter().next().is_none());
    shot("mix-one-layer");
}

#[test]
fn a_card_says_its_mode_unless_it_is_blend_or_hidden_under_another() {
    let mut layers = of(&[Ripple, Static, Wave, Wave]);
    for layer in &mut layers {
        layer.blend = Add;
    }
    layers[1].blend = Cover;
    let c = look(layers);
    let said = |c: &Ctx| -> Vec<(String, String)> {
        let of = |card: LayersCard| (card.mix.to_string(), card.under.to_string());
        cards(c).into_iter().map(of).collect()
    };
    let is = |mix: &str, under: &str| (mix.to_owned(), under.to_owned());
    let under = is("", "Hidden under Still");
    assert_eq!(
        said(&c),
        [is("Add", ""), is("Cover", ""), under.clone(), under]
    );
    ui(&c).invoke_mix_picked(0);
    settle();
    assert_eq!(said(&c)[0], is("", ""));
}

#[test]
fn a_layer_keeps_its_mode_through_everything_else() {
    let mut layers = galaxy_over_candy();
    layers[0].blend = Add;
    layers.push(layers[1].clone());
    let c = look(layers);
    ui(&c).invoke_picked(DUPLICATE);
    settle();
    assert_eq!(modes(&c), [Add, Add, Blend, Blend]);
    ui(&c).invoke_shift(0, 1);
    ui(&c).invoke_shift(1, 1);
    settle();
    assert_eq!(modes(&c), [Add, Blend, Add, Blend]);
    ui(&c).invoke_picked(RENAME);
    ui(&c).set_rename_text("Glow".into());
    settle();
    press_key(&c.window, Key::Return);
    assert_eq!(c.draft().layers[2].name, "Glow");
    assert_eq!(modes(&c)[2], Add);
    // Another effect, from the picker.
    let effect = c.draft().layers[2].effect.clone();
    go(&c.window, Screen::Picker);
    settle();
    let picker = c.window.global::<gui::PickerUi>();
    let other = picker.get_cards().iter().position(|card| !card.chosen);
    picker.invoke_choose(other.unwrap() as i32);
    settle();
    assert_ne!(c.draft().layers[2].effect, effect);
    assert_eq!(modes(&c)[2], Add);
    // Deleted and back.
    go(&c.window, Screen::Layers);
    settle();
    ui(&c).invoke_delete(2);
    settle();
    undo(&c);
    assert_eq!(modes(&c), [Add, Blend, Add, Blend]);
}

/// The window sizes of the design; the last one is on a screen of 150 %.
const SIZES: [(&str, (u32, u32), f32); 3] = [
    ("900", (900, 600), 1.0),
    ("1100", (1100, 720), 1.0),
    ("1920", (1920, 1080), 1.5),
];

fn sized(layers: Vec<Layer>, (width, height): (u32, u32), scale: f32) -> Ctx {
    let c = look_on(layers, Some(board("60he-plus-ansi")));
    set_scale(scale);
    resize(width, height);
    settle();
    preview_here(&c);
    c
}

#[test]
fn pictures_of_the_menu() {
    for (name, size, scale) in SIZES {
        let c = sized(galaxy_over_candy(), size, scale);
        shot_both(&format!("mix-{name}"), &c.window);
        for (dark, theme) in [(true, "dark"), (false, "light")] {
            set_dark(&c.window, dark);
            settle();
            open_by_keys(&c);
            // Down to Reveal: the stage shows it.
            for _ in 0..5 {
                press_key(&c.window, Key::DownArrow);
            }
            shot(&format!("mix-{name}-menu-{theme}"));
            press_key(&c.window, Key::Escape);
        }
    }
}

/// A typing effect lights nothing by itself: its pictures have pressed keys, as its cover has.
#[test]
fn pictures_of_a_typing_effect() {
    let mut layers = galaxy_over_candy();
    layers[0] = of(&[Ripple]).remove(0);
    let c = sized(layers, (1100, 720), 1.0);
    open_by_keys(&c);
    shot("mix-1100-menu-ripple");
}

#[test]
fn pictures_of_cards_and_long_texts() {
    for n in [3, 7, 16] {
        let mut layers = many(n);
        for (i, layer) in layers.iter_mut().enumerate() {
            layer.blend = BlendMode::ALL[(i + 2) % 8];
        }
        layers[1].blend = BlendMode::Brightest;
        layers[1].mask = Some(
            board("60he-plus-ansi")
                .keys
                .iter()
                .take(12)
                .map(|k| k.id)
                .collect(),
        );
        for (name, size) in [("1100", (1100, 720)), ("900", (900, 600))] {
            let c = sized(layers.clone(), size, 1.0);
            ui(&c).invoke_choose(1);
            settle();
            shot_both(&format!("mix-cards-{n}-{name}"), &c.window);
        }
    }
}
