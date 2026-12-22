//! The effect picker.

use crate::support::{
    click, ctrl,
    daemon::{Ctx, devices, kinds},
    error, go, press_key, press_text, resize, settle, shell, shot, shot_both,
};
use gui::{LayersUi, PickerCard, PickerUi, Screen, effect_list};
use led_core::{
    EffectKind, EffectSpec, KeyId, Layer, Profile, Rgb,
    device::Topic,
    ipc::Request,
    preset::{Meta, Preset},
    profile_file::ProfileFile,
};
use slint::{ComponentHandle as _, Model as _, platform::Key};

const EFFECTS: i32 = 0;
const PRESETS: i32 = 1;
const YOURS: i32 = 2;

use EffectKind::{Breathing, Fade, Paint, Ripple, Static, Wave};

fn ui(c: &Ctx) -> PickerUi<'_> {
    c.window.global()
}

fn cards(c: &Ctx) -> Vec<PickerCard> {
    ui(c).get_cards().iter().collect()
}

/// The card with this name, the first of two.
fn card(c: &Ctx, name: &str) -> i32 {
    let found = cards(c).iter().position(|card| card.name == name);
    found.unwrap_or_else(|| panic!("no card is called {name}")) as i32
}

fn choose(c: &Ctx, name: &str) {
    ui(c).invoke_choose(card(c, name));
    settle();
}

fn screen(c: &Ctx) -> Screen {
    shell(&c.window).get_screen()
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

/// "Add" on the screen Layers.
fn add(c: &Ctx) {
    go(&c.window, Screen::Layers);
    settle();
    c.window.global::<LayersUi<'_>>().invoke_add();
    settle();
}

/// The look on the keyboard has these layers, and the picker is open for the first.
fn look(layers: Vec<Layer>) -> Ctx {
    let c = Ctx::new();
    c.fake.borrow_mut().saved[0].layers = layers;
    c.fake.borrow_mut().devices = devices();
    c.pump();
    go(&c.window, Screen::Picker);
    c.pump();
    c
}

fn of(kind: EffectKind) -> Layer {
    Layer::new(EffectSpec::default_for(kind))
}

/// Writes `layer` into the folder of the user's own presets, before the window opens.
fn own_preset(c: &Ctx, name: &str, layer: &Layer) {
    let preset = Preset::from_layer(layer, name, Meta::default(), None);
    std::fs::create_dir_all(c.host.presets()).unwrap();
    let file = c.host.presets().join(format!("{name}.json"));
    std::fs::write(file, preset.to_json().unwrap()).unwrap();
}

#[test]
fn a_click_puts_the_effect_into_the_layer_and_undo_takes_it_back() {
    let mut layer = of(Wave);
    layer.mask = Some([KeyId::KeyW, KeyId::KeyA].into());
    (layer.opacity, layer.brightness, layer.enabled) = (0.5, 0.7, false);
    layer.name = "Rainbow".into();
    let c = look(vec![layer.clone(), of(Static)]);
    assert_eq!(ui(&c).get_title(), "Choose an effect");
    assert_eq!(ui(&c).get_sub(), "For Rainbow in Gaming");
    let now: Vec<String> = (cards(&c).iter().filter(|card| card.chosen))
        .map(|card| card.name.to_string())
        .collect();
    assert_eq!(now, ["Wave"]);
    // The third card of the first row.
    click(&c.window, (550.0, 285.0));
    assert_eq!(screen(&c), Screen::Customise);
    let draft = c.draft();
    assert_eq!(kinds(&draft), [Breathing, Static]);
    let mut kept = layer.clone();
    kept.effect = draft.layers[0].effect.clone();
    kept.name = String::new();
    assert_eq!(draft.layers[0], kept, "only a name a preset gave goes");
    assert_eq!(toast(&c), "Breathing");
    let log = c.pump();
    assert_eq!(kinds(Ctx::previews(&log)[0]), [Breathing, Static]);
    undo(&c);
    assert_eq!(c.draft().layers[0], layer);
    // The effect it has: nothing to do.
    go(&c.window, Screen::Picker);
    settle();
    choose(&c, "Wave");
    assert_eq!(screen(&c), Screen::Customise);
    assert_eq!(c.draft().layers[0], layer);
    assert_eq!(toast(&c), "");
}

#[test]
fn a_new_layer_goes_where_it_can_be_seen() {
    let c = Ctx::on(Screen::Layers);
    add(&c);
    assert_eq!(screen(&c), Screen::Picker);
    assert_eq!(ui(&c).get_title(), "Add a layer");
    assert!(cards(&c).iter().all(|card| !card.chosen));
    press_key(&c.window, Key::Escape);
    assert_eq!(screen(&c), Screen::Layers, "back to where it was opened");
    add(&c);
    choose(&c, "Breathing");
    assert_eq!(screen(&c), Screen::Customise);
    assert_eq!(toast(&c), "Layer added");
    assert_eq!(
        kinds(&c.draft()),
        [Paint, Breathing, Wave],
        "over the highest layer with all keys"
    );
    add(&c);
    choose(&c, "Ripple");
    assert_eq!(kinds(&c.draft()), [Ripple, Paint, Breathing, Wave]);
    c.pump();
    // It is the chosen one: its colour is what the colour picker changes.
    let color = |p: &Profile| p.layers[0].effect.colors().unwrap()[0];
    let first = color(&c.draft());
    let customise = c.window.global::<gui::CustomiseUi>();
    customise.invoke_colour_edited(280.0, 1.0, 1.0);
    c.pump();
    assert_ne!(color(&c.draft()), first);
    // Undo of the last one only.
    add(&c);
    choose(&c, "Key fade");
    undo(&c);
    assert_eq!(kinds(&c.draft()), [Ripple, Paint, Breathing, Wave]);
    // Opened from Customise it changes the layer again.
    go(&c.window, Screen::Picker);
    settle();
    assert_eq!(ui(&c).get_title(), "Choose an effect");
}

#[test]
fn a_look_takes_sixteen_layers() {
    let c = look(vec![of(Wave); 15]);
    add(&c);
    choose(&c, "Still");
    assert_eq!(c.draft().layers.len(), 16);
    add(&c);
    assert_eq!(screen(&c), Screen::Layers);
    assert_eq!(toast(&c), "A look has at most 16 layers");
}

#[test]
fn a_look_without_layers_gets_one() {
    let c = look(Vec::new());
    assert_eq!(ui(&c).get_title(), "Add a layer");
    choose(&c, "Still");
    assert_eq!(kinds(&c.draft()), [Static]);
    undo(&c);
    assert!(c.draft().layers.is_empty());
}

#[test]
fn search_and_chips() {
    let c = Ctx::on(Screen::Picker);
    let all = cards(&c).len();
    let typing = effect_list::all().iter().filter(|e| e.typing).count();
    assert_eq!(all, effect_list::all().len() + typing);
    // "Reacts to typing" is the last chip.
    let chips = ui(&c).get_chips().row_count() as i32;
    ui(&c).invoke_pick_chip(chips - 1);
    settle();
    assert_eq!(cards(&c).len(), typing);
    shot_both("app-picker-typing", &c.window);
    ui(&c).invoke_pick_chip(0);
    settle();
    // By hand: a click into the field, then letters.
    click(&c.window, (960.0, 83.0));
    for letter in ["w", "a", "t", "e", "r"] {
        press_text(&c.window, letter);
    }
    assert!(!cards(&c).is_empty() && cards(&c).len() < all);
    shot_both("app-picker-search", &c.window);
    press_text(&c.window, "zz");
    assert_eq!(ui(&c).get_none_title(), "Nothing called “waterzz”");
    shot_both("app-picker-none", &c.window);
    ui(&c).invoke_show_all();
    settle();
    assert_eq!((cards(&c).len(), ui(&c).get_search()), (all, "".into()));
    // Esc empties the field first, then leaves.
    click(&c.window, (960.0, 83.0));
    press_text(&c.window, "w");
    press_key(&c.window, Key::Escape);
    assert_eq!(screen(&c), Screen::Picker);
    assert_eq!(cards(&c).len(), all);
    press_key(&c.window, Key::Escape);
    assert_eq!(screen(&c), Screen::Customise);
}

#[test]
fn arrows_walk_through_the_cards_and_enter_chooses() {
    let c = Ctx::on(Screen::Picker);
    // It starts on the effect of the layer: Painted keys, the second one.
    assert_eq!(ui(&c).get_stop(), 1);
    press_key(&c.window, Key::RightArrow);
    assert_eq!(ui(&c).get_stop(), 2);
    // The second row has two cards, the next one is of another kind.
    press_key(&c.window, Key::DownArrow);
    assert_eq!(ui(&c).get_stop(), 6);
    press_key(&c.window, Key::DownArrow);
    assert_eq!(ui(&c).get_stop(), 8);
    press_key(&c.window, Key::UpArrow);
    assert_eq!(ui(&c).get_stop(), 6);
    // What has the focus is in view.
    press_key(&c.window, Key::End);
    assert_eq!(ui(&c).get_stop(), cards(&c).len() as i32 - 1);
    assert!(ui(&c).get_place() < -100.0);
    shot("app-picker-end");
    press_key(&c.window, Key::Home);
    assert_eq!(ui(&c).get_place(), 0.0);
    press_key(&c.window, Key::Return);
    assert_eq!(kinds(&c.draft()), [Static, Wave]);
}

#[test]
fn presets_and_only_their_colours() {
    let mut layer = of(Wave);
    layer.name = "Desk".into();
    let c = look(vec![layer.clone()]);
    ui(&c).invoke_pick_tab(PRESETS);
    settle();
    assert_eq!(ui(&c).get_switch(), "Take the colours only");
    shot_both("app-picker-presets", &c.window);
    // A preset of another effect, whole.
    let ember = cards(&c).iter().position(|p| !p.chosen).unwrap() as i32;
    let name = cards(&c)[ember as usize].name.to_string();
    ui(&c).invoke_choose(ember);
    settle();
    assert_eq!(toast(&c), name);
    assert_eq!(c.draft().layers[0].name, "Desk", "the user's name stays");
    undo(&c);
    // Only its colours.
    go(&c.window, Screen::Picker);
    settle();
    assert_eq!(ui(&c).get_tab(), EFFECTS, "every visit starts anew");
    ui(&c).invoke_pick_tab(PRESETS);
    ui(&c).invoke_toggle_switch();
    settle();
    shot("app-picker-colours");
    choose(&c, "Candy");
    let after = c.draft().layers[0].clone();
    assert_eq!(toast(&c), "Colours of Candy");
    assert_eq!((after.effect.kind(), after.name.as_str()), (Wave, "Desk"));
    assert_ne!(after.effect.colors(), layer.effect.colors());
    // A mood, and a search that finds nothing in it.
    go(&c.window, Screen::Picker);
    settle();
    ui(&c).invoke_pick_tab(PRESETS);
    let all = cards(&c).len();
    ui(&c).invoke_pick_chip(1);
    settle();
    assert!(!cards(&c).is_empty() && cards(&c).len() < all);
}

#[test]
fn in_my_colours() {
    let mut layer = of(Wave);
    let mine = vec![Rgb::new(255, 120, 40), Rgb::new(255, 60, 160)];
    *layer.effect.colors_mut().unwrap() = mine.clone();
    let c = look(vec![layer]);
    assert_eq!(ui(&c).get_switch(), "In my colours");
    ui(&c).invoke_toggle_switch();
    settle();
    shot_both("app-picker-mine", &c.window);
    choose(&c, "Ripple");
    assert_eq!(c.draft().layers[0].effect.colors(), Some(&mine[..]));
    // Painted keys have no colours to give.
    let c = Ctx::on(Screen::Picker);
    assert_eq!(ui(&c).get_switch(), "");
}

#[test]
fn a_scene_is_a_layer_like_any_other() {
    let scenes: Vec<_> = effect_list::all()
        .into_iter()
        .filter(|e| matches!(e.kind, EffectKind::Scene(_)))
        .collect();
    let c = Ctx::on(Screen::Layers);
    // Added, saved and loaded again; at most 16 fit into a look.
    for scene in scenes.iter().take(6) {
        add(&c);
        choose(&c, scene.name);
        assert!(kinds(&c.draft()).contains(&scene.kind), "{}", scene.name);
    }
    c.pump();
    ctrl(&c.window, "s");
    c.pump();
    let id = c.draft().id.clone();
    let saved = c.fake.borrow().saved(&id).unwrap().clone();
    assert_eq!(saved.layers, c.draft().layers);
    assert_eq!(saved.layers.len(), 8);
    for scene in &scenes {
        // The file of a look, which is what an export writes too.
        let mut one = saved.clone();
        one.layers = vec![of(scene.kind)];
        let json = ProfileFile::from_profile(&one).to_json().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap()["schema"],
            4
        );
        assert_eq!(ProfileFile::parse(id.clone(), &json).unwrap(), one);
    }
    c.app.handle(c.fake.borrow().active_event());
    c.pump();
    assert_eq!(c.draft().layers, saved.layers, "loaded again");
    // As a preset it comes back in Yours, for this layer and as a new one.
    let scene = c.draft().layers.iter().position(|l| {
        let first: EffectKind = l.effect.kind();
        first == scenes[0].kind
    });
    go(&c.window, Screen::Layers);
    settle();
    let layers = c.window.global::<LayersUi<'_>>();
    layers.invoke_choose(scene.unwrap() as i32);
    layers.invoke_picked(2);
    layers.set_save_text("Night drive".into());
    settle();
    press_key(&c.window, Key::Return);
    add(&c);
    ui(&c).invoke_pick_tab(YOURS);
    settle();
    choose(&c, "Night drive");
    let draft = c.draft();
    assert_eq!(draft.layers.len(), 9);
    let added = draft.layers.iter().find(|l| l.name == "Night drive");
    assert_eq!(added.unwrap().effect.kind(), scenes[0].kind);
}

#[test]
fn yours() {
    let c = Ctx::on(Screen::Picker);
    ui(&c).invoke_pick_tab(YOURS);
    settle();
    assert_eq!(ui(&c).get_none_title(), "No presets of your own yet");
    assert_eq!(ui(&c).get_chips().row_count(), 0);
    shot_both("app-picker-yours-empty", &c.window);

    let c = look(vec![of(Wave)]);
    let mut keys = of(Breathing);
    keys.mask = Some([KeyId::KeyW, KeyId::KeyA, KeyId::KeyS, KeyId::KeyD].into());
    own_preset(&c, "Movement keys", &keys);
    own_preset(&c, "A very long name of a preset I made", &of(Fade));
    let sky = effect_list::all()
        .into_iter()
        .find(|e| e.group == effect_list::Group::Sky);
    own_preset(&c, "Sky", &of(sky.unwrap().kind));
    std::fs::write(c.host.presets().join("broken.json"), "{").unwrap();
    // The folder is read when the presets open.
    go(&c.window, Screen::Presets);
    c.pump();
    go(&c.window, Screen::Picker);
    settle();
    ui(&c).invoke_pick_tab(YOURS);
    settle();
    assert_eq!(cards(&c).len(), 3, "a file that cannot be read is no card");
    shot_both("app-picker-yours", &c.window);
    choose(&c, "Movement keys");
    let layer = c.draft().layers[0].clone();
    assert_eq!(layer.effect.kind(), Breathing);
    assert_eq!(layer.mask, None, "the layer keeps its own keys");
    assert_eq!(layer.name, "Movement keys");
    // As a new layer it brings its keys.
    add(&c);
    ui(&c).invoke_pick_tab(YOURS);
    settle();
    choose(&c, "Movement keys");
    assert_eq!(c.draft().layers[0].mask, keys.mask);
}
#[test]
fn pictures() {
    let c = look(vec![of(Wave), of(Static)]);
    shot_both("app-picker", &c.window);
    resize(900, 600);
    shot_both("app-picker-900", &c.window);
    resize(1100, 700);
    ui(&c).set_place(-1000.0);
    shot("app-picker-scrolled");
    add(&c);
    shot_both("app-picker-add", &c.window);
    resize(1100, 2500);
    shot("app-picker-sheet");
}

#[test]
fn the_picker_shows_no_keyboard_and_needs_no_frames() {
    let c = Ctx::on(Screen::Layers);
    go(&c.window, Screen::Picker);
    let log = c.pump();
    assert!(
        log.contains(&Request::Unsubscribe(Topic::Preview)),
        "{log:?}"
    );
}
