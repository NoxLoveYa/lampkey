//! Presets: the page of cards, what narrows it, and what is done with a preset from there.

pub mod online;
pub mod samples;
mod scrolled;

use crate::support::{
    HEIGHT, WIDTH, choose, click,
    daemon::{kinds, pid},
    error, expire_error, move_to, nav, press_key, press_text, resize, right_click, settle, shell,
    shot, shot_both,
};
use gui::{PresetsShow, PresetsUi, Screen, app::LookState};
use led_core::{
    EffectKind, ipc::Request, preset::Preset, preset_builtin::BUILTIN_COUNT,
    profile::PROFILE_JSON_LIMIT,
};
use samples::{
    FUTURE, JUNK, LONG, SPARK, STACK, STUDIO, YOURS, button_at, card, card_line, card_of, go_to,
    on_board, open, picture_at, search,
};
use slint::{
    ComponentHandle, LogicalPosition, Model as _,
    platform::{Key, PointerEventButton, WindowEvent},
};

/// The names of the presets compiled into the app, in list order: `core::preset_builtin` sets and checks the order.
fn built_in_names() -> Vec<String> {
    led_core::preset_builtin::builtin()
        .into_iter()
        .map(|(_, json)| Preset::parse(json, PROFILE_JSON_LIMIT).unwrap().name)
        .collect()
}

/// What reaches the keyboard: a look in use, or an edit of it.
fn changes_the_keyboard(log: &[Request]) -> bool {
    log.iter().any(|r| {
        matches!(
            r,
            Request::PreviewProfile(_)
                | Request::SetActiveProfile { .. }
                | Request::ImportProfile { .. }
        )
    })
}

#[test]
fn every_preset_is_a_picture_with_one_button() {
    let c = on_board("60he-plus-ansi", &[]);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    let sorted = |mut names: Vec<String>| {
        names.sort();
        names
    };
    assert_eq!(sorted(c.app.preset_card_names()), sorted(built_in_names()));
    assert_eq!(ui.get_show(), PresetsShow::Cards);
    assert_eq!(ui.get_count(), format!("{BUILTIN_COUNT} presets").as_str());
    settle();
    // As many as fit beside each other, twelve in view, and no picture for the others.
    assert_eq!((ui.get_columns(), ui.get_step()), (4, 194.0));
    assert!(ui.get_pictures().row_count() < 24);
    assert!(ui.get_pictures().row_data(0).unwrap().size().width > 200);
    let aurora = card_of(&c, "Aurora");
    assert_eq!(
        (aurora.action.as_str(), aurora.action_enabled),
        ("Use", true)
    );
    assert_eq!(aurora.line, "by Lampkey");
    assert!(!aurora.is_new, "that is for shared ones");
    shot_both("presets-built-in", &c.window);
    resize(900, 600);
    shot_both("presets-built-in-900x600", &c.window);
    resize(WIDTH, HEIGHT);
}

#[test]
fn using_a_preset_is_one_press_and_browsing_changes_nothing() {
    let c = on_board("60he-plus-ansi", &[]);
    let (app, ui) = (&c.app, c.window.global::<PresetsUi>());
    go_to(&c, Screen::Presets);

    // Opening one and stepping through them never touches the keyboard.
    open(&c, "effect/candy");
    c.window.global::<gui::PresetUi>().invoke_step(1);
    let log = c.pump();
    assert!(!changes_the_keyboard(&log), "{log:?}");
    go_to(&c, Screen::Presets);

    // The button of the first card, with the mouse.
    search(&c, "teal-to-violet");
    assert_eq!(c.app.preset_card_names(), ["Aurora"], "its description");
    settle();
    click(&c.window, button_at(0));
    let log = c.pump();
    assert!(changes_the_keyboard(&log), "{log:?}");
    let on = |key: &str| LookState::Preset { key: key.into() };
    assert_eq!(app.look_head().state, on("profile/aurora"));
    search(&c, "");
    assert_eq!(
        nav(&c.window).get_screen(),
        Screen::Presets,
        "the page stays"
    );
    assert_eq!(
        shell(&c.window).get_toast_text(),
        "Aurora is on your keyboard"
    );
    let aurora = card_of(&c, "Aurora");
    assert!(aurora.on_keyboard);
    assert_eq!(aurora.action, "Customise");
    assert_eq!(aurora.line, "On your keyboard");
    shot_both("presets-used", &c.window);

    // Another one takes its place, and only that one is kept.
    ui.invoke_use(card(&c, "Wildfire"));
    c.pump();
    assert_eq!(app.look_head().state, on("effect/wildfire"));
    assert_eq!(kinds(&c.draft()), [EffectKind::Wave]);
    assert!(!card_of(&c, "Aurora").on_keyboard);
    let names = app.profile_names();
    assert!(
        !names.contains(&"Wildfire".to_owned()),
        "not in My looks: {names:?}"
    );
    c.app.save_profile();
    c.pump();
    assert_eq!(app.look_head().state, LookState::Saved);
    let names = app.profile_names();
    assert!(names.contains(&"Wildfire".to_owned()));
    assert!(!names.contains(&"Aurora".to_owned()));
    let kept = card_of(&c, "Wildfire");
    assert!(kept.on_keyboard, "kept, it is still that preset");

    // The button of the one on the keyboard leads to Customise.
    ui.invoke_use(card(&c, "Wildfire"));
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Customise);
    c.app.use_look(&pid("work"));
    c.pump();
    go_to(&c, Screen::Presets);
    assert_eq!(card_line(&c, "Wildfire"), "In My looks");
}

/// One that only answers to typing would leave the keyboard dark: it goes on the look that is there.
#[test]
fn a_preset_without_a_base_lies_on_the_look_in_use() {
    let c = on_board("60he-plus-ansi", &[SPARK, STACK]);
    c.app.use_look(&pid("work"));
    c.pump();
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    ui.invoke_whose_picked(YOURS);
    settle();
    let (spark, stack) = (card_of(&c, "Spark"), card_of(&c, "Reef"));
    assert_eq!(
        (spark.line.as_str(), stack.line.as_str()),
        ("Yours", "Yours")
    );

    let before = c.draft();
    ui.invoke_use(card(&c, "Spark"));
    c.pump();
    let after = c.draft();
    assert_eq!(after.id, before.id, "the same look");
    assert_eq!(after.layers[0].effect.kind(), EffectKind::Ripple);
    assert_eq!(&after.layers[1..], &before.layers[..]);
    assert_eq!(c.app.look_head().state, LookState::Edited);
    let toast = || shell(&c.window).get_toast_text();
    assert_eq!(toast(), "Spark lies on Work now");
    let spark = card_of(&c, "Spark");
    assert!(spark.on_keyboard && spark.action == "Customise");
    settle();
    shot_both("presets-laid-on", &c.window);

    // Used from elsewhere it is not piled up.
    let preset = Preset::parse(SPARK.1, PROFILE_JSON_LIMIT).unwrap();
    c.app.use_preset("yours/spark.json", &preset);
    c.pump();
    assert_eq!(c.draft(), after);
    assert_eq!(toast(), "Spark is on Work already");
    c.app.revert_profile();
    c.pump();
    assert_eq!(c.draft(), before, "Undo changes takes it back");

    // Undo in the message does too.
    ui.invoke_use(card(&c, "Spark"));
    c.pump();
    shell(&c.window).invoke_toast_clicked();
    c.pump();
    assert_eq!(c.draft().layers, before.layers);
    assert!(!card_of(&c, "Spark").on_keyboard);

    // One with a base is a look of its own.
    ui.invoke_use(card(&c, "Reef"));
    c.pump();
    assert_eq!(c.draft().layers.len(), 4);
    let state = c.app.look_head().state;
    assert!(matches!(state, LookState::Preset { .. }), "{state:?}");
}

/// A look with 16 layers has no room: nothing changes, and it is said.
#[test]
fn a_full_look_takes_no_preset() {
    let c = on_board("60he-plus-ansi", &[SPARK]);
    let mut full = Preset::parse(STACK.1, PROFILE_JSON_LIMIT).unwrap();
    full.layers = vec![full.layers[3].clone(); 16];
    c.app.use_preset("yours/full.json", &full);
    c.pump();
    go_to(&c, Screen::Presets);
    let ui = c.window.global::<PresetsUi>();
    ui.invoke_whose_picked(YOURS);
    let before = c.draft();
    assert_eq!(before.layers.len(), 16);
    ui.invoke_use(card(&c, "Spark"));
    c.pump();
    assert_eq!(c.draft(), before);
    assert_eq!(
        error(&c.window),
        "A look has at most 16 layers. Remove one to add another."
    );
}

#[test]
fn what_narrows_the_wall_works_together_and_the_count_is_true() {
    let c = on_board("60he-plus-ansi", &[STUDIO]);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    let shown = || c.app.preset_card_names();
    let count = || ui.get_count().to_string();
    assert_eq!(shown().len(), BUILTIN_COUNT + 1, "yours are in it too");

    // What a preset does: every one is one of the three.
    let chips: Vec<_> = ui.get_motions().iter().map(|m| m.text).collect();
    assert_eq!(chips, ["All", "Still", "Moves", "Reacts to typing"]);
    let [still, moves, typing] = [1, 2, 3].map(|chip| {
        ui.invoke_motion_picked(chip);
        assert_eq!(ui.get_motion(), chip);
        shown()
    });
    let has = |names: &[String], name: &str| names.iter().any(|n| n == name);
    assert!(has(&still, "Dusk") && has(&moves, "Rainbow") && has(&typing, "Ember ripple"));
    assert_eq!(still.len() + moves.len() + typing.len(), BUILTIN_COUNT + 1);

    // Blue ones that move, then a search in them.
    ui.invoke_motion_picked(2);
    ui.invoke_colour_picked(5);
    let blue = shown();
    assert!(blue.len() > 3 && blue.len() < moves.len(), "{blue:?}");
    assert!(blue.iter().all(|n| moves.contains(n)));
    assert_eq!(count(), format!("{} blue presets", blue.len()));
    assert_eq!(ui.get_count_short(), format!("{} presets", blue.len()));
    settle();
    click(&c.window, (1015.0, 163.0));
    shot_both("presets-filtered", &c.window);
    press_key(&c.window, Key::Escape);
    search(&c, "wave");
    assert!(shown().len() < blue.len() && shown().iter().all(|n| blue.contains(n)));

    // Nothing is left: the page says what it looked for, and leads back.
    search(&c, "zebra");
    ui.invoke_motion_picked(1);
    ui.invoke_colour_picked(7);
    assert_eq!(ui.get_show(), PresetsShow::Empty);
    assert_eq!(count(), "0 pink presets");
    assert_eq!(ui.get_empty_title(), "No preset matches");
    assert_eq!(
        ui.get_empty_text(),
        "You are looking for \u{201c}zebra\u{201d}, still and pink."
    );
    settle();
    shot_both("presets-no-match", &c.window);
    resize(900, 600);
    shot_both("presets-no-match-900x600", &c.window);
    resize(WIDTH, HEIGHT);
    ui.invoke_empty_other_clicked();
    assert_eq!((ui.get_search().as_str(), ui.get_colour()), ("", 7));
    assert!(!shown().is_empty());
    ui.invoke_motion_picked(0);
    // The same colour again lets it go.
    ui.invoke_colour_picked(0);
    ui.invoke_colour_picked(0);
    assert_eq!((ui.get_motion(), ui.get_colour()), (0, -1));

    // What the keyboard has every key for.
    assert_eq!(ui.get_fits_text(), "Fits my 60HE+");
    ui.invoke_whose_picked(YOURS);
    assert_eq!(shown(), ["Studio keys"]);
    assert_eq!(card_line(&c, "Studio keys"), "13 keys don't fit");
    ui.invoke_fits_toggled();
    assert!(shown().is_empty(), "13 of its keys are not on this board");
    assert_eq!(ui.get_empty_title(), "No preset matches");
    ui.invoke_empty_clicked();
    assert_eq!(ui.get_whose(), 0);

    // Search also finds tags and who made it.
    search(&c, "kiko");
    assert_eq!(shown(), ["Studio keys"]);
    search(&c, "reactive");
    assert!(has(&shown(), "Ember ripple") && shown().len() < BUILTIN_COUNT);
    search(&c, "");

    // Esc in the search empties it before it leaves the page.
    settle();
    click(&c.window, (910.0, 83.0));
    press_text(&c.window, "candy");
    settle();
    assert!(has(&shown(), "Candy") && shown().len() < 10);
    press_key(&c.window, Key::Escape);
    assert_eq!(
        (shown().len(), ui.get_search().as_str()),
        (BUILTIN_COUNT + 1, "")
    );
    assert_eq!(nav(&c.window).get_screen(), Screen::Presets);
}

/// The picture opens the preset when the button is let go on it; the order is a menu.
#[test]
fn the_mouse_opens_a_card_and_picks_the_order() {
    let c = on_board("60he-plus-ansi", &[STUDIO]);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    // Written a moment ago, it is the newest.
    assert_eq!(c.app.preset_card_names()[0], "Studio keys");
    let (x, y) = picture_at(1);
    move_to(&c.window, x, y);
    shot_both("presets-hover", &c.window);
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    let window = c.window.window();
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    settle();
    assert_eq!(nav(&c.window).get_screen(), Screen::Presets);
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    c.pump();
    let title = c.window.global::<gui::PresetUi>().get_title();
    assert_eq!(title, c.app.preset_card_names()[1]);
    press_key(&c.window, Key::Escape);
    c.pump();
    settle();
    click(&c.window, (1015.0, 163.0));
    press_key(&c.window, Key::DownArrow);
    press_key(&c.window, Key::Return);
    assert_eq!(ui.get_order(), "By name");
    let names = c.app.preset_card_names();
    assert!(names.is_sorted_by_key(|n| n.to_lowercase()), "{names:?}");
    ui.invoke_order_picked(3);
    assert_eq!(c.app.preset_card_names().last().unwrap(), "Studio keys");
}

/// The dots of the colours are one stop of Tab, and the arrows go along them.
#[test]
fn a_colour_is_chosen_with_the_keys() {
    let c = on_board("60he-plus-ansi", &[]);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    settle();
    click(&c.window, (62.0, 163.0));
    press_key(&c.window, Key::Tab);
    press_key(&c.window, Key::RightArrow);
    press_key(&c.window, Key::RightArrow);
    shot("presets-colour-focus-dark");
    press_text(&c.window, " ");
    assert_eq!(ui.get_colour(), 2);
    assert!(ui.get_count().ends_with(" yellow presets"));
    press_key(&c.window, Key::Tab);
    press_text(&c.window, " ");
    assert!(ui.get_fits());
}

/// A preset that reacts to typing is unlit at rest, and unlit keys are what the theme changes.
#[test]
fn the_pictures_follow_the_theme_at_once() {
    let c = on_board("60he-plus-ansi", &[]);
    go_to(&c, Screen::Presets);
    let ui = c.window.global::<PresetsUi>();
    // Only what is in view is drawn.
    search(&c, "movement");
    settle();
    let slot = card_of(&c, "Movement keys").slot as usize;
    let pixels = || {
        let picture = ui.get_pictures().row_data(slot).unwrap();
        picture.to_rgba8().unwrap().as_bytes().to_vec()
    };
    let before = pixels();
    let dark = c.window.global::<gui::Tokens>().get_dark();
    // The themes of the setting are dark, light.
    c.window
        .global::<gui::SettingsUi>()
        .invoke_theme_picked(i32::from(dark));
    settle();
    assert!(pixels() != before, "the picture kept the old theme");
}

#[test]
fn the_keyboard_alone_browses_opens_and_comes_back_to_the_card() {
    let c = on_board("60he-plus-ansi", &[]);
    let ui = c.window.global::<PresetsUi>();
    let title = || c.window.global::<gui::PresetUi>().get_title();
    go_to(&c, Screen::Presets);
    settle();
    let names = c.app.preset_card_names();
    // The first card has the focus: right, down, and Enter opens the sixth.
    press_key(&c.window, Key::RightArrow);
    press_key(&c.window, Key::DownArrow);
    shot("presets-focus-dark");
    press_key(&c.window, Key::Return);
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Preset);
    assert_eq!(title(), names[5].as_str());
    press_key(&c.window, Key::Escape);
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Presets);
    assert_eq!(
        ui.get_first(),
        5,
        "the card that was opened has the focus again"
    );
    settle();
    // End makes the last card and goes to it.
    press_key(&c.window, Key::End);
    settle();
    press_key(&c.window, Key::Return);
    c.pump();
    assert_eq!(title(), names[BUILTIN_COUNT - 1].as_str());
}

#[test]
fn a_file_of_your_own_is_imported_renamed_exported_deleted_and_brought_back() {
    let c = on_board("60he-plus-ansi", &[]);
    let ui = c.window.global::<PresetsUi>();
    let files = c.files();
    let on_disk = || {
        let dir = std::fs::read_dir(c.host.presets()).unwrap();
        let mut names: Vec<_> = dir
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let pick = |row: &str| {
        settle();
        right_click(&c.window, picture_at(0));
        choose(&c.window, row);
    };
    go_to(&c, Screen::Presets);
    ui.invoke_whose_picked(YOURS);
    settle();
    assert_eq!(ui.get_empty_title(), "No presets of your own yet");
    shot_both("presets-none-of-your-own", &c.window);

    // Import from the empty page, while a search would hide the new one.
    let studio = files.join("from-a-friend.json");
    std::fs::write(&studio, STUDIO.1).unwrap();
    *c.host.pick.borrow_mut() = Some(studio);
    search(&c, "zebra");
    ui.invoke_import();
    assert!(!changes_the_keyboard(&c.pump()));
    assert_eq!(c.app.preset_card_names(), ["Studio keys"]);
    assert_eq!(shell(&c.window).get_toast_text(), "Imported Studio keys");
    assert_eq!(on_disk(), ["studio-keys.json"]);

    // What is no preset, and what is too large to be one, is refused by its name and changes nothing.
    let junk = files.join("preset-junk.json");
    std::fs::write(&junk, r#"{"not":"a preset"}"#).unwrap();
    let big = files.join("big.json");
    std::fs::write(&big, vec![b' '; PROFILE_JSON_LIMIT + 1]).unwrap();
    for (file, name) in [(junk, "preset-junk.json"), (big, "big.json")] {
        *c.host.pick.borrow_mut() = Some(file);
        ui.invoke_import();
        assert!(!changes_the_keyboard(&c.pump()));
        let said = error(&c.window);
        assert!(
            said.starts_with(&format!("Couldn't read {name}: ")),
            "{said}"
        );
        expire_error(&c.window);
        assert_eq!(on_disk(), ["studio-keys.json"]);
    }
    *c.host.pick.borrow_mut() = None;

    // Rename: a name that is none is refused in the dialog.
    pick("Rename");
    assert!(ui.get_rename_open());
    assert_eq!(ui.get_rename_text(), "Studio keys");
    ui.set_rename_text("   ".into());
    ui.invoke_rename_done();
    assert_eq!(ui.get_rename_error(), "Use 1 to 64 characters");
    settle();
    shot_both("presets-rename", &c.window);
    ui.set_rename_text("Desk keys".into());
    ui.invoke_rename_edited();
    assert!(ui.get_rename_error().is_empty());
    ui.invoke_rename_done();
    assert!(!ui.get_rename_open());
    assert_eq!(c.app.preset_card_names(), ["Desk keys"]);

    // Export writes a file that can be shared.
    let out = files.join("out.json");
    *c.host.save_to.borrow_mut() = Some(out.clone());
    pick("Export");
    let json = std::fs::read_to_string(&out).unwrap();
    let exported = Preset::parse(&json, PROFILE_JSON_LIMIT).unwrap();
    exported.validate_for_sharing().unwrap();
    assert_eq!(exported.name, "Desk keys");

    // Delete asks, and Undo brings back the very file.
    let file = c.host.presets().join("studio-keys.json");
    let before = std::fs::read(&file).unwrap();
    pick("Delete");
    assert!(ui.get_delete_open());
    assert_eq!(ui.get_delete_title(), "Delete Desk keys?");
    settle();
    shot_both("presets-delete", &c.window);
    ui.invoke_delete_cancelled();
    assert_eq!(on_disk().len(), 1, "Cancel deletes nothing");
    pick("Delete");
    ui.invoke_delete_done();
    c.pump();
    assert!(on_disk().is_empty() && c.app.preset_card_names().is_empty());
    assert_eq!(shell(&c.window).get_toast_text(), "Desk keys deleted");
    assert_eq!(shell(&c.window).get_toast_action(), "Undo");
    shell(&c.window).invoke_toast_clicked();
    c.pump();
    assert_eq!(c.app.preset_card_names(), ["Desk keys"]);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn a_file_that_cannot_be_used_says_so_and_can_be_deleted() {
    let c = on_board("60he-plus-ansi", &[STUDIO, LONG, JUNK, FUTURE]);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    ui.invoke_whose_picked(YOURS);
    settle();
    let junk = card_of(&c, "junk.json");
    assert!(junk.action.is_empty());
    assert_eq!(junk.line, "This file can't be read");
    let future = card_of(&c, "future.json");
    assert_eq!(future.line, "Needs a newer Lampkey");
    assert_eq!(future.action, "Update");
    shot_both("presets-yours", &c.window);
    resize(900, 600);
    shot_both("presets-yours-900x600", &c.window);
    resize(WIDTH, HEIGHT);

    let at = card(&c, "junk.json");
    ui.invoke_use(at);
    assert!(!changes_the_keyboard(&c.pump()));
    settle();
    right_click(&c.window, picture_at(at as usize));
    choose(&c.window, "Delete");
    ui.invoke_delete_done();
    c.pump();
    let file = c.host.presets().join(JUNK.0);
    assert!(!file.exists());
    shell(&c.window).invoke_toast_clicked();
    c.pump();
    let back = std::fs::read_to_string(file).unwrap();
    assert_eq!(back, JUNK.1, "also this one comes back");
}

/// Deleting at the end of a scrolled page: what is left stays in view, and the keyboard goes on from there.
#[test]
fn a_list_that_gets_shorter_stays_in_view_and_keeps_the_focus() {
    let many: Vec<(String, String)> = (0..9)
        .map(|i| {
            let json = STUDIO.1.replace("Studio keys", &format!("Studio {i}"));
            (format!("studio-{i}.json"), json)
        })
        .collect();
    let files: Vec<(&str, &str)> = many.iter().map(|(n, j)| (n.as_str(), j.as_str())).collect();
    let c = on_board("60he-plus-ansi", &files);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    ui.invoke_whose_picked(YOURS);
    go_to(&c, Screen::Lighting);
    go_to(&c, Screen::Presets);
    settle();
    press_key(&c.window, Key::End);
    settle();
    let end = ui.get_place();
    press_key(&c.window, Key::Menu);
    choose(&c.window, "Delete");
    settle();
    press_key(&c.window, Key::Return);
    c.pump();
    settle();
    assert_eq!(ui.get_count(), "8 presets");
    assert!(
        ui.get_place() > end,
        "a row is gone: {} {end}",
        ui.get_place()
    );
    press_key(&c.window, Key::Return);
    c.pump();
    assert_eq!(c.window.global::<gui::PresetUi>().get_title(), "Studio 7");
}

/// The page stays quick with every preset of the repository in it: only the cards near the view exist.
#[test]
fn a_long_list_makes_only_the_cards_near_the_view() {
    let many: Vec<(String, String)> = (0..160)
        .map(|i| {
            let json = STUDIO.1.replace("Studio keys", &format!("Studio {i:03}"));
            (format!("studio-{i:03}.json"), json)
        })
        .collect();
    let files: Vec<(&str, &str)> = many.iter().map(|(n, j)| (n.as_str(), j.as_str())).collect();
    let c = on_board("60he-plus-ansi", &files);
    let ui = c.window.global::<PresetsUi>();
    go_to(&c, Screen::Presets);
    let made = ui.get_made();
    ui.invoke_whose_picked(YOURS);
    settle();
    assert_eq!(ui.get_count(), "160 presets");
    let made = ui.get_made() - made;
    assert!(made <= 24, "{made} cards were made");
    ui.set_place(-5_000.0);
    settle();
    shot("presets-long-list-dark");
}
