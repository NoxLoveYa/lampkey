//! Every shared widget in both themes and two scales (`sheet.slint`), to look at beside the mockup, and what they do
//! with the pointer and the keys.

use gui::draw::{Cover, Crop, Framing, Style};
use led_core::{EffectKind, EffectSpec, Layer};
use slint::platform::Key;

use crate::support::{
    click, move_to, open_other, press_key, press_text, render, set_scale, settle, shot,
};

include!(concat!(env!("OUT_DIR"), "/nuk_slint.rs"));

nuk_slint! {
    export { Sheet } from "sheet.slint";
    export { StageSample, PageSample } from "samples.slint";
}

const SIZE: (u32, u32) = (1560, 1100);

fn open() -> Sheet {
    let sheet = open_other(Sheet::new, SIZE.0, SIZE.1);
    settle();
    sheet
}

/// Pictures for the cards as the covers of the app are drawn.
fn dress(sheet: &Sheet, dark: bool, scale: f32) {
    let layout = gui::sample::ansi_60(false);
    let layers = [Layer::new(EffectSpec::default_for(EffectKind::Wave))];
    let px = |w: f32, h: f32| ((w * scale).round() as u32, (h * scale).round() as u32);
    let still = |size, framing| {
        Cover::new(
            &layout,
            &layers,
            size,
            framing,
            Style::card(dark, scale, 12.0),
        )
        .still()
    };
    sheet.set_cover(still(px(164.0, 84.0), Framing::Full));
    sheet.set_large(still(px(270.0, 172.0), Framing::CloseUp(Crop::TopLeft)));
}

#[test]
fn every_widget_in_both_themes_and_scales() {
    let sheet = open();
    for scale in [1.0, 1.5] {
        set_scale(scale);
        for (dark, theme) in [(true, "dark"), (false, "light")] {
            sheet.set_dark(dark);
            dress(&sheet, dark, scale);
            shot(&format!("widgets-{theme}-at-{scale}"));
            // The menu of the first card and a dialog, over the rest.
            click(&sheet, (650.0, 52.0));
            shot(&format!("widgets-{theme}-at-{scale}-menu"));
            press_key(&sheet, Key::Escape);
            sheet.set_dialog_open(true);
            shot(&format!("widgets-{theme}-at-{scale}-dialog"));
            press_key(&sheet, Key::Escape);
            assert!(!sheet.get_dialog_open(), "Esc cancels");
        }
    }
}

#[test]
fn widgets_answer_the_pointer_and_the_keys() {
    let sheet = open();
    let log = || {
        let log = sheet.get_log().to_string();
        sheet.set_log("".into());
        log
    };
    // A menu: a row by pointer; by keys, past the rows that are off; Esc picks nothing.
    click(&sheet, (650.0, 52.0));
    render();
    press_key(&sheet, Key::DownArrow);
    press_text(&sheet, "\n");
    assert_eq!(log(), "menu1;");
    click(&sheet, (650.0, 52.0));
    for _ in 0..4 {
        press_key(&sheet, Key::DownArrow);
    }
    press_text(&sheet, "\n");
    assert_eq!(log(), "menu2;", "Delete is off, so the last row is Export");
    click(&sheet, (650.0, 52.0));
    press_key(&sheet, Key::Escape);
    assert_eq!(log(), "");

    // The search says every change; Esc empties it.
    click(&sheet, (800.0, 52.0));
    press_text(&sheet, "a");
    press_key(&sheet, Key::Escape);
    assert_eq!(log(), "search=a;search=;");

    // Cards are one stop with arrows; Enter is a click.
    click(&sheet, (675.0, 450.0));
    press_key(&sheet, Key::RightArrow);
    press_text(&sheet, "\n");
    assert_eq!(log(), "card0;card1;");

    // A dialog: Enter in its field is the main button, and the focus comes back.
    click(&sheet, (960.0, 52.0));
    assert!(sheet.get_dialog_open());
    press_text(&sheet, "\n");
    assert_eq!(log(), "accepted;");
    press_text(&sheet, "\n");
    assert!(
        sheet.get_dialog_open(),
        "the button that opened it has the focus again"
    );
    press_key(&sheet, Key::Escape);
    assert_eq!(log(), "cancelled;");

    // Only the button of a toast takes the pointer.
    move_to(&sheet, 700.0, 966.0);
    click(&sheet, (700.0, 966.0));
    assert_eq!(log(), "");
    click(&sheet, (815.0, 966.0));
    assert_eq!(log(), "undo;");
}

#[test]
fn a_stage_screen_as_the_areas_build_it() {
    let view = open_other(StageSample::new, 1100, 700);
    settle();
    let log = || {
        let log = view.get_log().to_string();
        view.set_log("".into());
        log
    };
    // The start focus is where `entered` put it.
    press_key(&view, Key::RightArrow);
    press_text(&view, "\n");
    assert_eq!(log(), "view1;");
    // Tab goes from one row to the next, and each is one stop.
    press_text(&view, "\t");
    press_key(&view, Key::RightArrow);
    press_text(&view, " ");
    assert_eq!(log(), "set1;");
    click(&view, (80.0, 84.0));
    settle();
    press_text(&view, "\n");
    assert_eq!(log(), "menu0;", "the title is a menu");
    click(&view, (100.0, 119.0));
    click(&view, (1024.0, 82.0));
    assert_eq!(log(), "sub;done;");
    for (dark, theme) in [(true, "dark"), (false, "light")] {
        view.set_dark(dark);
        shot(&format!("sample-stage-{theme}"));
    }
}

#[test]
fn a_page_as_the_areas_build_it() {
    let view = open_other(PageSample::new, 1100, 700);
    settle();
    let log = || {
        let log = view.get_log().to_string();
        view.set_log("".into());
        log
    };
    press_text(&view, "\n");
    assert_eq!(log(), "open0;");
    press_text(&view, "\t");
    press_text(&view, "\n");
    assert_eq!(log(), "use0;", "Tab goes on to the buttons of the card");
    press_key(&view, Key::Backtab);
    for _ in 0..3 {
        press_key(&view, Key::DownArrow);
        settle();
    }
    press_text(&view, "\n");
    assert_eq!(log(), "open9;", "an arrow goes one row down");
    assert!(view.get_place() < 0.0, "and brings the card into view");
    // A shorter list has nothing at that place.
    view.set_count(3);
    settle();
    assert_eq!(view.get_place(), 0.0, "content that fits is at its top");
    view.set_count(12);
    settle();
    for (dark, theme) in [(true, "dark"), (false, "light")] {
        view.set_dark(dark);
        shot(&format!("sample-page-{theme}"));
    }
}
