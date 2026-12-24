//! My looks, the menu of a look and its dialogs.

use crate::support::{
    click,
    daemon::{Ctx, pid, profile},
    go, move_to, nav, press_key, press_text, resize, settle, shell, shot, shot_both, wheel,
};
use gui::{CoverGroup, LookDialog, LooksUi, Screen, app::LookState};
use led_core::{
    EffectKind, EffectSpec, Layer, Profile, Rgb, ipc::Request, preset::Preset,
    profile::PROFILE_JSON_LIMIT, profile_file::ProfileFile,
};
use slint::{ComponentHandle, Model as _, platform::Key};

// The rows of the menu.
const RENAME: i32 = 0;
const DUPLICATE: i32 = 1;
const SAVE_AS_PRESET: i32 = 2;
const EXPORT: i32 = 3;
const DELETE: i32 = 4;

fn ui(c: &Ctx) -> LooksUi<'_> {
    c.window.global()
}

fn cards(c: &Ctx) -> Vec<(String, String)> {
    ui(c)
        .get_cards()
        .iter()
        .map(|card| (card.name.to_string(), card.line.to_string()))
        .collect()
}

/// The place of the card of this name.
fn at(c: &Ctx, name: &str) -> i32 {
    let i = cards(c).iter().position(|(n, _)| n == name);
    i.unwrap_or_else(|| panic!("no card {name}: {:?}", cards(c))) as i32
}

fn type_name(c: &Ctx, name: &str) {
    ui(c).set_name(name.into());
    ui(c).invoke_name_edited(name.into());
    settle();
}

fn imported(log: &[Request]) -> ProfileFile {
    let mut files = log.iter().filter_map(|r| match r {
        Request::ImportProfile { json } => Some(ProfileFile::from_json(json).unwrap()),
        _ => None,
    });
    let file = files.next().expect("an import");
    assert!(files.next().is_none(), "one import: {log:?}");
    file
}

#[test]
fn the_list_of_looks() {
    let c = Ctx::on(Screen::Lighting);
    let window = &c.window;
    let app = &c.app;
    let files = c.files();
    let ui = ui(&c);
    go(window, Screen::Looks);
    assert_eq!(nav(window).get_screen(), Screen::Looks);
    c.pump();
    assert_eq!(app.profile_names(), ["Gaming", "Night", "Work"]);
    let expected = [
        ("Gaming", "On your keyboard"),
        ("Night", "2 layers"),
        ("Work", "Still"),
    ];
    assert_eq!(
        cards(&c),
        expected.map(|(a, b)| (a.to_string(), b.to_string()))
    );
    shot_both("looks", window);

    // What a screen reads: the looks in the daemon's order, and the head.
    let looks = app.my_looks();
    let names: Vec<&str> = looks.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Gaming", "Night", "Work"]);
    assert!(looks[0].on_keyboard && !looks[1].on_keyboard);
    assert!(looks.iter().all(|l| !l.not_saved && !l.layers.is_empty()));
    let head = app.look_head();
    assert_eq!((head.id, head.name), (Some(pid("gaming")), "Gaming".into()));
    assert_eq!(head.state, LookState::Saved);
    assert!(!head.first_run && head.trouble.is_none());

    // Rename.
    ui.invoke_picked(at(&c, "Night"), RENAME);
    assert_eq!(ui.get_dialog(), LookDialog::Rename);
    assert_eq!(ui.get_name(), "Night");
    settle();
    shot_both("looks-rename", window);
    // The whole name is selected: typing replaces it, Enter takes it.
    press_text(window, "B");
    press_text(window, "e");
    press_text(window, "d");
    press_key(window, Key::Return);
    assert_eq!(ui.get_dialog(), LookDialog::None);
    let log = c.pump();
    assert!(
        log.contains(&Request::RenameProfile {
            id: pid("night"),
            name: "Bed".into()
        }),
        "{log:?}"
    );
    assert_eq!(cards(&c)[0].0, "Bed", "by name");
    // A blank or too long name can't be taken, also not with Enter.
    ui.invoke_picked(at(&c, "Bed"), RENAME);
    type_name(&c, "   ");
    assert!(!ui.get_name_fits());
    press_key(window, Key::Return);
    assert_eq!(ui.get_dialog(), LookDialog::Rename);
    type_name(&c, &"a".repeat(65));
    assert!(!ui.get_name_fits());
    assert!(ui.get_name_error().contains("64"));
    shot_both("looks-rename-error", window);
    press_key(window, Key::Escape);
    assert_eq!(ui.get_dialog(), LookDialog::None);
    assert!(c.pump().is_empty());

    // A duplicate does not go on the keyboard; its card comes into view.
    ui.invoke_picked(at(&c, "Work"), DUPLICATE);
    let log = c.pump();
    assert_eq!(imported(&log).name, "Work copy");
    assert!(
        log.iter()
            .all(|r| !matches!(r, Request::SetActiveProfile { .. }))
    );
    settle();
    assert_eq!(ui.get_stop(), at(&c, "Work copy"));
    assert_eq!(
        shell(window).get_toast_text(),
        "Added Work copy to My looks"
    );

    // Export and import go through the host's file dialogs.
    let out = files.join("export-test.json");
    *c.host.save_to.borrow_mut() = Some(out.clone());
    ui.invoke_picked(at(&c, "Work copy"), EXPORT);
    assert!(c.pump().is_empty(), "the GUI writes the file itself");
    let written = ProfileFile::from_json(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(written.name, "Work copy");

    let file = ProfileFile::from_profile(&Profile {
        id: pid("x"),
        name: "Imported".into(),
        layers: vec![Layer::new(EffectSpec::solid(Rgb::new(255, 0, 128)))],
        fps: None,
        brightness: 1.0,
    });
    let json = file.to_json().unwrap();
    let input = files.join("import-test.json");
    std::fs::write(&input, &json).unwrap();
    *c.host.pick.borrow_mut() = Some(input);
    ui.invoke_import();
    let log = c.pump();
    assert!(log.contains(&Request::ImportProfile { json }));
    settle();
    assert_eq!(ui.get_stop(), at(&c, "Imported"));
    // A cancelled dialog sends nothing.
    *c.host.pick.borrow_mut() = None;
    ui.invoke_import();
    assert!(c.pump().is_empty());

    // Delete asks first; the toast after it brings the look back.
    let id = app
        .my_looks()
        .into_iter()
        .find(|l| l.name == "Imported")
        .unwrap()
        .id;
    ui.invoke_picked(at(&c, "Imported"), DELETE);
    assert_eq!(ui.get_dialog(), LookDialog::Delete);
    assert_eq!(ui.get_dialog_text(), "You can undo this right after.");
    c.pump();
    shot_both("looks-delete", window);
    press_key(window, Key::Escape);
    assert!(c.pump().is_empty());
    ui.invoke_picked(at(&c, "Imported"), DELETE);
    settle();
    press_key(window, Key::Return);
    let log = c.pump();
    assert!(log.contains(&Request::DeleteProfile { id }));
    assert!(!app.profile_names().contains(&"Imported".to_string()));
    assert_eq!(shell(window).get_toast_text(), "Deleted Imported");
    assert_eq!(shell(window).get_toast_action(), "Undo");
    shell(window).invoke_toast_clicked();
    let log = c.pump();
    assert_eq!(imported(&log).name, "Imported");
    assert!(app.profile_names().contains(&"Imported".to_string()));

    // A click on another look puts it on the keyboard and the page stays; then its button is Customise.
    ui.invoke_opened(at(&c, "Work"));
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("work") }));
    assert_eq!(nav(window).get_screen(), Screen::Looks);
    assert_eq!(cards(&c)[at(&c, "Work") as usize].1, "On your keyboard");
    ui.invoke_used(at(&c, "Work"));
    assert_eq!(nav(window).get_screen(), Screen::Customise);
    assert_eq!(app.look_head().name, "Work");
    go(window, Screen::Looks);
    c.pump();
    ui.invoke_opened(at(&c, "Work"));
    assert_eq!(nav(window).get_screen(), Screen::Lighting);
}

#[test]
fn a_new_look_asks_for_a_name_and_opens_customise() {
    let c = Ctx::on(Screen::Looks);
    let ui = ui(&c);
    ui.invoke_new_look();
    settle();
    assert_eq!(ui.get_name(), "My look");
    shot_both("looks-new", &c.window);
    type_name(&c, "");
    shot_both("looks-new-disabled", &c.window);
    type_name(&c, "My look");
    press_key(&c.window, Key::Return);
    let log = c.pump();
    assert_eq!(imported(&log).name, "My look");
    assert!(
        log.iter()
            .any(|r| matches!(r, Request::SetActiveProfile { .. }))
    );
    assert_eq!(nav(&c.window).get_screen(), Screen::Customise);
    let look = c.draft();
    assert_eq!(look.name, "My look");
    let kinds: Vec<EffectKind> = look.layers.iter().map(|l| l.effect.kind()).collect();
    assert_eq!(kinds, [EffectKind::Static], "one colour");
    // The next one gets another name.
    ui.invoke_new_look();
    assert_eq!(ui.get_name(), "My look 2");
}

#[test]
fn a_file_that_is_not_a_look_is_told_on_the_page() {
    let c = Ctx::on(Screen::Looks);
    let ui = ui(&c);
    let bad = c.files().join("holiday-lights.json");
    std::fs::write(&bad, "{ \"lights\": true }").unwrap();
    *c.host.pick.borrow_mut() = Some(bad);
    ui.invoke_import();
    assert!(c.pump().is_empty(), "nothing is sent");
    assert_eq!(
        ui.get_refused(),
        "\u{201c}holiday-lights.json\u{201d} is not a look. It may be damaged, or made by another app."
    );
    shot_both("looks-refused", &c.window);
    ui.invoke_refused_closed();
    assert_eq!(ui.get_refused(), "");

    // Not damaged: made by a newer version.
    let newer = c.files().join("newer.json");
    std::fs::write(&newer, "{ \"schema\": 99 }").unwrap();
    *c.host.pick.borrow_mut() = Some(newer);
    ui.invoke_import();
    assert!(c.pump().is_empty());
    let refused = ui.get_refused();
    assert!(refused.contains("needs a newer led-setter"), "{refused}");

    // Over the daemon's limit: refused before it is read whole.
    let big = c.files().join("big.json");
    std::fs::write(&big, vec![b' '; 1_100_000]).unwrap();
    *c.host.pick.borrow_mut() = Some(big);
    ui.invoke_import();
    assert!(c.pump().is_empty());
    assert!(ui.get_refused().contains("too large to be a look"));

    // It is gone with the page.
    go(&c.window, Screen::Lighting);
    go(&c.window, Screen::Looks);
    assert_eq!(ui.get_refused(), "");
}

#[test]
fn the_last_look_can_go() {
    let c = Ctx::new();
    c.fake.borrow_mut().devices = crate::support::daemon::devices();
    c.fake.borrow_mut().saved.retain(|p| p.id == pid("gaming"));
    c.pump();
    go(&c.window, Screen::Looks);
    c.pump();
    let ui = ui(&c);
    ui.invoke_picked(0, DELETE);
    assert_eq!(
        ui.get_dialog_text(),
        "It is on your keyboard now. A warm white light takes over."
    );
    settle();
    press_key(&c.window, Key::Return);
    c.pump();
    assert!(cards(&c).is_empty(), "{:?}", cards(&c));
    assert!(!ui.get_loading());
    assert!(matches!(c.app.look_head().state, LookState::Preset { .. }));
    shot_both("looks-empty", &c.window);
    // Lighting shows what is on the keyboard, not a first run.
    go(&c.window, Screen::Lighting);
    c.pump();
    shot("lighting-no-looks-dark");
    assert!(!c.app.look_head().first_run);
}

/// "Save as a preset" is about the look of the card, not the one on the keyboard.
#[test]
fn save_as_a_preset_takes_the_look_of_the_card() {
    let c = Ctx::on(Screen::Looks);
    ui(&c).invoke_picked(at(&c, "Work"), SAVE_AS_PRESET);
    settle();
    assert_eq!(ui(&c).get_dialog(), LookDialog::Preset);
    assert_eq!(ui(&c).get_name(), "Work");
    shot("looks-save-preset-dark");
    press_key(&c.window, Key::Return);
    assert_eq!(ui(&c).get_dialog(), LookDialog::None);
    assert_eq!(shell(&c.window).get_toast_text(), "Saved Work to Yours");
    let file = std::fs::read_to_string(c.host.presets().join("work.json")).expect("the preset");
    let saved = Preset::parse(&file, PROFILE_JSON_LIMIT).unwrap();
    let look = c.fake.borrow().saved(&pid("work")).unwrap().clone();
    assert_eq!(saved.name, "Work");
    assert_eq!(saved.layers.len(), look.layers.len());
    assert_eq!(saved.layers[0].effect, look.layers[0].effect);
}

/// An edited look says so on its card, and shows its changes.
#[test]
fn unsaved_changes_are_told_on_the_card() {
    let c = Ctx::on(Screen::Looks);
    c.window
        .global::<gui::LayersUi>()
        .invoke_strength_edited(0.3);
    c.pump();
    assert_eq!(cards(&c)[0].1, "On your keyboard, not saved");
    ui(&c).invoke_used(at(&c, "Work"));
    c.pump();
    assert_eq!(cards(&c)[0].1, "Changes not saved");
}

#[test]
fn many_looks_scroll_and_keep_their_place() {
    let c = Ctx::new();
    {
        let mut fake = c.fake.borrow_mut();
        fake.devices = crate::support::daemon::devices();
        fake.active = pid("l00");
        fake.saved = (0..30)
            .map(|i| {
                let kind = [EffectKind::Wave, EffectKind::Static, EffectKind::Breathing][i % 3];
                let name = match i {
                    1 => "夜の机の静かな光".repeat(8),
                    2 => "Evening desk light with soft corners and very warm white keys".into(),
                    _ => format!("Look {i:02}"),
                };
                let layer = Layer::new(EffectSpec::default_for(kind));
                profile(&format!("l{i:02}"), &name, vec![layer])
            })
            .collect();
    }
    c.pump();
    go(&c.window, Screen::Looks);
    c.pump();
    let ui = ui(&c);
    shot_both("looks-30", &c.window);
    // The keys go through the cards and bring each into view.
    for _ in 0..4 {
        press_key(&c.window, Key::DownArrow);
    }
    assert_eq!(ui.get_stop(), 12);
    let place = ui.get_place();
    assert!(place < 0.0);
    shot("looks-focus-dark");
    go(&c.window, Screen::Settings);
    settle();
    go(&c.window, Screen::Looks);
    settle();
    assert_eq!(ui.get_place(), place);
    move_to(&c.window, 550.0, 440.0);
    shot("looks-hover-dark");
    resize(900, 600);
    shot_both("looks-900x600", &c.window);
    // The screen has the new height at once, so the focused card is brought into view against it.
    assert_eq!(ui.get_place(), -717.0);
}

/// Only the rows near the view exist, and what was scrolled far away gives its picture back.
#[test]
fn a_long_list_of_looks_makes_only_the_cards_near_the_view() {
    let c = Ctx::new();
    {
        let mut fake = c.fake.borrow_mut();
        fake.devices = crate::support::daemon::devices();
        fake.active = pid("l000");
        fake.saved = (0..160)
            .map(|i| profile(&format!("l{i:03}"), &format!("Look {i:03}"), Vec::new()))
            .collect();
    }
    c.pump();
    go(&c.window, Screen::Looks);
    c.pump();
    let few = |when: &str| {
        let (in_view, pictures) = c.app.covers_held(CoverGroup::Looks);
        assert!(in_view <= 12, "{when}: {in_view} covers count as in view");
        assert!(pictures <= 19, "{when}: {pictures} pictures are kept");
        assert!(
            pictures >= in_view,
            "{when}: a cover in view has no picture"
        );
    };
    few("at the top");
    for _ in 0..6 {
        wheel(&c.window, -3000.0);
        few("on the way down");
    }
    for _ in 0..6 {
        wheel(&c.window, 3000.0);
    }
    few("back at the top");
}

#[test]
fn a_click_uses_the_look_under_the_pointer() {
    let c = Ctx::on(Screen::Looks);
    // The picture of the second card.
    click(&c.window, (550.0, 230.0));
    c.pump();
    assert_eq!(c.app.look_head().name, "Night");
}

#[test]
fn a_dialog_of_a_look_acts_on_its_look_after_the_tray_chose_another() {
    let c = Ctx::on(Screen::Looks);
    let ui = ui(&c);
    ui.invoke_picked(at(&c, "Gaming"), RENAME);
    settle();
    c.tray("night");
    type_name(&c, "Bed");
    press_key(&c.window, Key::Return);
    let log = c.pump();
    let renamed = Request::RenameProfile {
        id: pid("gaming"),
        name: "Bed".into(),
    };
    assert!(log.contains(&renamed), "{log:?}");
    ui.invoke_picked(at(&c, "Bed"), DELETE);
    settle();
    c.tray("gaming");
    press_key(&c.window, Key::Return);
    let log = c.pump();
    let deleted = Request::DeleteProfile { id: pid("gaming") };
    assert!(log.contains(&deleted), "{log:?}");
}

/// Written next to the old file and renamed over it: a write that fails half way leaves the old one whole. A hard
/// link to the old file shows that nothing was written into it.
#[test]
fn an_export_replaces_the_file_and_never_writes_into_it() {
    let c = Ctx::on(Screen::Looks);
    let out = c.host.dir.path().join("look.json");
    let old = c.host.dir.path().join("linked.json");
    std::fs::write(&out, "the older export").unwrap();
    std::fs::hard_link(&out, &old).unwrap();
    *c.host.save_to.borrow_mut() = Some(out.clone());
    ui(&c).invoke_picked(at(&c, "Gaming"), EXPORT);
    c.pump();
    assert!(ProfileFile::from_json(&std::fs::read_to_string(&out).unwrap()).is_ok());
    assert_eq!(std::fs::read_to_string(&old).unwrap(), "the older export");
}
