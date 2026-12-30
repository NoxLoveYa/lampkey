//! Keyboards and preset files for the tests of the presets.

use std::rc::Rc;

use gui::{PresetCard, PresetsUi, Screen};
use led_core::Layout;
use slint::{ComponentHandle, Model as _};

use crate::support::{
    StubHost,
    daemon::{Ctx, devices},
};

pub fn board(id: &str) -> Layout {
    provider_wooting::models::load_layout(&format!("wooting/{id}")).expect("a layout of the repo")
}

/// The window with the keyboard `id` connected and `files` in the folder of Yours.
pub fn on_board(id: &str, files: &[(&str, &str)]) -> Ctx {
    let host = Rc::new(StubHost::default());
    std::fs::create_dir_all(host.presets()).unwrap();
    for (name, json) in files {
        std::fs::write(host.presets().join(name), json).unwrap();
    }
    let c = Ctx::with_host(host);
    {
        let mut fake = c.fake.borrow_mut();
        fake.layout = board(id);
        fake.devices = devices();
    }
    c.pump();
    c
}

pub fn open(c: &Ctx, key: &str) {
    assert!(c.app.open_preset(key), "no preset {key}");
    c.pump();
}

/// What the segments of the page are, by their place.
pub const SHARED: i32 = 2;
pub const YOURS: i32 = 3;

/// The place of the card called `name`, which is made: only those near the view are.
pub fn card(c: &Ctx, name: &str) -> i32 {
    let names = c.app.preset_card_names();
    let at = names.iter().position(|n| n == name);
    let at = at.unwrap_or_else(|| panic!("no card {name}: {names:?}")) as i32;
    let ui = c.window.global::<PresetsUi>();
    ui.invoke_view(0, 24.max(at + 1), ui.get_stop());
    at
}

pub fn card_of(c: &Ctx, name: &str) -> PresetCard {
    let at = card(c, name);
    let cards = c.window.global::<PresetsUi>().get_cards();
    cards.iter().find(|card| card.at == at).expect("it is made")
}

pub fn card_line(c: &Ctx, name: &str) -> String {
    card_of(c, name).line.to_string()
}

pub fn search(c: &Ctx, text: &str) {
    let ui = c.window.global::<PresetsUi>();
    ui.set_search(text.into());
    ui.invoke_searched(text.into());
}

/// The picture of card `i` of the wall at 1100 x 700, and its button.
pub fn picture_at(i: usize) -> (f32, f32) {
    let (column, row) = ((i % 4) as f32, (i / 4) as f32);
    (160.0 + 259.0 * column, 265.0 + 194.0 * row)
}
pub fn button_at(i: usize) -> (f32, f32) {
    let (x, y) = picture_at(i);
    (x + 100.0, y + 92.0)
}

pub fn go_to(c: &Ctx, screen: Screen) {
    crate::support::go(&c.window, screen);
    c.pump();
}

/// Made on a full-size board: 13 of its painted keys are not on a 60 % one.
pub const STUDIO: (&str, &str) = (
    "studio-keys.json",
    r##"{ "schema": 2, "kind": "profile", "name": "Studio keys",
  "meta": { "author": "kiko", "description": "Shortcut keys in amber over a slow blue tide.",
            "tags": ["calm", "cool"], "app": "0.1.0" },
  "layout": { "id": "wooting/two-he-iso", "name": "Wooting Two HE (ISO)" },
  "brightness": 1.0,
  "layers": [
    { "effect": { "type": "paint", "keys": {
      "F1": "#ffb020", "F2": "#ffb020", "F3": "#ffb020", "F4": "#ffb020", "F5": "#ffb020", "F6": "#ffb020",
      "ArrowUp": "#ffd98a", "ArrowDown": "#ffd98a", "ArrowLeft": "#ffd98a", "ArrowRight": "#ffd98a",
      "Delete": "#ffd98a", "Home": "#ffd98a", "End": "#ffd98a",
      "KeyZ": "#ff7a45", "KeyX": "#ff7a45", "KeyC": "#ff7a45", "KeyV": "#ff7a45", "ControlLeft": "#ff7a45" } } },
    { "effect": { "type": "wave", "speed": 0.3, "direction": "right", "colors": ["#0b2a6b", "#19b5e6", "#e8ffff"] } }
  ] }"##,
);

pub const LONG: (&str, &str) = (
    "long.json",
    r##"{ "schema": 2, "kind": "effect", "name": "A very long preset name that nobody would ever type twice, maybe",
  "meta": { "description": "One long sentence that says a lot about a colour that breathes, about where it comes from and about what it is good for.",
            "tags": ["warm", "calm", "cool", "pastel"] },
  "brightness": 1.0,
  "layers": [ { "effect": { "type": "breathing", "speed": 0.4,
    "colors": ["#ff7a45", "#7a3dff", "#00c2a8", "#ffd23f", "#ff3b6a", "#3d7bff", "#9bff5c", "#ff9a3d", "#c33dff"] } } ] }"##,
);

pub const JUNK: (&str, &str) = ("junk.json", "{ not json");
pub const FUTURE: (&str, &str) = (
    "future.json",
    r#"{ "schema": 99, "name": "Future", "layers": [] }"#,
);

/// A reactive layer alone.
pub const SPARK: (&str, &str) = (
    "spark.json",
    r##"{ "schema": 2, "kind": "effect", "name": "Spark", "brightness": 1.0,
  "layers": [ { "effect": { "type": "ripple", "speed": 1.0, "colors": ["#ffd23f", "#ff3b1f"] } } ] }"##,
);

/// One layer of every role.
pub const STACK: (&str, &str) = (
    "reef.json",
    r##"{ "schema": 2, "kind": "profile", "name": "Reef", "brightness": 1.0,
  "layers": [
    { "effect": { "type": "paint", "keys": { "Escape": "#ff5a4a" } } },
    { "name": "Bubble rings", "effect": { "type": "ripple", "speed": 1.0, "colors": ["#e8ffff", "#19b5e6"] } },
    { "effect": { "type": "scene", "scene": "fireflies", "speed": 1.0, "colors": ["#ffd98a"] } },
    { "effect": { "type": "wave", "speed": 0.3, "direction": "right", "colors": ["#0b2a6b", "#117a9e"] } }
  ] }"##,
);
