//! The menu of a layer: a right click on its card.

use super::*;
use crate::support::{choose, menu_of, menu_rows, menu_texts, press_with, right_click};
use gui::{CardMenu, CustomiseUi, KeysUi, MenuRow};

const ALL: [&str; 10] = [
    "Edit layer",
    "Change effect",
    "Keys of this layer",
    "Hide",
    "Rename",
    "Duplicate",
    "Save as a preset",
    "Move up",
    "Move down",
    "Delete",
];

fn row(c: &Ctx, text: &str) -> MenuRow {
    let row = menu_rows(&c.window).into_iter().find(|r| r.text == text);
    row.unwrap_or_else(|| panic!("no row {text}"))
}

/// Why the rows that can't be chosen can't.
fn why_not(c: &Ctx) -> Vec<(String, String)> {
    let rows = menu_rows(&c.window).into_iter().filter(|r| r.disabled);
    rows.map(|r| (r.text.into(), r.tip.into())).collect()
}

#[test]
fn a_right_click_opens_the_menu_and_does_nothing_else() {
    let c = look(of(&[Fade, Ripple, Wave]));
    c.pump();
    right_click(&c.window, at(1));
    assert_eq!(menu_of(&c.window), Some(1));
    assert_eq!(menu_texts(&c.window), ALL);
    let menu = c.window.global::<CardMenu>();
    assert_eq!(menu.get_name(), "More for Ripple");
    assert!(why_not(&c).is_empty());
    assert_eq!(chosen(&c), 0, "it does not choose the card");
    assert_eq!(shell(&c.window).get_screen(), Screen::Layers);
    // Nor on the chosen one, where a click opens Customise. The menu goes from one card to the other.
    right_click(&c.window, at(0));
    assert_eq!(menu_of(&c.window), Some(0));
    assert_eq!(menu.get_name(), "More for Key fade");
    assert_eq!(shell(&c.window).get_screen(), Screen::Layers);
    // Its eye is a part of the card.
    right_click(&c.window, (181.0 + 172.0, 660.0));
    assert_eq!(menu_of(&c.window), Some(1));
    // A click beside it only closes it, also on the chosen card.
    click(&c.window, at(0));
    assert_eq!(menu_of(&c.window), None);
    assert_eq!(shell(&c.window).get_screen(), Screen::Layers);
    assert_eq!(chosen(&c), 0);
    assert!(Ctx::previews(&c.pump()).is_empty());
    assert_eq!(kinds(&c.draft()), [Fade, Ripple, Wave]);
}

#[test]
fn every_row_is_about_the_card_under_the_pointer() {
    let start = [Fade, Ripple, Breathing, Wave];
    let after = |text: &str| {
        let c = look(of(&start));
        right_click(&c.window, at(2));
        choose(&c.window, text);
        c
    };
    let c = after("Edit layer");
    assert_eq!(shell(&c.window).get_screen(), Screen::Customise);
    assert_eq!(c.window.global::<CustomiseUi>().get_sub(), "Breathing");
    let c = after("Change effect");
    assert_eq!(shell(&c.window).get_screen(), Screen::Picker);
    let picker = c.window.global::<gui::PickerUi>();
    let spectrum = picker
        .get_cards()
        .iter()
        .position(|k| k.name == "Colour cycle");
    picker.invoke_choose(spectrum.expect("the card") as i32);
    settle();
    assert_eq!(kinds(&c.draft()), [Fade, Ripple, Spectrum, Wave]);
    let c = after("Keys of this layer");
    assert_eq!(shell(&c.window).get_screen(), Screen::Keys);
    assert_eq!(c.window.global::<KeysUi>().get_title(), "Keys of Breathing");

    let c = after("Hide");
    let shown: Vec<bool> = c.draft().layers.iter().map(|l| l.enabled).collect();
    assert_eq!(shown, [true, true, false, true]);
    right_click(&c.window, at(2));
    choose(&c.window, "Show");
    assert!(c.draft().layers[2].enabled);

    let c = after("Rename");
    assert!(ui(&c).get_rename_open());
    ui(&c).set_rename_text("Glow".into());
    press_key(&c.window, Key::Return);
    let names: Vec<String> = c.draft().layers.iter().map(|l| l.name.clone()).collect();
    assert_eq!(names, ["", "", "Glow", ""]);
    let c = after("Duplicate");
    assert_eq!(
        kinds(&c.draft()),
        [Fade, Ripple, Breathing, Breathing, Wave]
    );
    let c = after("Save as a preset");
    assert!(ui(&c).get_save_open());
    assert_eq!(ui(&c).get_save_text(), "Breathing");
    let c = after("Move up");
    assert_eq!(kinds(&c.draft()), [Fade, Breathing, Ripple, Wave]);
    let c = after("Move down");
    assert_eq!(kinds(&c.draft()), [Fade, Ripple, Wave, Breathing]);
    let c = after("Delete");
    assert_eq!(kinds(&c.draft()), [Fade, Ripple, Wave]);
    assert_eq!(toast(&c), "Breathing deleted");
    undo(&c);
    assert_eq!(kinds(&c.draft()), start);
}

#[test]
fn what_cannot_be_done_says_why() {
    let said = |c: &Ctx| why_not(c);
    let is = |list: &[(&str, &str)]| -> Vec<(String, String)> {
        list.iter().map(|&(a, b)| (a.into(), b.into())).collect()
    };
    let up = ("Move up", "It lies on top already");
    let down = ("Move down", "It is the lowest already");
    let c = look(of(&[Wave]));
    right_click(&c.window, at(0));
    assert_eq!(
        said(&c),
        is(&[up, down, ("Delete", "A look needs one layer")])
    );
    // A click on such a row does nothing. It is the lowest one of the menu, which ends at the pointer.
    click(&c.window, (at(0).0 + 40.0, at(0).1 - 25.0));
    assert_eq!(c.draft().layers.len(), 1);

    let c = look(many(16));
    right_click(&c.window, low(3));
    let full = ("Duplicate", "A look has at most 16 layers");
    assert_eq!(said(&c), is(&[full]));
    right_click(&c.window, low(0));
    assert_eq!(said(&c), is(&[full, up]));
    right_click(&c.window, low(15));
    assert_eq!(said(&c), is(&[full, down]));
}

#[test]
fn the_keys_open_it_and_the_focus_comes_back() {
    let c = look(of(&[Fade, Ripple, Breathing, Wave]));
    ui(&c).set_called(1);
    settle();
    press_key(&c.window, Key::Menu);
    assert_eq!(menu_of(&c.window), Some(1));
    press_key(&c.window, Key::Escape);
    assert_eq!(menu_of(&c.window), None);
    assert_eq!(shell(&c.window).get_screen(), Screen::Layers);
    press_key(&c.window, Key::RightArrow);
    press_with(&c.window, Key::Shift, &key(Key::F10));
    assert_eq!(
        menu_of(&c.window),
        Some(2),
        "the focus was on the card again"
    );
    // The rows by their keys: the last one is Delete.
    press_key(&c.window, Key::End);
    press_key(&c.window, Key::Return);
    assert_eq!(kinds(&c.draft()), [Fade, Ripple, Wave]);
    // Also after a right click: the card has the focus, its keys work.
    right_click(&c.window, at(0));
    press_key(&c.window, Key::Escape);
    press_key(&c.window, Key::Delete);
    assert_eq!(kinds(&c.draft()), [Ripple, Wave]);
}

#[test]
fn it_stays_inside_the_window() {
    let c = look(many(16));
    resize(900, 600);
    settle();
    let corner = (850.0, 575.0);
    right_click(&c.window, corner);
    assert_eq!(menu_of(&c.window), Some(15));
    shot_both("card-menu-corner-900x600", &c.window);
    // It ends at the pointer: Delete is left above it.
    click(&c.window, (corner.0 - 100.0, corner.1 - 25.0));
    assert_eq!(menu_of(&c.window), None);
    assert_eq!(c.draft().layers.len(), 15);
}

#[test]
fn a_right_press_during_a_drag_means_nothing() {
    let c = look(of(&[Fade, Ripple, Breathing, Wave]));
    hold(&c, &[at(0), at(1)]);
    right_click(&c.window, at(1));
    assert_eq!((menu_of(&c.window), ui(&c).get_lifted()), (None, 0));
    // The drag goes on, also away from the cards.
    move_to(&c.window, 400.0, 300.0);
    assert_eq!(ui(&c).get_lifted(), 0);
    move_to(&c.window, at(2).0, at(2).1);
    assert_eq!((ui(&c).get_lifted(), ui(&c).get_target()), (0, 2));
    let_go(&c, at(2));
    assert_eq!(ui(&c).get_lifted(), -1);
    assert_eq!(kinds(&c.draft()), [Ripple, Breathing, Fade, Wave]);
    // And the next press is one like any other.
    click(&c.window, at(3));
    assert_eq!(chosen(&c), 3);
}

#[test]
fn beside_the_cards_it_adds_a_layer() {
    let c = look(of(&[Fade, Wave]));
    right_click(&c.window, at(4));
    assert_eq!(menu_of(&c.window), Some(-1));
    assert_eq!(menu_texts(&c.window), ["Add a layer"]);
    choose(&c.window, "Add a layer");
    assert_eq!(shell(&c.window).get_screen(), Screen::Picker);
}

#[test]
fn it_goes_with_its_card() {
    let c = look(of(&[Fade, Ripple, Wave]));
    // Another look comes from the tray.
    right_click(&c.window, at(1));
    c.tray("night");
    assert_eq!(menu_of(&c.window), None);
    // Another screen.
    right_click(&c.window, at(1));
    assert_eq!(menu_of(&c.window), Some(1));
    go(&c.window, Screen::Lighting);
    settle();
    assert_eq!(menu_of(&c.window), None);
}

#[test]
fn pictures() {
    let mut few = of(&[Ripple, Fade, Breathing, Spectrum]);
    few[0].name = "Typing ripple".into();
    few[2].enabled = false;
    let c = look(few);
    preview_here(&c);
    for (w, h, card) in [(900, 600, (380.0, 545.0)), (1600, 900, (700.0, 790.0))] {
        resize(w, h);
        settle();
        right_click(&c.window, card);
        assert!(menu_of(&c.window) > Some(-1), "a card is there");
        press_key(&c.window, Key::DownArrow);
        shot_both(&format!("card-menu-layer-{w}x{h}"), &c.window);
        press_key(&c.window, Key::Escape);
    }
    resize(1100, 700);
    // By the keys it hangs on the card. The first card can't go up.
    ui(&c).set_called(0);
    settle();
    press_key(&c.window, Key::Menu);
    assert!(row(&c, "Move up").disabled);
    shot_both("card-menu-layer-keys", &c.window);
}
