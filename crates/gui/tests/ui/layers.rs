//! Layers: the order of the layers of a look. How they mix is in `mix`, the menu of a card in `menu`.

mod menu;
mod mix;

use crate::support::{
    click,
    daemon::{Ctx, devices, kinds},
    drag, error, go, key, move_to, press_alt, press_key, press_text, resize, set_dark, settle,
    shell, shot, shot_both,
};
use gui::{LayersCard, LayersUi, Screen, effect_list};
use led_core::{EffectKind, EffectSpec, KeyId, Layer, Layout, Rgb, preset::Preset};
use slint::{
    ComponentHandle as _, LogicalPosition, Model as _,
    platform::{Key, PointerEventButton, WindowEvent},
};

// Rows of the menu of a layer.
const RENAME: i32 = 4;
const DUPLICATE: i32 = 5;
const SAVE: i32 = 6;
const DELETE: i32 = 9;

/// The look on the keyboard has these layers, and the screen Layers is on show.
fn look(layers: Vec<Layer>) -> Ctx {
    look_on(layers, None)
}

fn look_on(layers: Vec<Layer>, layout: Option<Layout>) -> Ctx {
    let c = Ctx::new();
    {
        let mut fake = c.fake.borrow_mut();
        fake.saved[0].layers = layers;
        fake.devices = devices();
        if let Some(layout) = layout {
            fake.layout = layout;
        }
    }
    c.pump();
    go(&c.window, Screen::Layers);
    c.pump();
    c
}

fn of(kinds: &[EffectKind]) -> Vec<Layer> {
    let layer = |&kind| Layer::new(EffectSpec::default_for(kind));
    kinds.iter().map(layer).collect()
}

/// Sixteen different ones: Paint has no keys, so the first is a scene.
fn many(n: usize) -> Vec<Layer> {
    let effects = effect_list::all().into_iter().rev();
    let kinds: Vec<EffectKind> = effects.map(|e| e.kind).step_by(3).take(n).collect();
    assert_eq!(kinds.len(), n);
    of(&kinds)
}

fn ui(c: &Ctx) -> LayersUi<'_> {
    c.window.global()
}

fn cards(c: &Ctx) -> Vec<LayersCard> {
    ui(c).get_cards().iter().collect()
}

fn names(c: &Ctx) -> Vec<String> {
    cards(c).iter().map(|card| card.name.to_string()).collect()
}

fn chosen(c: &Ctx) -> usize {
    cards(c).iter().position(|card| card.chosen).unwrap()
}

/// The picture of card `i` in the window of 1100 x 700, up to 6 layers.
fn at(i: usize) -> (f32, f32) {
    (100.0 + 172.0 * i as f32, 600.0)
}

/// From 7 layers on.
fn low(i: usize) -> (f32, f32) {
    (90.0 + 128.0 * (i % 8) as f32, 582.0 + 60.0 * (i / 8) as f32)
}

/// Presses at the first point and moves through the others, without letting go.
fn hold(c: &Ctx, path: &[(f32, f32)]) {
    let w = c.window.window();
    let at = |(x, y): (f32, f32)| LogicalPosition::new(x, y);
    w.dispatch_event(WindowEvent::PointerMoved {
        position: at(path[0]),
    });
    w.dispatch_event(WindowEvent::PointerPressed {
        position: at(path[0]),
        button: PointerEventButton::Left,
    });
    for pair in path.windows(2) {
        for i in 1..=4 {
            let t = i as f32 / 4.0;
            let (a, b) = (pair[0], pair[1]);
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            w.dispatch_event(WindowEvent::PointerMoved { position: at(p) });
        }
    }
    settle();
}

fn let_go(c: &Ctx, (x, y): (f32, f32)) {
    c.window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(x, y),
            button: PointerEventButton::Left,
        });
    settle();
}

fn toast(c: &Ctx) -> String {
    let shell = shell(&c.window);
    assert!(error(&c.window).is_empty(), "{}", error(&c.window));
    if shell.get_toast_open() {
        shell.get_toast_text().to_string()
    } else {
        String::new()
    }
}

fn undo(c: &Ctx) {
    assert_eq!(shell(&c.window).get_toast_action(), "Undo");
    shell(&c.window).invoke_toast_clicked();
    settle();
}

use EffectKind::{Breathing, Fade, Ripple, Spectrum, Static, Wave};

#[test]
fn a_drag_moves_a_layer_and_the_keyboard_shows_it_on_the_way() {
    let c = look(of(&[Fade, Ripple, Breathing, Wave]));
    c.pump();
    hold(&c, &[at(0), at(1), at(2)]);
    assert_eq!((ui(&c).get_lifted(), ui(&c).get_target()), (0, 2));
    let log = c.pump();
    let order = [Ripple, Breathing, Fade, Wave];
    assert_eq!(kinds(Ctx::previews(&log).last().unwrap()), order);
    assert_eq!(names(&c)[0], "Key fade", "the cards only stand aside");
    let_go(&c, at(2));
    assert_eq!(kinds(&c.draft()), order);
    assert_eq!(names(&c)[2], "Key fade");
    assert_eq!(ui(&c).get_lifted(), -1);
    assert_eq!(ui(&c).get_stop(), 2, "Tab goes to the card that was held");
    // The click that ends a drag is no click: Customise did not open.
    assert_eq!(shell(&c.window).get_screen(), Screen::Layers);
    // To the left, and over the end of the row: it is the last one there.
    drag(&c.window, at(3), at(0));
    settle();
    assert_eq!(kinds(&c.draft())[0], Wave);
    drag(&c.window, at(0), (1060.0, 600.0));
    settle();
    assert_eq!(kinds(&c.draft())[3], Wave);
}

#[test]
fn a_drag_that_ends_nowhere_changes_nothing() {
    let layers = [Fade, Ripple, Breathing, Wave];
    let c = look(of(&layers));
    // Dropped on the keyboard, far away from the cards.
    hold(&c, &[at(0), at(1), (400.0, 300.0)]);
    let_go(&c, (400.0, 300.0));
    assert_eq!(kinds(&c.draft()), layers);
    // Esc while it is held: nothing moves, and what the hand still does means nothing.
    hold(&c, &[at(0), at(1), at(2)]);
    assert_ne!(kinds(&c.draft()), layers);
    press_key(&c.window, Key::Escape);
    assert_eq!(kinds(&c.draft()), layers);
    assert_eq!(ui(&c).get_lifted(), -1);
    let w = c.window.window();
    w.dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(at(3).0, at(3).1),
    });
    settle();
    let_go(&c, at(0));
    assert_eq!(kinds(&c.draft()), layers);
    assert_eq!(shell(&c.window).get_screen(), Screen::Layers);
    // Another look comes while a card is held.
    hold(&c, &[at(0), at(1)]);
    c.fake.borrow_mut().active = crate::support::daemon::pid("night");
    let event = c.fake.borrow().active_event();
    c.app.handle(event);
    c.pump();
    assert_eq!(ui(&c).get_lifted(), -1);
    let_go(&c, at(1));
    assert_eq!(names(&c), ["Breathing", "Still"]);
}

#[test]
fn a_drag_goes_through_both_rows() {
    let c = look(many(16));
    let before = names(&c);
    drag(&c.window, low(1), low(12));
    settle();
    let after = names(&c);
    assert_eq!(after[12], before[1]);
    assert_eq!((&after[1], &after[11]), (&before[2], &before[12]));
    // Alt and an arrow: a place on, or a row.
    press_alt(&c.window, &key(Key::UpArrow));
    assert_eq!(names(&c)[4], before[1]);
    press_alt(&c.window, &key(Key::RightArrow));
    assert_eq!(names(&c)[5], before[1]);
    press_alt(&c.window, &key(Key::DownArrow));
    press_alt(&c.window, &key(Key::DownArrow));
    assert_eq!(names(&c)[13], before[1], "there is no third row");
}

#[test]
fn keys_alone_do_it() {
    let c = look(of(&[Fade, Ripple, Wave]));
    ui(&c).set_called(0);
    settle();
    press_alt(&c.window, &key(Key::LeftArrow));
    assert_eq!(kinds(&c.draft()), [Fade, Ripple, Wave], "it is on top");
    press_alt(&c.window, &key(Key::RightArrow));
    press_alt(&c.window, &key(Key::DownArrow));
    assert_eq!(kinds(&c.draft()), [Ripple, Wave, Fade]);
    // The focus went along: the arrows go on from there, Space chooses, Delete deletes.
    press_key(&c.window, Key::LeftArrow);
    press_text(&c.window, " ");
    assert_eq!(chosen(&c), 1);
    press_key(&c.window, Key::Delete);
    assert_eq!(kinds(&c.draft()), [Ripple, Fade]);
    assert_eq!(toast(&c), "Wave deleted");
    // Enter on the chosen one opens it.
    assert_eq!(chosen(&c), 1);
    press_key(&c.window, Key::Return);
    assert_eq!(shell(&c.window).get_screen(), Screen::Customise);
}

#[test]
fn a_click_chooses_and_the_eye_hides() {
    let c = look(of(&[Fade, Static, Wave]));
    click(&c.window, at(2));
    assert_eq!(chosen(&c), 2);
    assert_eq!(ui(&c).get_sub(), "Wave, layer 3 of 3");
    // The eye of the second one.
    click(&c.window, (181.0 + 172.0, 660.0));
    assert!(!c.draft().layers[1].enabled);
    assert!(cards(&c)[1].hidden);
    assert_eq!(chosen(&c), 2, "the eye does not choose");
    // A hidden layer moves with its flag.
    drag(&c.window, at(1), at(0));
    settle();
    assert_eq!(kinds(&c.draft()), [Static, Fade, Wave]);
    assert!(!c.draft().layers[0].enabled);
    // Strength is the chosen one's.
    click(&c.window, at(2));
    assert_eq!(
        shell(&c.window).get_screen(),
        Screen::Customise,
        "a click on the chosen one opens it"
    );
    go(&c.window, Screen::Layers);
    settle();
    ui(&c).invoke_strength_edited(0.4);
    assert_eq!(ui(&c).get_strength_text(), "40%");
    assert!((c.draft().layers[2].opacity - 0.4).abs() < 0.001);
}

#[test]
fn delete_and_its_undo_and_the_last_layer() {
    let mut layers = of(&[Fade, Wave]);
    layers[0].name = "Glow".into();
    layers[0].mask = Some([KeyId::KeyW].into());
    let c = look(layers.clone());
    click(&c.window, at(1));
    click(&c.window, at(0));
    ui(&c).invoke_picked(DELETE);
    settle();
    assert_eq!(kinds(&c.draft()), [Wave]);
    assert_eq!(toast(&c), "Glow deleted");
    // The last one stays: the menu says so, and so does the key.
    let row = ui(&c).get_rows().row_data(DELETE as usize).unwrap();
    assert!(row.disabled && row.tip == "A look needs one layer");
    undo(&c);
    assert_eq!(c.draft().layers, layers, "name, keys and all");
    assert_eq!(chosen(&c), 0);
    ui(&c).invoke_delete(0);
    ui(&c).invoke_delete(0);
    settle();
    assert_eq!(c.draft().layers.len(), 1);
    assert_eq!(toast(&c), "A look needs one layer");
}

#[test]
fn rename_and_duplicate_up_to_the_limit() {
    let c = look(many(15));
    click(&c.window, low(3));
    ui(&c).invoke_picked(RENAME);
    settle();
    assert!(ui(&c).get_rename_open());
    shot("app-layers-rename");
    ui(&c).set_rename_text("  Desk glow ".into());
    press_key(&c.window, Key::Return);
    assert!(!ui(&c).get_rename_open());
    assert_eq!(c.draft().layers[3].name, "Desk glow");
    assert_eq!(ui(&c).get_sub(), "Desk glow, layer 4 of 15");
    ui(&c).invoke_picked(DUPLICATE);
    settle();
    let draft = c.draft();
    assert_eq!(draft.layers[3], draft.layers[4]);
    assert_eq!((draft.layers.len(), chosen(&c)), (16, 3));
    // Now it is full.
    assert!(!ui(&c).get_can_add());
    let row = ui(&c).get_rows().row_data(DUPLICATE as usize).unwrap();
    assert!(row.disabled);
    ui(&c).invoke_add();
    settle();
    assert_eq!(shell(&c.window).get_screen(), Screen::Layers);
    assert_eq!(toast(&c), "A look has at most 16 layers");
    // Esc leaves the name as it is.
    ui(&c).invoke_picked(RENAME);
    ui(&c).set_rename_text("Other".into());
    settle();
    press_key(&c.window, Key::Escape);
    assert!(!ui(&c).get_rename_open());
    assert_eq!(c.draft().layers[3].name, "Desk glow");
}

#[test]
fn a_layer_becomes_a_preset() {
    let scene = effect_list::all().last().unwrap().kind;
    let mut layers = of(&[scene, Wave]);
    layers[0].mask = Some([KeyId::KeyW, KeyId::KeyA].into());
    let c = look(layers.clone());
    let saved = || -> Vec<Preset> {
        let Ok(dir) = std::fs::read_dir(c.host.presets()) else {
            return Vec::new();
        };
        dir.map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .map(|p| Preset::parse(&std::fs::read_to_string(p).unwrap(), 1 << 20).unwrap())
            .collect()
    };
    ui(&c).invoke_picked(SAVE);
    ui(&c).set_save_text("".into());
    settle();
    press_key(&c.window, Key::Return);
    assert_eq!(ui(&c).get_save_error(), "Give it a name");
    shot_both("app-layers-save", &c.window);
    press_text(&c.window, "My sky");
    press_key(&c.window, Key::Return);
    assert!(!ui(&c).get_save_open());
    assert!(toast(&c).contains("My sky"), "{}", toast(&c));
    assert_eq!(saved().len(), 1);
    assert_eq!(saved()[0].layers[0].effect, layers[0].effect);
    assert_eq!(saved()[0].layers[0].mask, layers[0].mask);
    // The same name again: only after a question.
    click(&c.window, at(1));
    ui(&c).invoke_picked(SAVE);
    ui(&c).set_save_text("my SKY".into());
    settle();
    press_key(&c.window, Key::Return);
    assert!(ui(&c).get_replace_open());
    assert_eq!(saved()[0].layers[0].effect.kind(), scene);
    ui(&c).invoke_replace();
    settle();
    assert!(!ui(&c).get_replace_open());
    assert_eq!(saved().len(), 1);
    assert_eq!(saved()[0].layers[0].effect.kind(), Wave);
}

#[test]
fn no_look_and_no_layers() {
    let c = Ctx::new();
    go(&c.window, Screen::Layers);
    c.take();
    settle();
    assert!(!ui(&c).get_ready());
    shot("app-layers-no-look");
    let c = look(Vec::new());
    assert!(ui(&c).get_ready() && cards(&c).is_empty());
    shot_both("app-layers-empty", &c.window);
    ui(&c).invoke_add();
    settle();
    assert_eq!(shell(&c.window).get_screen(), Screen::Picker);
}

/// "Reactive, Animated, Base".
fn said(c: &Ctx) -> String {
    let words: Vec<_> = cards(c).iter().map(|k| k.role.word.to_string()).collect();
    words.join(", ")
}

#[test]
fn each_card_says_what_the_layer_is_at_its_place() {
    let c = look(of(&[Ripple, Wave, Static, Breathing]));
    assert_eq!(said(&c), "Reactive, Animated, Colour, Base");
    assert!(!ui(&c).get_no_base());
    // The role follows the place.
    ui(&c).invoke_shift(3, -2);
    settle();
    assert_eq!(kinds(&c.draft()), [Ripple, Breathing, Wave, Static]);
    assert_eq!(said(&c), "Reactive, Animated, Animated, Base");
}

#[test]
fn a_look_without_a_base_says_so_and_gets_one_at_the_bottom() {
    let c = look(of(&[Ripple, Fade]));
    assert!(ui(&c).get_no_base());
    assert_eq!(said(&c), "Reactive, Reactive");
    // The card after the last one.
    click(&c.window, at(2));
    assert_eq!(shell(&c.window).get_screen(), Screen::Picker);
    let picker = c.window.global::<gui::PickerUi>();
    let wave = picker.get_cards().iter().position(|k| k.name == "Wave");
    picker.invoke_choose(wave.expect("it opens on the bases") as i32);
    settle();
    assert_eq!(kinds(&c.draft()), [Ripple, Fade, Wave]);
    go(&c.window, Screen::Layers);
    settle();
    assert_eq!(said(&c), "Reactive, Reactive, Base");
    assert!(!ui(&c).get_no_base());
    // A base dragged up leaves the look without one.
    drag(&c.window, at(2), at(0));
    settle();
    assert_eq!(said(&c), "Animated, Reactive, Reactive");
    assert!(ui(&c).get_no_base());
    // Nothing is there to stand on a base.
    assert!(!ui(&look(Vec::new())).get_no_base());
}

/// The stage shows what the effects draw: the stand-in for the daemon knows only some.
fn preview_here(c: &Ctx) {
    ui(c).invoke_look_picked(0);
    settle();
}

fn board(id: &str) -> Layout {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../provider-wooting/layouts/wooting"
    );
    let file = format!("{dir}/{id}.json");
    Layout::from_json(&std::fs::read_to_string(file).unwrap()).unwrap()
}

#[test]
fn pictures() {
    let galaxy = effect_list::all()
        .into_iter()
        .find(|e| !e.kind.needs_input() && e.group == effect_list::Group::Sky)
        .unwrap();
    let mut few = of(&[Ripple, galaxy.kind, Breathing, Spectrum]);
    few[0].name = "Typing ripple".into();
    few[1].opacity = 0.8;
    few[2].enabled = false;
    few[3].effect = EffectSpec::solid(Rgb::new(255, 90, 60));
    few[3].name = "A long name for a warm light".into();
    let c = look(few.clone());
    preview_here(&c);
    click(&c.window, at(1));
    move_to(&c.window, at(2).0, at(2).1);
    shot_both("app-layers", &c.window);
    hold(&c, &[at(1), (330.0, 590.0), (170.0, 584.0)]);
    shot_both("app-layers-drag", &c.window);
    press_key(&c.window, Key::Escape);
    let_go(&c, at(1));
    resize(900, 600);
    shot("app-layers-900");

    let c = look(many(1));
    preview_here(&c);
    shot("app-layers-1");
    for n in [6, 7, 16] {
        let c = look(many(n));
        preview_here(&c);
        press_key(&c.window, Key::Tab);
        shot_both(&format!("app-layers-{n}"), &c.window);
        resize(900, 600);
        shot(&format!("app-layers-{n}-900"));
    }
    for (name, id) in [("80", "80he-ansi"), ("full", "two-he-ansi")] {
        let c = look_on(few.clone(), Some(board(id)));
        preview_here(&c);
        shot(&format!("app-layers-{name}"));
        resize(900, 600);
        set_dark(&c.window, false);
        shot(&format!("app-layers-{name}-900-light"));
    }
}

#[test]
fn a_rename_dialog_does_not_follow_the_tray_to_another_look() {
    let c = Ctx::on(Screen::Layers);
    ui(&c).invoke_picked(RENAME);
    settle();
    assert!(ui(&c).get_rename_open());
    c.tray("night");
    if ui(&c).get_rename_open() {
        ui(&c).set_rename_text("Desk glow".into());
        press_key(&c.window, Key::Return);
        c.pump();
    }
    let draft = c.draft();
    assert_eq!(draft.id.as_str(), "night");
    assert!(draft.layers.iter().all(|l| l.name.is_empty()));
}
