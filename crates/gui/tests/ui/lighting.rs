//! Lighting: the look on the keyboard, its state and the strip.

use crate::support::{
    click, ctrl,
    daemon::{Ctx, devices, entry, kinds, pid, profile},
    go, move_to, nav, press_key, resize, settle, shell, shot, shot_both,
};
use gui::{
    CustomiseUi, KeyboardUi, LayersUi, LightingCard, LightingState, LightingUi, LookDialog,
    LooksUi, PickerUi, PresetUi, Screen,
    app::{LookState, Tag},
    client::Incoming,
    host::Host as _,
};
use led_core::{
    DeviceId, EffectKind, EffectSpec, KeyId, Layer, Layout, Rgb,
    device::{DeviceStatus, Topic},
    ipc::{Request, Response},
};
use slint::{
    ComponentHandle, LogicalPosition, Model as _,
    platform::{Key, PointerEventButton, WindowEvent},
};

fn ui(c: &Ctx) -> LightingUi<'_> {
    c.window.global()
}

fn layers(c: &Ctx) -> LayersUi<'_> {
    c.window.global()
}

fn unsaved(c: &Ctx) -> bool {
    c.app.look_head().state == LookState::Edited
}

fn names(cards: slint::ModelRc<LightingCard>) -> Vec<String> {
    cards.iter().map(|c| c.name.to_string()).collect()
}

/// The middle of card `i` of the strip at 1100x700, the "Presets" counted on after `looks` cards.
fn card(i: usize, looks: usize) -> (f32, f32) {
    let gap = if looks > 0 && i >= looks { 18.0 } else { 0.0 };
    (40.0 + 178.0 * i as f32 + 82.0 + gap, 594.0)
}

fn wheel(c: &Ctx, by: f32) {
    c.window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(400.0, 600.0),
            delta_x: 0.0,
            delta_y: by,
        });
    settle();
}

fn wooting(json: &str) -> Layout {
    Layout::from_json(json).unwrap()
}

/// A window whose daemon has these looks; the first is on the keyboard.
fn with_looks(looks: Vec<led_core::Profile>) -> Ctx {
    let c = Ctx::new();
    {
        let mut fake = c.fake.borrow_mut();
        fake.devices = devices();
        fake.active = looks[0].id.clone();
        fake.saved = looks;
    }
    c.pump();
    c
}

fn plain(id: &str, name: &str, color: Rgb) -> led_core::Profile {
    profile(id, name, vec![Layer::new(EffectSpec::solid(color))])
}

/// The only keyboard is in this state.
fn with_keyboard(status: DeviceStatus) -> Ctx {
    let c = Ctx::new();
    c.fake.borrow_mut().devices = vec![entry("d1", "Wooting 60HE", status, None)];
    c.pump();
    c
}

#[test]
fn starts_empty_then_shows_the_keyboard() {
    let c = Ctx::new();
    let window = &c.window;
    let app = &c.app;
    let d1 = DeviceId("d1".into());
    // ---- Startup: subscribe, ask for everything, show the unlit keyboard ----
    let log = c.pump();
    for wanted in [
        Request::Subscribe(Topic::Devices),
        Request::Subscribe(Topic::Profiles),
        Request::ListDevices,
        Request::ListProfiles,
        Request::GetSettings,
        Request::GetProfile { id: pid("gaming") },
    ] {
        assert!(
            log.contains(&wanted),
            "startup asks for {wanted:?}: {log:?}"
        );
    }
    assert!(
        !log.contains(&Request::Subscribe(Topic::Preview)),
        "an unlit keyboard needs no frames"
    );
    assert_eq!(app.look_head().name, "Gaming");
    assert_eq!(ui(&c).get_title(), "Gaming");
    assert!(ui(&c).get_trouble());
    shot_both("lighting-no-keyboard", window);

    // ---- A Ready keyboard: layout, colors (the daemon's frame of the active profile) ----
    c.fake.borrow_mut().devices = devices();
    app.handle(Incoming::Reply(
        Tag::ListDevices,
        Response::Devices(devices()),
    ));
    let log = c.pump();
    assert!(log.contains(&Request::GetLayout {
        device: d1.clone(),
        layout_id: None
    }));
    assert!(log.contains(&Request::GetFrame { device: d1.clone() }));
    assert!(log.contains(&Request::Subscribe(Topic::Preview)));
    let keyboard = window.global::<KeyboardUi>();
    assert_eq!(keyboard.get_name(), "Wooting 60HE");
    assert!(!unsaved(&c));
    assert!(!ui(&c).get_trouble());

    // ---- The layers of the look: Paint over Wave ----
    assert_eq!(kinds(&c.draft()), [EffectKind::Paint, EffectKind::Wave]);
    go(window, Screen::Layers);
    assert!(
        layers(&c).get_cards().row_data(0).unwrap().chosen,
        "the top layer starts selected"
    );
    go(window, Screen::Lighting);
    assert_eq!(ui(&c).get_sub(), "Painted keys, Wave");
}

#[test]
fn a_paused_canvas_keeps_its_last_frame() {
    let c = Ctx::on(Screen::Lighting);
    ui(&c).invoke_pause_toggled();
    assert!(ui(&c).get_paused());
    settle();
    let still = c.picture();
    c.fake.borrow_mut().keys_down = vec![KeyId::KeyA];
    c.pushed_preview();
    settle();
    assert_eq!(c.picture(), still, "a paused stage ignores frames");
    shot_both("lighting-paused", &c.window);
    c.fake.borrow_mut().keys_down.clear();
    ui(&c).invoke_pause_toggled();
    assert!(!ui(&c).get_paused());
    c.pump();
}

#[test]
fn the_stage_keeps_the_light_that_only_the_daemons_picture_has() {
    let c = Ctx::on(Screen::Lighting);
    let light = Rgb::new(10, 200, 30);
    let caps = || c.app.frame_colors()[&KeyId::CapsLock];
    let lit = |when: &str| {
        c.pump();
        assert_eq!(caps(), light, "{when}");
    };
    c.fake.borrow_mut().lit = Some((KeyId::CapsLock, light));

    go(&c.window, Screen::Settings);
    c.pump();
    go(&c.window, Screen::Lighting);
    lit("subscribing");

    ui(&c).invoke_pause_toggled();
    c.pump();
    ui(&c).invoke_pause_toggled();
    lit("resuming");

    c.tray("work");
    lit("another look");
}

/// Apply live, Save, another look with unsaved changes, and Undo changes.
#[test]
fn apply_live_save_and_switching() {
    let c = Ctx::on(Screen::Lighting);
    let window = &c.window;
    let app = &c.app;
    let customise = window.global::<CustomiseUi>();
    // ---- Apply live off: edits stay on the screen ----
    customise.invoke_set_live(false);
    layers(&c).invoke_choose(1);
    layers(&c).invoke_strength_edited(0.5);
    let log = c.pump();
    assert!(
        Ctx::previews(&log).is_empty(),
        "nothing is sent with Apply live off: {log:?}"
    );
    assert_eq!(app.look_head().state, LookState::Edited);
    customise.invoke_set_live(true);
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).len(),
        1,
        "turning it on sends the draft: {log:?}"
    );

    // ---- Save ----
    let draft = c.draft();
    app.save_profile();
    let log = c.pump();
    assert_eq!(
        log.iter()
            .filter(|r| matches!(r, Request::SaveProfile(p) if *p == draft))
            .count(),
        1
    );
    assert!(!unsaved(&c));
    assert!(
        Ctx::previews(&log).is_empty(),
        "a preview after Save would start a new draft"
    );
    assert_eq!(
        c.fake.borrow().saved(&pid("gaming")).unwrap().layers[1].opacity,
        0.5
    );
    app.save_profile();
    assert!(c.pump().is_empty(), "there is nothing to save");

    // ---- Another look takes over at once; the changes wait for their look ----
    go(window, Screen::Layers);
    layers(&c).invoke_add();
    settle();
    let picker = window.global::<PickerUi>();
    // The page of the bases.
    picker.invoke_pick_chip(0);
    settle();
    let cycle = picker
        .get_cards()
        .iter()
        .position(|k| k.name == "Colour cycle");
    picker.invoke_choose(cycle.expect("the card") as i32);
    c.pump();
    go(window, Screen::Lighting);
    settle();
    let edited = c.draft();
    assert_eq!(
        kinds(&edited),
        [EffectKind::Paint, EffectKind::Spectrum, EffectKind::Wave],
        "a base goes just above the Wave, under the Paint"
    );
    assert_eq!(ui(&c).get_state(), LightingState::Edited);
    assert_eq!(ui(&c).get_looks().row_data(0).unwrap().note, "Not saved");
    shot_both("lighting-edited", window);

    // "Work" is the third card.
    click(window, card(2, 3));
    // Before the daemon answers: the name, the card and the actions are the new look's, and the keyboard is not empty.
    assert_eq!(ui(&c).get_title(), "Work");
    assert_eq!(ui(&c).get_chosen_look(), 2);
    assert_eq!(ui(&c).get_state(), LightingState::Saved);
    assert!(!app.frame_colors().is_empty());
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("work") }));
    assert!(log.iter().all(|r| !matches!(r, Request::SaveProfile(_))));
    assert_eq!(app.frame_colors()[&KeyId::KeyA], Rgb::new(70, 120, 255));
    assert_eq!(app.look_head().name, "Work");
    assert!(!unsaved(&c));
    let gaming = app.my_looks().remove(0);
    assert!(gaming.not_saved && !gaming.on_keyboard);
    assert_eq!(gaming.layers, edited.layers);
    assert_eq!(ui(&c).get_looks().row_data(0).unwrap().note, "Not saved");

    click(window, card(0, 3));
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("gaming") }));
    assert_eq!(Ctx::previews(&log), [&edited]);
    assert!(unsaved(&c));
    assert_eq!(c.draft(), edited);
    assert_eq!(ui(&c).get_state(), LightingState::Edited);
    // A click on the look that is on the keyboard changes nothing.
    click(window, card(0, 3));
    assert!(c.pump().is_empty());

    // ---- Undo changes, and its toast ----
    ui(&c).invoke_undo_changes();
    let log = c.pump();
    assert!(log.contains(&Request::RevertProfile));
    assert!(!unsaved(&c));
    assert_eq!(c.draft().layers, draft.layers);
    assert_eq!(
        shell(window).get_toast_text(),
        "Undid the changes to Gaming"
    );
    shell(window).invoke_toast_clicked();
    c.pump();
    assert!(unsaved(&c));
    assert_eq!(c.draft(), edited);

    // ---- Ctrl+S, then the main button opens Customise ----
    ctrl(window, "s");
    assert!(
        c.pump()
            .iter()
            .any(|r| matches!(r, Request::SaveProfile(_)))
    );
    assert_eq!(ui(&c).get_state(), LightingState::Saved);
    click(window, (1005.0, 88.0));
    assert_eq!(nav(window).get_screen(), Screen::Customise);
}

/// The last keystroke is on disk when the window goes, and the next window starts from it.
#[test]
fn unsaved_changes_outlive_the_window() {
    let c = Ctx::on(Screen::Lighting);
    layers(&c).invoke_strength_edited(0.25);
    c.app.flush_drafts();
    let edited = c.draft();
    let again = Ctx::with_host(c.host.clone());
    again.fake.borrow_mut().devices = devices();
    again.pump();
    assert_eq!(again.draft(), edited);
    assert!(unsaved(&again));
    assert_eq!(ui(&again).get_state(), LightingState::Edited);
}

#[test]
fn a_preset_of_the_strip_goes_on_the_keyboard_and_can_be_kept() {
    let c = Ctx::on(Screen::Lighting);
    let window = &c.window;
    assert_eq!(names(ui(&c).get_looks()), ["Gaming", "Night", "Work"]);
    let presets = names(ui(&c).get_presets());
    assert!(presets.len() >= 10, "{presets:?}");
    assert!(ui(&c).get_all_presets().starts_with("All "));
    shot_both("lighting", window);

    click(window, card(3, 3));
    assert_eq!(ui(&c).get_title().as_str(), presets[0]);
    assert_eq!(ui(&c).get_chosen_look(), -1);
    assert_eq!(ui(&c).get_chosen_preset(), 0);
    assert_eq!(ui(&c).get_state(), LightingState::Preset);
    assert_eq!(
        ui(&c).get_sub(),
        "It stays on your keyboard. Save it to keep it in My looks."
    );
    c.pump();
    assert_eq!(ui(&c).get_title().as_str(), presets[0]);
    assert_eq!(names(ui(&c).get_presets()), presets, "the strip stays put");
    let menu: Vec<String> = ui(&c)
        .get_rows()
        .iter()
        .map(|r| r.text.to_string())
        .collect();
    assert_eq!(menu, ["Save to My looks", "About this preset"]);
    shot_both("lighting-preset", window);

    // "Save to My looks": it is a look now, and its card goes from the presets.
    ui(&c).invoke_save();
    c.pump();
    assert!(names(ui(&c).get_looks()).contains(&presets[0]));
    assert!(!names(ui(&c).get_presets()).contains(&presets[0]));
    assert_eq!(ui(&c).get_state(), LightingState::Saved);
    assert!(ui(&c).get_chosen_look() >= 0);
    shot_both("lighting-kept", window);
}

#[test]
fn the_title_menu_does_what_the_cards_of_my_looks_do() {
    let c = Ctx::on(Screen::Lighting);
    let window = &c.window;
    let rows: Vec<String> = c
        .app
        .look_menu_rows()
        .iter()
        .map(|r| r.text.to_string())
        .collect();
    assert_eq!(
        rows,
        [
            "Rename",
            "Duplicate",
            "Share",
            "Save as a preset",
            "Export",
            "Delete"
        ]
    );
    // The title opens it.
    click(window, (90.0, 88.0));
    shot_both("lighting-menu", window);
    press_key(window, Key::Escape);

    c.app.look_menu_picked(1);
    let log = c.pump();
    assert!(
        log.iter()
            .any(|r| matches!(r, Request::ImportProfile { .. }))
    );
    assert_eq!(
        names(ui(&c).get_looks()),
        ["Gaming", "Gaming copy", "Night", "Work"]
    );
    assert_eq!(
        ui(&c).get_title(),
        "Gaming",
        "a copy does not go on the keyboard"
    );

    // It works from another screen too, and an unknown row does nothing.
    c.app.look_menu_picked(9);
    c.app.look_menu_picked(-1);
    assert!(c.pump().is_empty());
    *c.host.save_to.borrow_mut() = Some(c.files().join("out.json"));
    nav(window).invoke_go(Screen::Customise);
    c.pump();
    c.app.look_menu_picked(4);
    assert!(c.files().join("out.json").exists());
    assert_eq!(c.host.suggested.borrow().len(), 1);
}

#[test]
fn the_first_run_asks_for_a_look() {
    // As the daemon makes it on its first start.
    let c = with_looks(vec![plain(
        "default",
        "Default",
        Rgb::new(0x60, 0xb6, 0xfa),
    )]);
    let window = &c.window;
    assert_eq!(ui(&c).get_title(), "Pick a look");
    assert_eq!(
        ui(&c).get_sub(),
        "Click a picture below. Your keyboard changes right away."
    );
    assert_eq!(ui(&c).get_state(), LightingState::None);
    assert_eq!(ui(&c).get_rows().row_count(), 0);
    assert!(names(ui(&c).get_looks()).is_empty());
    assert_eq!(ui(&c).get_chosen_preset(), -1);
    shot_both("lighting-first", window);
    click(window, card(1, 0));
    c.pump();
    assert_eq!(ui(&c).get_state(), LightingState::Preset);
    assert_eq!(ui(&c).get_title().as_str(), names(ui(&c).get_presets())[1]);
}

#[test]
fn trouble_is_told_with_one_way_out() {
    // No keyboard it can light: the form for the owners of others.
    let c = Ctx::new();
    c.pump();
    assert!(ui(&c).get_trouble());
    let brands = brands::any_of(brands::BRANDS);
    assert_eq!(
        ui(&c).get_sub(),
        format!("No {brands} keyboard found. Lampkey can't light other keyboards yet.")
    );
    assert_eq!(ui(&c).get_sub_action(), "Tell us which one you have");
    resize(900, 600);
    shot_both("lighting-no-keyboard-900x600", &c.window);
    resize(1100, 700);
    // The strip works on.
    click(&c.window, card(2, 3));
    c.pump();
    assert_eq!(ui(&c).get_title(), "Work");
    assert!(ui(&c).get_trouble());
    ui(&c).invoke_sub_action_clicked();
    let form = c.host.links.borrow().last().cloned().unwrap();
    let file = form.split("template=").nth(1).expect("a form");
    let forms = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let forms = forms.join("../../.github/ISSUE_TEMPLATE");
    assert!(forms.join(file).is_file(), "{form}");
    assert_eq!(nav(&c.window).get_screen(), Screen::Lighting);

    // One it lights is unplugged: the page where it is set up.
    let c = with_keyboard(DeviceStatus::Disconnected);
    assert_eq!(
        ui(&c).get_sub(),
        "Your keyboard is unplugged. Plug it in and this look lights it."
    );
    assert_eq!(ui(&c).get_sub_action(), "Keyboard setup");
    ui(&c).invoke_sub_action_clicked();
    assert_eq!(nav(&c.window).get_screen(), Screen::Keyboard);

    // The keyboard failed: ask again.
    let c = with_keyboard(DeviceStatus::Error("The keyboard stopped answering".into()));
    assert_eq!(ui(&c).get_sub(), "The keyboard stopped answering.");
    assert_eq!(ui(&c).get_sub_action(), "Try again");
    shot_both("lighting-error", &c.window);
    ui(&c).invoke_sub_action_clicked();
    let ready = entry("d1", "Wooting 60HE", DeviceStatus::Ready, None);
    c.fake.borrow_mut().devices = vec![ready];
    assert!(c.pump().contains(&Request::ListDevices));
    assert!(!ui(&c).get_trouble(), "{}", ui(&c).get_sub());

    // No driver, and none to download: no button that would do nothing.
    let c = with_keyboard(DeviceStatus::SdkMissing);
    assert_eq!(
        ui(&c).get_sub(),
        "There is no driver for this keyboard on this computer yet."
    );
    assert_eq!(ui(&c).get_sub_action(), "");
    shot_both("lighting-driver", &c.window);
}

/// The tray switched the light off: every screen says so, and Lighting and the bar switch it on again.
#[test]
fn a_light_that_is_off_is_told_and_can_be_switched_on() {
    let c = with_looks(vec![plain("one", "One", Rgb::new(255, 120, 60))]);
    let window = &c.window;
    let keyboard = window.global::<KeyboardUi>();
    let texts = || -> Vec<String> {
        let rows = keyboard.get_button_rows();
        rows.iter().map(|r| r.text.to_string()).collect()
    };
    let light = |on| {
        c.app
            .handle(Incoming::Event(led_core::device::Event::Light(on)))
    };
    settle();
    let lit = c.picture();
    let rows = texts();

    light(false);
    settle();
    assert_eq!(ui(&c).get_sub(), "The light is off.");
    assert_eq!(ui(&c).get_sub_action(), "Turn the light on");
    assert!(ui(&c).get_light_off());
    assert_eq!(keyboard.get_button_text(), "Wooting 60HE \u{b7} light off");
    assert_ne!(c.picture(), lit, "the stage is unlit");
    shot_both("lighting-light-off", window);
    resize(900, 600);
    shot_both("lighting-light-off-900x600", window);
    resize(1100, 700);
    settle();
    click(window, (820.0, 26.0));
    shot("lighting-light-off-menu-dark");
    press_key(window, Key::Escape);
    settle();
    ui(&c).invoke_sub_action_clicked();
    assert!(c.pump().contains(&Request::SetLight(true)));
    assert_eq!(ui(&c).get_sub_action(), "");
    assert_eq!(
        (keyboard.get_button_text().as_str(), texts()),
        ("Wooting 60HE", rows)
    );

    // From any other screen, in the menu of the keyboard. The rows around it still do what they say.
    light(false);
    go(window, Screen::Presets);
    let at = texts()
        .iter()
        .position(|t| t == "Turn the light on")
        .unwrap();
    keyboard.invoke_button_picked(at as i32);
    assert!(c.pump().contains(&Request::SetLight(true)));
    assert_eq!(nav(window).get_screen(), Screen::Presets);
    light(false);
    keyboard.invoke_button_picked(at as i32 + 1);
    assert_eq!(nav(window).get_screen(), Screen::Keyboard);
    assert!(!c.pump().contains(&Request::SetLight(true)));

    // Without a keyboard that is the news.
    let c = with_keyboard(DeviceStatus::Disconnected);
    c.app
        .handle(Incoming::Event(led_core::device::Event::Light(false)));
    assert_eq!(ui(&c).get_sub_action(), "Keyboard setup");
}

#[test]
fn the_strip_scrolls_by_wheel_buttons_and_keys() {
    let many: Vec<_> = (0..100)
        .map(|i| {
            plain(
                &format!("l{i:02}"),
                &format!("Look {i:02}"),
                Rgb::new(255, 200, 2 * i),
            )
        })
        .collect();
    let c = with_looks(many);
    let window = &c.window;
    let place = || ui(&c).get_place();
    assert_eq!(names(ui(&c).get_looks()).len(), 100);
    assert_eq!(place(), 0.0);

    // The keys go card by card and bring each into view; End is the card to all presets.
    for _ in 0..8 {
        press_key(window, Key::RightArrow);
    }
    assert_eq!(place(), 40.0 + 178.0 * 8.0 + 164.0 + 40.0 - 1100.0);
    press_key(window, Key::Return);
    assert_eq!(ui(&c).get_title(), "Look 08");
    c.pump();
    press_key(window, Key::Home);
    settle();
    wheel(&c, -120.0);
    assert_eq!(place(), 240.0);
    wheel(&c, 500.0);
    assert_eq!(place(), 0.0, "not past the start");
    // "Further in the strip", then back.
    click(window, (1044.0, 530.0));
    assert_eq!(place(), 900.0);
    shot_both("lighting-100-looks", window);
    click(window, (1008.0, 530.0));
    assert_eq!(place(), 0.0);

    nav(window).invoke_go(Screen::Looks);
    settle();
    nav(window).invoke_go(Screen::Lighting);
    settle();
    press_key(window, Key::End);
    let end = place();
    assert!(end > 100.0 * 178.0, "{end}");
    shot_both("lighting-strip-end", window);
    press_key(window, Key::Return);
    assert_eq!(nav(window).get_screen(), Screen::Presets);

    // The place is kept for the way back; another choice since then moves it.
    nav(window).invoke_go(Screen::Lighting);
    settle();
    assert_eq!(place(), end);
    nav(window).invoke_go(Screen::Looks);
    c.app.use_look(&pid("l50"));
    c.pump();
    nav(window).invoke_go(Screen::Lighting);
    c.pump();
    let x = 40.0 + 178.0 * 50.0 - place();
    assert!(
        (0.0..=1100.0 - 164.0).contains(&x),
        "the chosen card is at {x}"
    );
}

/// The arrows cross from "My looks" to "Presets", and an edited look waits where it was.
#[test]
fn the_keys_cross_from_looks_to_presets() {
    let c = with_looks(vec![plain("one", "One", Rgb::new(255, 120, 60))]);
    let window = &c.window;
    shot_both("lighting-1-look", window);
    press_key(window, Key::RightArrow);
    shot("lighting-focus-dark");
    press_key(window, Key::Return);
    c.pump();
    assert_eq!(ui(&c).get_chosen_preset(), 0);
    press_key(window, Key::LeftArrow);
    press_key(window, Key::Return);
    c.pump();
    assert_eq!(ui(&c).get_title(), "One");
}

#[test]
fn long_names_fit_in_every_script() {
    let mut looks = vec![
        plain(
            "a",
            &"Evening desk light with soft corners and warm keys".repeat(2)[..64],
            Rgb::new(255, 140, 60),
        ),
        plain("b", &"夜の机の静かな光".repeat(8), Rgb::new(120, 90, 255)),
        plain(
            "c",
            &"Вечерний свет над столом "
                .repeat(3)
                .chars()
                .take(64)
                .collect::<String>(),
            Rgb::new(60, 200, 160),
        ),
    ];
    looks.sort_by_key(|p| p.name.to_lowercase());
    let c = with_looks(looks);
    for i in 0..3 {
        click(&c.window, card(i, 3));
        c.pump();
        shot(&format!("lighting-long-{i}-dark"));
    }
    resize(900, 600);
    shot("lighting-long-900x600-dark");
}

/// Frames come from the daemon, so the only thing that needs the clock is the card under the pointer.
#[test]
fn only_the_hovered_card_moves() {
    let c = Ctx::on(Screen::Lighting);
    let window = &c.window;
    move_to(window, 500.0, 200.0);
    assert!(!c.app.is_moving());
    // "Gaming" has a wave, "Work" is one colour.
    move_to(window, card(0, 3).0, card(0, 3).1);
    assert!(c.app.is_moving());
    shot_both("lighting-hover", window);
    move_to(window, card(2, 3).0, card(2, 3).1);
    assert!(!c.app.is_moving(), "a still look needs no timer");
    move_to(window, 500.0, 200.0);
    assert!(!c.app.is_moving());
    assert!(!c.host.reduced_motion());
}

#[test]
fn every_keyboard_and_size() {
    let c = Ctx::on(Screen::Lighting);
    for (name, json) in [
        (
            "60he",
            include_str!("../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"),
        ),
        (
            "80he",
            include_str!("../../../provider-wooting/layouts/wooting/80he-ansi.json"),
        ),
        (
            "full",
            include_str!("../../../provider-wooting/layouts/wooting/two-he-ansi.json"),
        ),
    ] {
        c.fake.borrow_mut().layout = wooting(json);
        let mut list = devices();
        list.truncate(1);
        // Another keyboard, so the window asks for its layout.
        c.fake.borrow_mut().devices.clear();
        c.app
            .handle(Incoming::Reply(Tag::ListDevices, Response::Devices(vec![])));
        c.pump();
        c.app
            .handle(Incoming::Reply(Tag::ListDevices, Response::Devices(list)));
        c.pump();
        c.pushed_preview();
        for (width, height) in [(1100, 700), (900, 600)] {
            resize(width, height);
            shot_both(&format!("lighting-{name}-{width}x{height}"), &c.window);
        }
        resize(1100, 700);
        settle();
    }
}

/// Presses here and holds.
fn hold(c: &Ctx, at: (f32, f32)) {
    move_to(&c.window, at.0, at.1);
    c.window
        .window()
        .dispatch_event(WindowEvent::PointerPressed {
            position: LogicalPosition::new(at.0, at.1),
            button: PointerEventButton::Left,
        });
    settle();
}

/// Moves off what is held and lets go.
fn let_go_away(c: &Ctx) {
    move_to(&c.window, 560.0, 690.0);
    c.window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(560.0, 690.0),
            button: PointerEventButton::Left,
        });
    settle();
}

#[test]
fn a_press_let_go_elsewhere_does_nothing() {
    let c = Ctx::on(Screen::Lighting);
    let title = ui(&c).get_title();
    hold(&c, card(1, 3));
    shot_both("lighting-pressed-card", &c.window);
    let_go_away(&c);
    hold(&c, (1006.0, 83.0));
    shot_both("lighting-pressed-button", &c.window);
    let_go_away(&c);
    assert_eq!(ui(&c).get_title(), title);
    assert_eq!(nav(&c.window).get_screen(), Screen::Lighting);
}

/// The screens that change a look have the same title menu, and it does the same.
#[test]
fn the_title_menu_is_on_customise_and_layers_too() {
    let c = Ctx::on(Screen::Lighting);
    let rows = |rows: slint::ModelRc<gui::MenuRow>| -> Vec<String> {
        rows.iter().map(|r| r.text.to_string()).collect()
    };
    let customise = || c.window.global::<CustomiseUi>();
    let layers = || c.window.global::<LayersUi>();
    let expected = [
        "Rename",
        "Duplicate",
        "Share",
        "Save as a preset",
        "Export",
        "Delete",
    ];
    assert_eq!(rows(ui(&c).get_rows()), expected);
    go(&c.window, Screen::Customise);
    c.pump();
    assert_eq!(rows(customise().get_title_rows()), expected);
    customise().invoke_title_picked(0);
    let looks = c.window.global::<LooksUi>();
    assert_eq!(looks.get_dialog(), LookDialog::Rename);
    looks.invoke_dialog_cancelled();
    go(&c.window, Screen::Layers);
    c.pump();
    assert_eq!(rows(layers().get_title_rows()), expected);

    // A preset in use is not a look of yours: keep it, or read about it.
    go(&c.window, Screen::Lighting);
    c.pump();
    ui(&c).invoke_preset_clicked(1);
    c.pump();
    let title = ui(&c).get_title();
    let of_a_preset = ["Save to My looks", "About this preset"];
    assert_eq!(rows(ui(&c).get_rows()), of_a_preset);
    go(&c.window, Screen::Layers);
    c.pump();
    assert_eq!(rows(layers().get_title_rows()), of_a_preset);
    go(&c.window, Screen::Customise);
    c.pump();
    customise().invoke_title_picked(1);
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Preset);
    assert_eq!(c.window.global::<PresetUi>().get_title(), title);
}
