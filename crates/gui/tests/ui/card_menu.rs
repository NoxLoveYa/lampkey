//! The menu of the card of a look and of a preset. The one of a layer is in `layers/menu.rs`.

use crate::{
    presets::samples::{JUNK, SPARK, YOURS, card, go_to, on_board, picture_at},
    support::{
        choose, click,
        daemon::{Ctx, pid},
        go, menu_of, menu_rows, menu_texts, nav, press_key, press_text, resize, right_click,
        settle, shell, shot_both, wheel,
    },
};
use gui::{CardMenu, LookDialog, LooksUi, PresetUi, PresetsUi, Screen, app::LookState};
use led_core::{ipc::Request, preset::Preset, profile::PROFILE_JSON_LIMIT};
use slint::{ComponentHandle, platform::Key};

/// The picture of card `i` of a page of large cards, from `top` on.
fn large(i: usize, top: f32) -> (f32, f32) {
    (203.0 + 347.0 * i as f32, top + 80.0)
}

const LOOKS: f32 = 160.0;

/// Card `i` of the strip of Lighting; from the fourth on they are presets.
fn strip(i: usize) -> (f32, f32) {
    let gap = if i > 2 { 18.0 } else { 0.0 };
    (122.0 + 178.0 * i as f32 + gap, 594.0)
}

fn switches(log: &[Request]) -> bool {
    let switch = |r: &Request| {
        matches!(
            r,
            Request::SetActiveProfile { .. } | Request::PreviewProfile(_)
        )
    };
    log.iter().any(switch)
}

#[test]
fn a_look_is_renamed_and_deleted_without_going_on_the_keyboard() {
    let c = Ctx::on(Screen::Looks);
    let ui = c.window.global::<LooksUi>();
    let night = [
        "Use",
        "Customise",
        "Rename",
        "Duplicate",
        "Share",
        "Save as a preset",
        "Export",
        "Delete",
    ];
    right_click(&c.window, large(1, LOOKS));
    assert_eq!(menu_of(&c.window), Some(1));
    assert_eq!(menu_texts(&c.window), night);
    let menu = c.window.global::<CardMenu>();
    assert_eq!(menu.get_name(), "More for Night");
    shot_both("card-menu-look", &c.window);
    choose(&c.window, "Rename");
    assert_eq!(ui.get_dialog(), LookDialog::Rename);
    for letter in ["B", "e", "d"] {
        press_text(&c.window, letter);
    }
    press_key(&c.window, Key::Return);
    let log = c.pump();
    let renamed = Request::RenameProfile {
        id: pid("night"),
        name: "Bed".into(),
    };
    assert!(log.contains(&renamed) && !switches(&log), "{log:?}");
    // It is the first one now. The words and the button are the card too.
    for at in [(100.0, 344.0), (307.0, 356.0)] {
        right_click(&c.window, at);
        assert_eq!(menu.get_name(), "More for Bed");
        assert_eq!(menu_of(&c.window), Some(0));
    }
    choose(&c.window, "Delete");
    assert_eq!(ui.get_dialog(), LookDialog::Delete);
    press_key(&c.window, Key::Return);
    let log = c.pump();
    assert!(!switches(&log), "{log:?}");
    assert_eq!(c.app.profile_names(), ["Gaming", "Work"]);
    assert_eq!(c.app.look_head().id, Some(pid("gaming")));
}

#[test]
fn the_strip_has_the_same_menus() {
    let c = Ctx::on(Screen::Lighting);
    // The look on the keyboard needs no "Use".
    right_click(&c.window, strip(0));
    assert_eq!(menu_texts(&c.window)[..2], ["Customise", "Rename"]);
    right_click(&c.window, strip(1));
    shot_both("card-menu-look-strip", &c.window);
    choose(&c.window, "Duplicate");
    let log = c.pump();
    assert!(!switches(&log), "{log:?}");
    assert!(c.app.profile_names().contains(&"Night copy".to_string()));
    right_click(&c.window, strip(1));
    choose(&c.window, "Customise");
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Customise);
    assert_eq!(c.app.look_head().name, "Night");
}

#[test]
fn a_preset_of_the_strip() {
    let c = Ctx::on(Screen::Lighting);
    let built_in = [
        "Use",
        "See it",
        "Save to My looks",
        "Add as a layer",
        "Export",
    ];
    right_click(&c.window, strip(4));
    assert_eq!(menu_texts(&c.window), built_in);
    shot_both("card-menu-preset-strip", &c.window);
    choose(&c.window, "See it");
    assert_eq!(nav(&c.window).get_screen(), Screen::Preset);
    assert_eq!(c.window.global::<PresetUi>().get_title(), "Aurora");
    press_key(&c.window, Key::Escape);
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Lighting);

    right_click(&c.window, strip(4));
    choose(&c.window, "Save to My looks");
    let log = c.pump();
    assert!(!switches(&log), "{log:?}");
    assert!(c.app.profile_names().contains(&"Aurora".to_string()));
    assert_eq!(c.app.look_head().name, "Gaming");
}

#[test]
fn the_last_card_of_the_strip_has_none() {
    let c = Ctx::on(Screen::Lighting);
    right_click(&c.window, strip(0));
    press_key(&c.window, Key::Escape);
    press_key(&c.window, Key::End);
    settle();
    press_key(&c.window, Key::Menu);
    // "All presets" is no look: it does not open the menu of the first one.
    assert_eq!(menu_of(&c.window), None);
}

#[test]
fn a_preset_of_the_page() {
    let c = on_board("60he-plus-ansi", &[SPARK, JUNK]);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    // After your own two, which are new.
    right_click(&c.window, picture_at(2));
    assert_eq!(menu_of(&c.window), Some(2));
    shot_both("card-menu-preset", &c.window);
    choose(&c.window, "Use");
    c.pump();
    assert!(matches!(c.app.look_head().state, LookState::Preset { .. }));
    assert_eq!(c.app.look_head().name, c.app.preset_card_names()[2]);
    assert_eq!(nav(&c.window).get_screen(), Screen::Presets);
    right_click(&c.window, picture_at(2));
    assert_eq!(menu_texts(&c.window)[0], "Customise");
    press_key(&c.window, Key::Escape);

    // Your own ones can be renamed and deleted; a file that can't be read can only go.
    ui.invoke_whose_picked(YOURS);
    settle();
    let at = |name: &str| picture_at(card(&c, name) as usize);
    right_click(&c.window, at("junk.json"));
    assert_eq!(menu_texts(&c.window), ["Delete"]);
    right_click(&c.window, at("Spark"));
    let texts = menu_texts(&c.window);
    assert_eq!(texts[texts.len() - 3..], ["Export", "Rename", "Delete"]);
    assert!(menu_rows(&c.window).last().unwrap().gap);
    shot_both("card-menu-preset-own", &c.window);
    choose(&c.window, "Rename");
    assert!(ui.get_rename_open());
    assert_eq!(ui.get_rename_text(), "Spark");
    press_key(&c.window, Key::Escape);
    right_click(&c.window, at("Spark"));
    choose(&c.window, "Delete");
    assert!(ui.get_delete_open());
    ui.invoke_delete_done();
    c.pump();
    assert_eq!(c.app.preset_card_names(), ["junk.json"]);
}

/// The two steps of a turn in the app: the kit's hook counts it, then Slint hands it to the window.
#[test]
fn a_turn_of_the_wheel_closes_the_menu_and_scrolls_the_page() {
    let c = Ctx::on(Screen::Looks);
    resize(900, 600);
    go(&c.window, Screen::Presets);
    c.pump();
    let at = (350.0, 240.0);
    right_click(&c.window, at);
    let before = menu_of(&c.window).expect("a card is there");
    let shell = shell(&c.window);
    shell.set_wheels(shell.get_wheels() + 1);
    // Four rows.
    wheel(&c.window, -664.0);
    assert_eq!(menu_of(&c.window), None);
    right_click(&c.window, at);
    let after = menu_of(&c.window).expect("another card is there");
    assert!(after > before, "the same turn scrolls: {before} {after}");
}
#[test]
fn a_menu_low_on_the_page_opens_upwards() {
    let c = Ctx::on(Screen::Looks);
    resize(900, 600);
    go(&c.window, Screen::Presets);
    c.pump();
    let low = (740.0, 560.0);
    right_click(&c.window, low);
    let index = menu_of(&c.window).expect("a card is there");
    let out = c.files().join("out.json");
    *c.host.save_to.borrow_mut() = Some(out.clone());
    // It ends at the pointer, with "Export".
    click(&c.window, (low.0 - 60.0, low.1 - 25.0));
    assert_eq!(menu_of(&c.window), None);
    let json = std::fs::read_to_string(&out).expect("the file");
    let preset = Preset::parse(&json, PROFILE_JSON_LIMIT).unwrap();
    assert_eq!(preset.name, c.app.preset_card_names()[index as usize]);
}
