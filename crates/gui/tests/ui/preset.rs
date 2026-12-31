//! One preset: its page on the stage, its facts, and what its buttons do.

use crate::{
    presets::samples::{FUTURE, JUNK, LONG, SPARK, STACK, STUDIO, YOURS, go_to, on_board, open},
    support::{
        HEIGHT, StubHost, WIDTH,
        daemon::{Ctx, pid},
        nav, press_key, resize, settle, shell, shot, shot_both,
    },
};
use std::rc::Rc;

use gui::{PresetUi, PresetsUi, Screen, app::LookState};
use led_core::{ipc::Request, preset::Preset};
use slint::{ComponentHandle, Model as _, platform::Key};

fn menu(c: &Ctx) -> Vec<(String, bool)> {
    let rows = c.window.global::<PresetUi>().get_rows();
    rows.iter()
        .map(|r| (r.text.to_string(), !r.disabled))
        .collect()
}

fn pick(c: &Ctx, text: &str) {
    let at = menu(c).iter().position(|(t, _)| t == text).expect(text);
    c.window.global::<PresetUi>().invoke_picked(at as i32);
}

fn on(text: &str) -> (String, bool) {
    (text.to_owned(), true)
}

fn off(text: &str) -> (String, bool) {
    (text.to_owned(), false)
}

fn tags(ui: &PresetUi) -> Vec<String> {
    ui.get_tags().iter().map(|m| m.to_string()).collect()
}

/// The line of facts: what it is, how it is made, its colours, whether it fits, who made it.
fn facts(ui: &PresetUi) -> String {
    format!(
        "{} | {} | {}{} | {} | {}",
        ui.get_made_label(),
        ui.get_made(),
        ui.get_dots().row_count(),
        ui.get_more(),
        ui.get_fit(),
        ui.get_by()
    )
}

#[test]
fn the_page_tells_what_a_preset_is() {
    let c = on_board("60he-plus-ansi", &[STUDIO, LONG, SPARK, STACK]);
    let ui = c.window.global::<PresetUi>();
    // Pictures at the still moment, not at whatever moment the test comes by.
    c.host.reduced_motion.set(true);
    c.app.refresh_reduced_motion();
    open(&c, "effect/ocean-wave");
    assert_eq!(ui.get_sub(), "Three blues rolling left to right.");
    assert_eq!(facts(&ui), "Base | Wave | 3 | Fits the 60HE+ | Lampkey");
    assert_eq!(
        (ui.get_main().as_str(), ui.get_main_enabled()),
        ("Use", true)
    );
    assert!(ui.get_save_shown() && ui.get_save_enabled() && ui.get_line().is_empty());
    assert_eq!(
        menu(&c),
        [on("Add as a layer"), off("Choose keys"), on("Export")]
    );
    shot_both("preset-effect", &c.window);

    open(&c, "profile/wasd-focus");
    let wasd = "Base + Painted | Board, Keys | 5 | Fits the 60HE+ | Lampkey";
    assert_eq!(facts(&ui), wasd);
    assert_eq!(menu(&c), [on("Choose keys"), on("Export")]);

    open(&c, "profile/ember-ripple");
    let line = ui.get_line();
    assert!(
        line.ends_with("Key presses are never stored or sent."),
        "{line}"
    );
    assert_eq!(tags(&ui), ["Warm"]);
    shot_both("preset-typing", &c.window);

    // Without a base it says so, and what "Use" does. A stack names its layers from the ground up.
    open(&c, "yours/spark.json");
    assert_eq!(ui.get_made_label(), "Reactive");
    let line = ui.get_line();
    assert!(line.starts_with("It has no base: "), "{line}");
    shot_both("preset-no-base", &c.window);
    open(&c, "yours/reef.json");
    assert_eq!(ui.get_made_label(), "Base + Animated + Reactive + Painted");
    assert_eq!(ui.get_made(), "Wave, Fireflies, Bubble rings +1");
    shot_both("preset-stack", &c.window);
    resize(900, 600);
    shot_both("preset-stack-900x600", &c.window);
    resize(WIDTH, HEIGHT);

    // Painted keys that don't fit: "Use" works all the same, and a button under the fact leads to them.
    open(&c, "yours/studio-keys.json");
    let studio = "Base + Painted | Wave, Painted keys | 6 | 13 keys don't fit | kiko";
    assert_eq!(facts(&ui), studio);
    assert_eq!(
        ui.get_line(),
        "Made on a Two HE. Your 60HE+ has no F row, no arrows and no navigation keys, so those stay unlit."
    );
    assert_eq!(ui.get_main(), "Use");
    assert!(ui.get_misfit() && ui.get_can_place());
    let own = ["Choose keys", "Share", "Export", "Rename", "Delete"].map(on);
    assert_eq!(menu(&c), own);
    shot_both("preset-misfit", &c.window);
    resize(900, 600);
    shot_both("preset-misfit-900x600", &c.window);
    resize(WIDTH, HEIGHT);
    ui.invoke_main_clicked();
    c.pump();
    assert!(
        ui.get_on_keyboard() && ui.get_misfit(),
        "they still don't fit"
    );
    // The tags reach under the fact: the button makes room.
    resize(900, 600);
    shot_both("preset-misfit-used-900x600", &c.window);
    resize(WIDTH, HEIGHT);
    ui.invoke_place();
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Match);

    // A long name, more colours than dots, no author.
    open(&c, "yours/long.json");
    assert_eq!(facts(&ui), "Base | Breathing | 7+2 | Fits the 60HE+ | You");
    resize(900, 600);
    shot_both("preset-long-name-900x600", &c.window);
    resize(WIDTH, HEIGHT);
}

#[test]
fn a_file_that_cannot_be_used_has_a_page_that_says_why() {
    let c = on_board("60he-plus-ansi", &[JUNK, FUTURE]);
    let ui = c.window.global::<PresetUi>();
    open(&c, "yours/junk.json");
    let why = ui.get_sub();
    assert!(why.starts_with("This file can't be used: "), "{why}");
    assert!(ui.get_sub_strong() && !ui.get_readable());
    assert!(ui.get_main().is_empty() && !ui.get_save_shown() && !ui.get_try_shown());
    assert_eq!(menu(&c), [on("Delete")]);
    shot_both("preset-unreadable", &c.window);
    open(&c, "yours/future.json");
    assert_eq!(ui.get_sub(), "Needs a newer Lampkey.");
    pick(&c, "Delete");
    let page = c.window.global::<PresetsUi>();
    assert!(page.get_delete_open());
    page.invoke_delete_done();
    c.pump();
    let screen = nav(&c.window).get_screen();
    assert_eq!(screen, Screen::Presets, "its page has nothing to show");
}

/// The message after "Use" brings back what was there, with its unsaved changes.
#[test]
fn use_can_be_undone_from_its_message() {
    let c = on_board("60he-plus-ansi", &[]);
    let ui = c.window.global::<PresetUi>();
    go_to(&c, Screen::Customise);
    c.window
        .global::<gui::CustomiseUi>()
        .invoke_brightness_edited(0.4);
    c.pump();
    let edited = c.draft();
    assert_eq!(c.app.look_head().state, LookState::Edited);
    open(&c, "effect/candy");
    ui.invoke_main_clicked();
    c.pump();
    let shell = shell(&c.window);
    assert_eq!(shell.get_toast_text(), "Candy is on your keyboard");
    assert_eq!(shell.get_toast_action(), "Undo");
    shell.invoke_toast_clicked();
    c.pump();
    assert_eq!(c.app.look_head().state, LookState::Edited);
    assert_eq!(c.draft(), edited);
    assert!(!ui.get_on_keyboard());

    // One picture for each: the message goes by itself.
    for (name, width, height) in [
        ("preset-used", WIDTH, HEIGHT),
        ("preset-used-900x600", 900, 600),
    ] {
        resize(width, height);
        ui.invoke_main_clicked();
        c.pump();
        shot(&format!("{name}-dark"));
        assert!(shell.get_toast_open());
        shell.invoke_toast_clicked();
        c.pump();
    }
    resize(WIDTH, HEIGHT);

    // The light is off: nothing is claimed to shine.
    c.app.handle(gui::client::Incoming::Event(
        led_core::device::Event::Light(false),
    ));
    ui.invoke_main_clicked();
    c.pump();
    let dark = "Candy is your look now. The light is off.";
    assert_eq!(shell.get_toast_text(), dark);
}

#[test]
fn use_keep_and_customise() {
    let c = on_board("60he-plus-ansi", &[]);
    let ui = c.window.global::<PresetUi>();
    let candy = || LookState::Preset {
        key: "effect/candy".into(),
    };
    open(&c, "effect/candy");
    // The main button has the focus: Enter uses the preset.
    settle();
    press_key(&c.window, Key::Return);
    c.pump();
    assert_eq!(c.app.look_head().state, candy());
    assert!(ui.get_on_keyboard() && !ui.get_saved());
    assert_eq!(ui.get_main(), "Customise");
    settle();
    shot_both("preset-on-keyboard", &c.window);
    // Saving the one in use keeps it as it is.
    ui.invoke_save();
    c.pump();
    assert_eq!(c.app.look_head().state, LookState::Saved);
    assert!(ui.get_saved() && ui.get_on_keyboard() && !ui.get_save_shown());

    // Saving another one adds a look and leaves the keyboard alone; Undo takes it away again.
    open(&c, "profile/aurora");
    let before = c.draft();
    ui.invoke_save();
    let log = c.pump();
    let import = log.iter().find_map(|r| match r {
        Request::ImportProfile { json } => Some(json),
        _ => None,
    });
    assert!(
        import.is_some_and(|json| json.contains("Aurora")),
        "{log:?}"
    );
    assert_eq!(c.draft(), before);
    assert_eq!(
        shell(&c.window).get_toast_text(),
        "Aurora is in My looks now"
    );
    assert!(ui.get_saved() && !ui.get_on_keyboard());
    shell(&c.window).invoke_toast_clicked();
    c.pump();
    assert!(!c.app.profile_names().contains(&"Aurora".to_owned()));
    assert!(!ui.get_saved());

    open(&c, "effect/candy");
    ui.invoke_main_clicked();
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Customise);
}

/// The switch puts the preset on the real keyboard for as long as the page is open. The look in use, its unsaved
/// changes and what is saved are the same after it.
#[test]
fn trying_a_preset_ends_with_the_page_and_costs_nothing() {
    let c = on_board("60he-plus-ansi", &[SPARK]);
    let ui = c.window.global::<PresetUi>();
    go_to(&c, Screen::Customise);
    c.window
        .global::<gui::CustomiseUi>()
        .invoke_brightness_edited(0.4);
    c.pump();
    let (edited, saved) = (c.draft(), c.fake.borrow().saved.clone());
    let on_keyboard = || c.fake.borrow().current().clone();

    open(&c, "effect/candy");
    assert!(ui.get_try_shown() && ui.get_try_enabled() && !ui.get_trying());
    shot_both("preset-try-off", &c.window);
    ui.invoke_try_toggled(true);
    c.pump();
    assert!(ui.get_trying());
    assert_eq!(ui.get_line(), "Gaming comes back when you leave this page.");
    assert_eq!(
        on_keyboard().layers[0].effect.kind(),
        led_core::EffectKind::Wave
    );
    assert_eq!(on_keyboard().layers.len(), 1);
    assert_eq!(c.draft(), edited, "the screens keep the look");
    shot_both("preset-trying", &c.window);
    resize(900, 600);
    shot_both("preset-trying-900x600", &c.window);
    resize(WIDTH, HEIGHT);

    // The next one shows too. One without a base lies over the look, as "Use" would put it.
    open(&c, "effect/wildfire");
    c.pump();
    assert!(ui.get_trying());
    let wildfire = on_keyboard();
    assert_ne!(wildfire.layers, edited.layers);
    open(&c, "yours/spark.json");
    c.pump();
    assert_eq!(on_keyboard().layers.len(), edited.layers.len() + 1);

    // Leaving the page brings the look back with its changes.
    go_to(&c, Screen::Lighting);
    c.pump();
    assert_eq!(on_keyboard(), edited);
    assert_eq!(c.draft(), edited);
    assert_eq!(c.fake.borrow().saved, saved, "nothing was written");
    open(&c, "effect/candy");
    assert!(!ui.get_trying(), "it is asked for each time");

    // Another look, e.g. from the tray, ends it; so does Use, which is what stays.
    ui.invoke_try_toggled(true);
    c.pump();
    c.app.use_look(&pid("work"));
    c.pump();
    assert!(!ui.get_trying());
    assert_eq!(on_keyboard().name, "Work");
    ui.invoke_try_toggled(true);
    c.pump();
    ui.invoke_main_clicked();
    c.pump();
    assert!(ui.get_on_keyboard() && !ui.get_try_shown());
    go_to(&c, Screen::Lighting);
    c.pump();
    assert_eq!(on_keyboard().name, "Candy");

    // With the light off there is nothing to see: the switch says so.
    open(&c, "effect/wildfire");
    ui.invoke_try_toggled(true);
    c.pump();
    c.app.handle(gui::client::Incoming::Event(
        led_core::device::Event::Light(false),
    ));
    c.pump();
    assert!(!ui.get_try_enabled() && !ui.get_trying());
    assert_eq!(ui.get_try_tip(), "The light of your keyboard is off");
    assert_eq!(on_keyboard().name, "Candy");
}

/// The stage shows the preset, whatever look the keyboard has.
#[test]
fn a_preset_without_a_base_is_shown_alone() {
    let c = on_board("60he-plus-ansi", &[SPARK]);
    let page = |look: &str| {
        c.app.use_look(&pid(look));
        c.pump();
        let shown = c.app.frame_colors();
        open(&c, "yours/spark.json");
        settle();
        let picture = c.picture();
        go_to(&c, Screen::Presets);
        (shown, picture)
    };
    let (work, over_work) = page("work");
    let (night, over_night) = page("night");
    assert_ne!(work, night, "two looks");
    assert!(
        over_work == over_night,
        "the look in use is not on the stage"
    );
}

#[test]
fn an_effect_joins_the_look_on_the_keyboard_as_a_layer() {
    let c = on_board("60he-plus-ansi", &[]);
    c.app.use_look(&pid("work"));
    c.pump();
    let before = c.draft();
    open(&c, "effect/deep-sea");
    let rows = c.window.global::<PresetUi>().get_rows();
    assert_eq!(rows.row_data(0).unwrap().sub, "To Work");
    pick(&c, "Add as a layer");
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Customise);
    let after = c.draft();
    assert_eq!(after.layers.len(), before.layers.len() + 1);
    assert_eq!(
        after.layers[0].effect.kind(),
        led_core::EffectKind::Spectrum
    );
    assert_eq!(&after.layers[1..], &before.layers[..]);
    assert_eq!(
        shell(&c.window).get_toast_text(),
        "Deep sea added as a layer"
    );
}

#[test]
fn previous_and_next_go_round_the_list_that_was_open() {
    let c = on_board("60he-plus-ansi", &[STUDIO]);
    let ui = c.window.global::<PresetUi>();
    let page = c.window.global::<PresetsUi>();
    let step = |by: i32| {
        ui.invoke_step(by);
        let log = c.pump();
        assert!(!log.iter().any(|r| matches!(r, Request::PreviewProfile(_))));
        ui.get_title().to_string()
    };
    go_to(&c, Screen::Presets);
    let all = c.app.preset_card_names();
    page.invoke_open(0);
    c.pump();
    assert_eq!(ui.get_title(), all[0].as_str());
    assert_eq!(ui.get_position(), format!("1 of {}", all.len()));
    assert_eq!(
        &step(-1),
        all.last().unwrap(),
        "before the first comes the last"
    );
    assert_eq!(step(1), all[0]);
    assert_eq!(step(1), all[1]);

    // A narrowed list is what they step through.
    go_to(&c, Screen::Presets);
    page.invoke_searched("ripple".into());
    let shown = c.app.preset_card_names();
    page.invoke_open(shown.len() as i32 - 1);
    c.pump();
    assert_eq!(step(1), shown[0]);

    // A list of one has nowhere to go.
    go_to(&c, Screen::Presets);
    page.invoke_searched("studio".into());
    page.invoke_whose_picked(YOURS);
    page.invoke_open(0);
    c.pump();
    assert_eq!(ui.get_title(), "Studio keys");
    assert!(!ui.get_steps());
}

#[test]
fn a_preset_leads_back_to_where_it_was_opened_and_to_more_like_it() {
    let c = on_board("60he-plus-ansi", &[STUDIO]);
    go_to(&c, Screen::Lighting);
    open(&c, "effect/candy");
    press_key(&c.window, Key::Escape);
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Lighting);
    open(&c, "profile/aurora");
    let ui = c.window.global::<PresetUi>();
    assert_eq!(tags(&ui), ["Calm"]);
    ui.invoke_tag_picked(0);
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Presets);
    let page = c.window.global::<PresetsUi>();
    let builtin = led_core::preset_builtin::BUILTIN_COUNT as i32;
    assert_eq!(page.get_search(), "Calm");
    assert!((2..builtin).contains(&page.get_total()));

    // Who made it leads to all of that person.
    open(&c, "yours/studio-keys.json");
    assert_eq!(ui.get_by_count(), "1 preset");
    ui.invoke_by_clicked();
    c.pump();
    assert_eq!(c.app.preset_card_names(), ["Studio keys"]);
    assert_eq!(
        (page.get_by().as_str(), page.get_search().as_str()),
        ("By kiko", "")
    );
    settle();
    shot("presets-by-dark");
    page.invoke_everyone();
    assert_eq!(page.get_total(), builtin + 1);
}

#[test]
fn without_a_keyboard_a_preset_shows_on_the_sample_one() {
    let c = Ctx::new();
    c.pump();
    open(&c, "effect/rainbow");
    let ui = c.window.global::<PresetUi>();
    assert_eq!(ui.get_fit(), "Not connected");
    settle();
    shot("preset-no-keyboard-dark");
    go_to(&c, Screen::Presets);
    assert_eq!(
        c.app.preset_card_names().len(),
        led_core::preset_builtin::BUILTIN_COUNT
    );
}

#[test]
fn every_board_shows_a_preset() {
    for board in ["80he-ansi", "two-he-iso"] {
        let c = on_board(board, &[]);
        open(&c, "profile/aurora");
        shot_both(&format!("preset-{board}"), &c.window);
        resize(900, 600);
        shot_both(&format!("preset-{board}-900x600"), &c.window);
        resize(WIDTH, HEIGHT);
        go_to(&c, Screen::Presets);
        shot_both(&format!("presets-{board}"), &c.window);
    }
}

fn built_in(id: &str) -> &'static str {
    let mut all = led_core::preset_builtin::builtin().into_iter();
    all.find(|(i, _)| i.to_string() == id).expect("built in").1
}

#[test]
fn another_preset_under_the_same_file_name_is_not_in_use() {
    let c = Ctx::on(Screen::Lighting);
    let file = c.host.presets().join("a.json");
    std::fs::create_dir_all(c.host.presets()).unwrap();
    std::fs::write(&file, built_in("effect/candy")).unwrap();
    let candy = Preset::parse(built_in("effect/candy"), 1 << 20).unwrap();
    c.app.use_preset("yours/a.json", &candy);
    c.pump();
    std::fs::write(&file, built_in("effect/wildfire")).unwrap();
    crate::support::go(&c.window, Screen::Presets);
    c.pump();
    assert!(c.app.open_preset("yours/a.json"));
    c.pump();
    let ui = c.window.global::<PresetUi>();
    assert_eq!(
        (ui.get_title().as_str(), ui.get_main().as_str()),
        ("Wildfire", "Use")
    );
}

#[test]
fn a_look_of_the_same_name_is_not_the_preset() {
    let c = Ctx::new();
    c.fake.borrow_mut().saved[1].name = "Candy".into();
    c.pump();
    assert!(c.app.open_preset("effect/candy"));
    c.pump();
    assert!(c.window.global::<PresetUi>().get_save_shown());
}

/// A folder on a slow disk: the window goes on with the last list, shows its own changes at once, and takes no
/// reading that was done before them.
#[test]
fn the_folder_is_read_behind_the_list_and_an_older_reading_is_dropped() {
    let host = Rc::new(StubHost::default());
    std::fs::create_dir_all(host.presets()).unwrap();
    std::fs::write(host.presets().join("a.json"), built_in("effect/candy")).unwrap();
    *host.reads.borrow_mut() = Some(Vec::new());
    let next = || host.reads.borrow_mut().as_mut().unwrap().pop();
    let c = Ctx::with_host(host.clone());
    c.pump();
    assert!(!c.app.open_preset("yours/a.json"), "not read yet");
    let (reading, read) = next().expect("asked for at the start");
    c.app.presets_read(reading, read());
    assert!(c.app.open_preset("yours/a.json"));
    c.pump();
    // Read again as Presets opens, and done only after the file was deleted here.
    crate::support::go(&c.window, Screen::Lighting);
    crate::support::go(&c.window, Screen::Presets);
    let (reading, read) = next().expect("asked for as Presets opens");
    let older = read();
    assert!(c.app.open_preset("yours/a.json"));
    c.pump();
    pick(&c, "Delete");
    c.window.global::<PresetsUi>().invoke_delete_done();
    c.pump();
    assert!(!c.app.open_preset("yours/a.json"), "gone at once");
    c.app.presets_read(reading, older);
    assert!(!c.app.open_preset("yours/a.json"), "the older reading");
}
