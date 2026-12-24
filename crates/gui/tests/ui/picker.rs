//! The effect picker.

use crate::support::{
    click, ctrl,
    daemon::{Ctx, devices, kinds},
    error, go, nav, press_key, press_text, resize, settle, shell, shot, shot_both,
};
use gui::{CoverGroup, LayersUi, PickerCard, PickerUi, Screen, effect_list, roles};
use led_core::{
    EffectKind, EffectSpec, KeyId, Layer, Profile, Rgb, Role,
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

/// The page of `role`, by its chip.
fn page(c: &Ctx, role: Role) {
    let chip = roles::ALL.iter().position(|r| *r == role).unwrap();
    ui(c).invoke_pick_chip(chip as i32);
    settle();
}

/// The effect with this name, from the page it is on.
fn choose_effect(c: &Ctx, name: &str) {
    let effect = effect_list::all().into_iter().find(|e| e.name == name);
    page(c, effect.unwrap().kind.role());
    choose(c, name);
}

/// The word of the chip that is open.
fn open_page(c: &Ctx) -> String {
    let chip = usize::try_from(ui(c).get_chip()).ok();
    let chip = chip.and_then(|i| ui(c).get_chips().row_data(i));
    chip.map_or(String::new(), |c| c.text.to_string())
}

fn count(role: Role) -> usize {
    let all = effect_list::all().into_iter();
    all.filter(|e| e.kind.role() == role).count()
}

fn screen(c: &Ctx) -> Screen {
    nav(&c.window).get_screen()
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
    // The second card of the first row.
    click(&c.window, (330.0, 285.0));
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
    choose_effect(&c, "Breathing");
    assert_eq!(screen(&c), Screen::Customise);
    assert_eq!(toast(&c), "Layer added");
    assert_eq!(
        kinds(&c.draft()),
        [Paint, Breathing, Wave],
        "a base goes right over the base"
    );
    add(&c);
    choose_effect(&c, "Ripple");
    assert_eq!(kinds(&c.draft()), [Paint, Ripple, Breathing, Wave]);
    c.pump();
    // It is the chosen one: its colour is what the colour picker changes.
    let color = |p: &Profile| p.layers[1].effect.colors().unwrap()[0];
    let first = color(&c.draft());
    let customise = c.window.global::<gui::CustomiseUi>();
    customise.invoke_colour_edited(280.0, 1.0, 1.0);
    c.pump();
    assert_ne!(color(&c.draft()), first);
    // Undo of the last one only.
    add(&c);
    choose_effect(&c, "Key fade");
    undo(&c);
    assert_eq!(kinds(&c.draft()), [Paint, Ripple, Breathing, Wave]);
    // Opened from Customise it changes the layer again.
    go(&c.window, Screen::Picker);
    settle();
    assert_eq!(ui(&c).get_title(), "Choose an effect");
}

#[test]
fn a_look_takes_sixteen_layers() {
    let c = look(vec![of(Wave); 15]);
    add(&c);
    choose_effect(&c, "Still");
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
fn a_page_for_each_role_and_a_search_over_all_of_them() {
    let c = Ctx::on(Screen::Picker);
    let words: Vec<String> = (ui(&c).get_chips().iter())
        .map(|chip| chip.text.to_string())
        .collect();
    assert_eq!(words, ["Base", "Animated", "Reactive", "Painted"]);
    assert_eq!(open_page(&c), "Painted", "the layer is painted keys");
    for role in roles::ALL {
        page(&c, role);
        let cards = cards(&c);
        assert_eq!(cards.len(), count(role));
        let word = roles::word(roles::of(role));
        assert!(cards.iter().all(|card| card.role == word));
        assert_eq!(ui(&c).get_groups().row_count(), 1);
        shot_both(&format!("app-picker-{}", word.to_lowercase()), &c.window);
    }
    // By hand: a click into the field, then letters.
    click(&c.window, (960.0, 83.0));
    for letter in ["w", "a", "t", "e", "r"] {
        press_text(&c.window, letter);
    }
    assert!(ui(&c).get_groups().row_count() > 1);
    assert_eq!(ui(&c).get_chip(), -1, "it looks on every page");
    shot_both("app-picker-search", &c.window);
    press_text(&c.window, "zz");
    assert_eq!(ui(&c).get_none_title(), "Nothing called “waterzz”");
    shot_both("app-picker-none", &c.window);
    ui(&c).invoke_show_all();
    settle();
    assert_eq!(ui(&c).get_search(), "");
    assert_eq!(cards(&c).len(), count(Role::Painted), "the page it left");
    // A chip ends the search.
    ui(&c).set_search("fire".into());
    ui(&c).invoke_searched();
    page(&c, Role::Reactive);
    assert_eq!(ui(&c).get_search(), "");
    assert_eq!(cards(&c).len(), count(Role::Reactive));
    // Esc empties the field first, then leaves.
    click(&c.window, (960.0, 83.0));
    press_text(&c.window, "w");
    press_key(&c.window, Key::Escape);
    assert_eq!(screen(&c), Screen::Picker);
    assert_eq!(cards(&c).len(), count(Role::Reactive));
    press_key(&c.window, Key::Escape);
    assert_eq!(screen(&c), Screen::Customise);
}

#[test]
fn it_opens_on_what_the_layer_is_or_the_look_lacks() {
    let drift = EffectKind::Scene(led_core::Scene::Fireflies);
    for (layers, word) in [
        (&[Ripple, Static][..], "Reactive"),
        (&[drift, Static], "Animated"),
        (&[Wave], "Base"),
    ] {
        let c = look(layers.iter().map(|&k| of(k)).collect());
        assert_eq!(open_page(&c), word);
        let now = cards(&c).iter().position(|card| card.chosen).unwrap();
        assert_eq!(ui(&c).get_stop(), now as i32, "the effect it has");
    }
    for (layers, word) in [
        (&[][..], "Base"),
        (&[Ripple], "Base"),
        (&[Wave], "Animated"),
        (&[drift, Wave], "Reactive"),
    ] {
        let c = look(layers.iter().map(|&k| of(k)).collect());
        add(&c);
        assert_eq!(open_page(&c), word, "{layers:?}");
    }
}

#[test]
fn arrows_walk_through_the_cards_and_enter_chooses() {
    let c = look(vec![of(Breathing), of(Wave)]);
    // It starts on the effect of the layer, the second one.
    assert_eq!(ui(&c).get_stop(), 1);
    press_key(&c.window, Key::RightArrow);
    assert_eq!(ui(&c).get_stop(), 2);
    press_key(&c.window, Key::DownArrow);
    assert_eq!(ui(&c).get_stop(), 7);
    press_key(&c.window, Key::UpArrow);
    assert_eq!(ui(&c).get_stop(), 2);
    // What has the focus is in view.
    press_key(&c.window, Key::End);
    assert_eq!(ui(&c).get_stop(), cards(&c).len() as i32 - 1);
    assert!(ui(&c).get_place() < -50.0);
    shot("app-picker-end");
    press_key(&c.window, Key::Home);
    assert_eq!(ui(&c).get_place(), 0.0);
    // Back over "In my colours" to the chips, and to the next page: Tab comes down to its first card.
    press_key(&c.window, Key::Backtab);
    press_key(&c.window, Key::Backtab);
    press_key(&c.window, Key::RightArrow);
    press_text(&c.window, " ");
    assert_eq!(open_page(&c), "Animated");
    press_key(&c.window, Key::Tab);
    press_key(&c.window, Key::Tab);
    press_key(&c.window, Key::Return);
    let mut effects = effect_list::all().into_iter();
    let first = effects.find(|e| e.kind.role() == Role::Animated);
    assert_eq!(kinds(&c.draft()), [first.unwrap().kind, Wave]);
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
    // Every role has a page of presets.
    go(&c.window, Screen::Picker);
    settle();
    ui(&c).invoke_pick_tab(PRESETS);
    settle();
    assert_eq!(ui(&c).get_chips().row_count(), 4);
    for role in roles::ALL {
        page(&c, role);
        assert!(!cards(&c).is_empty(), "{role:?}: no preset");
    }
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
    choose_effect(&c, "Ripple");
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
        choose_effect(&c, scene.name);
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
        let schema = serde_json::from_str::<serde_json::Value>(&json).unwrap()["schema"].as_u64();
        // 5 for a scene made after 1.0.0.
        assert!(matches!(schema, Some(4 | 5)), "{}: {schema:?}", scene.name);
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
    // "Save as a preset".
    layers.invoke_picked(6);
    layers.set_save_text("Night drive".into());
    settle();
    press_key(&c.window, Key::Return);
    add(&c);
    ui(&c).invoke_pick_tab(YOURS);
    page(&c, scenes[0].kind.role());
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
    // Two of the three are a base; the file that cannot be read is no card.
    let names = || -> Vec<String> { cards(&c).iter().map(|p| p.name.to_string()).collect() };
    assert_eq!(names(), ["Movement keys", "Sky"]);
    shot_both("app-picker-yours", &c.window);
    page(&c, Role::Reactive);
    assert_eq!(names(), ["A very long name of a preset I made"]);
    page(&c, Role::Animated);
    assert_eq!(ui(&c).get_none_title(), "No animated presets of your own");
    shot_both("app-picker-yours-none", &c.window);
    // It leads to the effects of that role.
    ui(&c).invoke_show_all();
    settle();
    assert_eq!(ui(&c).get_tab(), EFFECTS);
    assert_eq!(cards(&c).len(), count(Role::Animated));
    ui(&c).invoke_pick_tab(YOURS);
    page(&c, Role::Base);
    choose(&c, "Movement keys");
    let layer = c.draft().layers[0].clone();
    assert_eq!(layer.effect.kind(), Breathing);
    assert_eq!(layer.mask, None, "the layer keeps its own keys");
    assert_eq!(layer.name, "Movement keys");
    // As a new layer it brings its keys.
    add(&c);
    ui(&c).invoke_pick_tab(YOURS);
    page(&c, Role::Base);
    choose(&c, "Movement keys");
    assert_eq!(c.draft().layers[0].mask, keys.mask);
}

/// The page stays quick with every preset in it: only the cards near the view exist, and the arrows still reach all.
#[test]
fn a_long_page_makes_only_the_cards_near_the_view() {
    let c = look(vec![of(Ripple), of(Static)]);
    ui(&c).invoke_pick_tab(PRESETS);
    page(&c, Role::Reactive);
    let all = cards(&c).len();
    assert!(all > 40, "{all} cards");
    let in_view = || c.app.covers_held(CoverGroup::Picker).0;
    let near = 7 * 5;
    assert!((1..=near).contains(&in_view()), "{} at the top", in_view());
    shot("app-picker-long-dark");
    // Far down, past cards that do not exist yet.
    ui(&c).set_called(0);
    settle();
    press_key(&c.window, Key::End);
    assert_eq!(ui(&c).get_stop(), all as i32 - 1);
    assert!(ui(&c).get_place() < -500.0);
    assert!((1..=near).contains(&in_view()), "{} at the end", in_view());
    let held = c.app.covers_held(CoverGroup::Picker).1;
    assert!(held <= near, "{held} pictures kept");
    shot("app-picker-long-end-dark");
    press_key(&c.window, Key::Home);
    assert_eq!((ui(&c).get_stop(), ui(&c).get_place()), (0, 0.0));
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
