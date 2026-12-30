//! The setup of the keyboard: what it says in every state, its menus, and where they lead.

use gui::{KeyboardPage, Screen, SdkPhase, client::Incoming};
use led_core::{
    LayoutStatus,
    device::{DeviceEntry, DeviceStatus, Event},
    ipc::Request,
    switches::{NEUTRAL, SwitchSetting},
};
use slint::{ComponentHandle as _, Model as _, platform::Key};

use super::{
    desk::{
        Desk, chosen_on_stage, he60_plus, he60_plus_iso, he80, id, keyboard, lekker, two_he,
        with_switch,
    },
    drivers::{CORSAIR, Drivers, RAZER, WOOTING, wooting_offer},
};
use crate::support::{
    click,
    daemon::{Ctx, devices, entry},
    error, go, nav, press_key, press_text, settle, shot,
};

/// name, icon, line of each column.
fn facts(d: &Desk) -> [(String, String); 3] {
    let ui = d.ui();
    [ui.get_layout(), ui.get_switches(), ui.get_driver()].map(|f| {
        assert!(!f.name.is_empty() && !f.line.is_empty());
        (f.name.to_string(), f.line.to_string())
    })
}

fn says(d: &Desk, want: [(&str, &str); 3]) {
    assert_eq!(facts(d), want.map(|(a, b)| (a.to_owned(), b.to_owned())));
}

fn menu(rows: slint::ModelRc<gui::MenuRow>) -> Vec<String> {
    rows.iter().map(|r| r.text.to_string()).collect()
}

#[test]
fn every_state_of_a_keyboard_says_what_to_do() {
    let d = Desk::new(Some("1.8.0"));
    let ui = d.ui();
    go(&d.c.window, Screen::Keyboard);
    d.c.pump();

    // Nothing plugged in: nothing to press but the driver that is installed.
    assert_eq!(ui.get_name(), "No keyboard");
    let brands = brands::any_of(brands::BRANDS);
    assert_eq!(
        ui.get_state(),
        format!("No {brands} keyboard found. Plug one in to set it up.")
    );
    assert!(ui.get_trouble() && ui.get_state_trouble());
    assert!(!ui.get_can_check() && !ui.get_can_switch() && !ui.get_can_calibrate());
    says(
        &d,
        [
            ("Not known yet", "Needs the keyboard first"),
            ("Not known yet", "Needs the keyboard first"),
            ("Wooting RGB SDK", "1.8.0, up to date"),
        ],
    );
    assert!(ui.get_can_remove(), "a driver goes without its keyboard");
    d.shots("kb-none");

    // Everything known and measured.
    let board = he60_plus();
    let layouts = [he60_plus(), he60_plus_iso()];
    let fine = with_switch(keyboard("d1", "Wooting 60HE+", &layouts), lekker());
    d.plug(board.clone(), vec![fine.clone()]);
    assert_eq!(
        (ui.get_name(), ui.get_state()),
        ("Wooting 60HE+".into(), "Connected".into())
    );
    assert!(!ui.get_trouble() && !ui.get_state_trouble() && ui.get_state_action().is_empty());
    says(
        &d,
        [
            ("ANSI", "Reported by the keyboard"),
            ("Lekker L60", "Measured by one person"),
            ("Wooting RGB SDK", "1.8.0, up to date"),
        ],
    );
    assert!(ui.get_can_check() && !ui.get_should_check());
    assert_eq!(
        ui.get_name_rows().row_count(),
        0,
        "one keyboard needs no list"
    );
    d.shots("kb-setup");

    // A guessed layout, a switch nobody measured.
    let mut guessed = with_switch(
        fine.clone(),
        SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL),
    );
    guessed.status = DeviceStatus::LayoutGuessed;
    guessed.layout.as_mut().unwrap().status = LayoutStatus::Guessed;
    d.change(guessed);
    let [layout, switches, _] = facts(&d);
    assert_eq!(layout, ("ANSI".into(), "A guess, not checked yet".into()));
    assert_eq!(switches.0, "Magnetic Jade");
    assert!(ui.get_should_check(), "the check is the thing to do");
    d.shots("kb-guessed");

    // Some keys have other switches.
    let mut some = lekker();
    for key in [led_core::KeyId::Escape, led_core::KeyId::Space] {
        let other = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL);
        some.keys.insert(key, some_key(&other));
    }
    d.change(with_switch(fine.clone(), some));
    assert_eq!(facts(&d)[1].0, "Lekker L60");
    assert!(facts(&d)[1].1.contains("2 keys"), "{:?}", facts(&d)[1]);
    d.shots("kb-some-differ");

    // A model the driver does not know.
    let mut unknown = fine.clone();
    unknown.status = DeviceStatus::UnknownModel;
    unknown.layout.as_mut().unwrap().status = LayoutStatus::Unknown;
    d.change(unknown);
    assert!(ui.get_state().contains("does not know this model"));
    assert!(ui.get_should_check());
    d.shots("kb-unknown");

    // It failed: the reason, and the one thing to do.
    let mut failed = fine.clone();
    failed.status = DeviceStatus::Error("It did not answer for 5 seconds.".into());
    failed.layout = None;
    d.change(failed);
    assert_eq!(
        ui.get_state(),
        "The keyboard stopped answering. It did not answer for 5 seconds."
    );
    assert_eq!(ui.get_state_action(), "Try again");
    assert!(!ui.get_can_check() && !ui.get_can_switch() && !ui.get_can_calibrate());
    d.shots("kb-error");
    d.c.take();
    ui.invoke_state_clicked();
    assert!(d.c.take().iter().any(|(r, _)| *r == Request::ListDevices));

    // Unplugged.
    let mut unplugged = fine.clone();
    unplugged.status = DeviceStatus::Disconnected;
    d.change(unplugged);
    assert!(ui.get_state().starts_with("Unplugged."));
    assert!(ui.get_state_trouble());
    d.shots("kb-unplugged");

    // A long name is cut, not wrapped.
    let mut long = fine;
    long.name = "Wooting 60HE+ of the living room with the very long name nobody shortens".into();
    long.switch = Some(std::sync::Arc::new(SwitchSetting::new(
        "yours/long",
        "Gateron Magnetic Jade Pro from the second batch (calibrated)",
        NEUTRAL,
    )));
    d.change(long);
    d.shots("kb-long");
}

fn some_key(s: &SwitchSetting) -> led_core::switches::KeySwitch {
    led_core::switches::KeySwitch {
        id: s.id.clone(),
        name: s.name.clone(),
        gains: s.gains,
    }
}

#[test]
fn a_keyboard_without_its_driver_offers_it() {
    let d = Desk::new(None);
    let ui = d.ui();
    let mut needs = entry("d1", "Wooting 80HE", DeviceStatus::SdkMissing, None);
    needs.sdk_offer = Some(Box::new(wooting_offer()));
    d.plug(he80(), vec![needs.clone()]);
    go(&d.c.window, Screen::Keyboard);
    d.c.pump();
    assert_eq!(
        ui.get_state(),
        "This keyboard needs a driver before Lampkey can light it."
    );
    says(
        &d,
        [
            ("Not known yet", "Needs the driver first"),
            ("Not known yet", "Needs the driver first"),
            ("Wooting RGB SDK", "Not installed"),
        ],
    );
    assert_eq!(ui.get_driver_action(), "Install driver");
    assert!(!ui.get_can_remove());
    d.shots("kb-driver");
    ui.invoke_driver_clicked();
    assert_eq!(d.sdk().get_phase(), SdkPhase::Consent);
    d.sdk().invoke_cancel_clicked();
    ui.invoke_state_clicked();
    assert_eq!(
        d.sdk().get_phase(),
        SdkPhase::Consent,
        "the head offers it too"
    );
    d.sdk().invoke_cancel_clicked();

    // None for this computer: no button that cannot work.
    let (drivers, env) = Drivers::new(&[], &[]);
    let d = Desk::with((drivers, env));
    needs.sdk_offer = None;
    d.plug(he80(), vec![needs]);
    go(&d.c.window, Screen::Keyboard);
    d.c.pump();
    let ui = d.ui();
    assert_eq!(facts(&d)[2].0, "Not available");
    assert!(ui.get_state_action().is_empty() && ui.get_driver_action().is_empty());
    d.shots("kb-no-driver-for-it");
}

#[test]
fn an_update_and_the_drivers_of_other_makers() {
    let world = Drivers::new(
        &[WOOTING, RAZER, CORSAIR],
        &[(WOOTING, "1.7.0"), (CORSAIR, "4.0.0")],
    );
    let d = Desk::with(world);
    let ui = d.ui();
    let fine = with_switch(keyboard("d1", "Wooting 60HE+", &[he60_plus()]), lekker());
    d.plug(he60_plus(), vec![fine]);
    go(&d.c.window, Screen::Keyboard);
    d.c.pump();
    assert_eq!(facts(&d)[2].1, "1.8.0 is ready, you have 1.7.0");
    assert_eq!(ui.get_driver_action(), "Update");
    assert!(ui.get_can_remove());
    assert_eq!(
        menu(ui.get_other_drivers()),
        [
            "Install Razer Chroma SDK",
            "Update Corsair iCUE SDK",
            "Remove Corsair iCUE SDK"
        ]
    );
    d.shots("kb-update");
    ui.invoke_other_driver_picked(2);
    assert_eq!(d.sdk().get_phase(), SdkPhase::ConfirmRemove);
    assert_eq!(d.sdk().get_title(), "Remove the Corsair driver?");
    d.sdk().invoke_cancel_clicked();
    ui.invoke_other_driver_picked(0);
    assert_eq!(d.sdk().get_title(), "Install the Razer driver?");
    d.sdk().invoke_cancel_clicked();
    ui.invoke_other_driver_picked(9);
    assert_eq!(d.sdk().get_phase(), SdkPhase::None, "no such row");
}

#[test]
fn the_layout_menu_sets_the_layout() {
    let d = Desk::new(Some("1.8.0"));
    let layouts = [he60_plus(), he60_plus_iso()];
    let board = keyboard("d1", "Wooting 60HE+", &layouts);
    d.plug(he60_plus(), vec![board.clone()]);
    go(&d.c.window, Screen::Keyboard);
    d.c.pump();
    let ui = d.ui();
    let rows: Vec<_> = ui.get_layout_rows().iter().collect();
    assert_eq!(
        menu(ui.get_layout_rows()),
        ["Layout of your keyboard", "Automatic", "ANSI", "ISO"]
    );
    assert!(rows[0].heading && rows[1].checked);
    click(&d.c.window, (172.0, 625.0));
    shot("kb-layouts-dark");
    press_key(&d.c.window, Key::Escape);
    d.asked();
    ui.invoke_layout_picked(3);
    ui.invoke_layout_picked(1);
    // The heading and rows that are not there set nothing.
    ui.invoke_layout_picked(0);
    ui.invoke_layout_picked(-1);
    ui.invoke_layout_picked(9);
    let set = |layout_id: Option<String>| Request::SetLayoutOverride {
        device: id("d1"),
        layout_id,
    };
    assert_eq!(d.asked(), [set(Some(layouts[1].id.clone())), set(None)]);

    let mut chosen = board;
    let layout = chosen.layout.as_mut().unwrap();
    layout.id = layouts[1].id.clone();
    layout.status = LayoutStatus::UserOverride;
    d.change(chosen);
    assert_eq!(facts(&d)[0], ("ISO".into(), "Chosen by you".into()));
    assert!(ui.get_layout_rows().row_data(3).unwrap().checked);
}

fn several() -> (Desk, Vec<DeviceEntry>) {
    let d = Desk::new(None);
    let mut list = vec![
        with_switch(keyboard("d1", "Wooting 60HE+", &[he60_plus()]), lekker()),
        keyboard("d2", "Wooting Two HE", &[he60_plus()]),
        entry("d3", "Wooting UwU RGB", DeviceStatus::SdkMissing, None),
        entry("d4", "Wooting One", DeviceStatus::Disconnected, None),
    ];
    list[2].sdk_offer = Some(Box::new(wooting_offer()));
    d.plug(he60_plus(), list.clone());
    (d, list)
}

#[test]
fn the_menu_in_the_bar_changes_the_keyboard() {
    let (d, _) = several();
    let (ui, window) = (d.ui(), &d.c.window);
    let rows: Vec<_> = ui.get_button_rows().iter().collect();
    assert_eq!(
        menu(ui.get_button_rows()),
        [
            "Wooting 60HE+",
            "Wooting Two HE",
            "Wooting UwU RGB",
            "Wooting One",
            "Keyboard setup"
        ]
    );
    assert!(rows[0].checked && !rows[1].checked);
    assert!(
        rows[3].disabled && !rows[2].disabled,
        "nothing to do for an unplugged one"
    );
    assert_eq!(rows[2].sub, "Needs a driver");
    assert_eq!(ui.get_button_text(), "Wooting 60HE+");
    let selected = || ui.get_button_text().to_string();

    // One that works: Lighting changes to it and the screen stays.
    ui.invoke_button_picked(1);
    d.c.pump();
    assert_eq!(selected(), "Wooting Two HE");
    assert_eq!(nav(window).get_screen(), Screen::Lighting);

    // One that needs a driver: its setup opens, the light stays on the other one.
    ui.invoke_button_picked(2);
    d.c.pump();
    assert_eq!(nav(window).get_screen(), Screen::Keyboard);
    assert_eq!(d.c.app.setup_shows(), Some(id("d3")));
    assert_eq!(ui.get_name(), "Wooting UwU RGB");
    assert_eq!(selected(), "Wooting Two HE");
    assert_eq!(ui.get_driver_action(), "Install driver");
    d.shots("kb-several");
    click(window, (850.0, 26.0));
    shot("kb-several-menu-dark");
    press_key(window, Key::Escape);
    assert_eq!(
        nav(window).get_screen(),
        Screen::Keyboard,
        "Esc closed the menu only"
    );

    // The list in the head does the same.
    assert_eq!(ui.get_name_rows().row_count(), 4);
    ui.invoke_name_picked(0);
    d.c.pump();
    assert_eq!(
        (ui.get_name(), selected()),
        ("Wooting 60HE+".into(), "Wooting 60HE+".to_owned())
    );
    ui.invoke_name_picked(3);
    d.c.pump();
    assert!(
        ui.get_state().starts_with("Unplugged."),
        "it may be looked at"
    );

    // Leaving forgets the one that was only looked at.
    go(window, Screen::Lighting);
    ui.invoke_button_picked(4);
    d.c.pump();
    assert_eq!(d.c.app.setup_shows(), Some(id("d1")));

    // It goes away: the setup shows another one.
    ui.invoke_name_picked(2);
    d.c.app
        .handle(Incoming::Event(Event::DeviceRemoved(id("d3"))));
    d.c.pump();
    assert_eq!(d.c.app.setup_shows(), Some(id("d1")));
}

/// The line under the name on Lighting: a keyboard that went away or failed.
#[test]
fn lighting_tells_trouble() {
    use gui::{app::Tag, client::Incoming};
    use led_core::ipc::Response;
    let c = Ctx::on(Screen::Lighting);
    let lighting = c.window.global::<gui::LightingUi>();
    // A daemon that refuses to go back to the saved look: a calm message, nothing crashes.
    c.app.handle(Incoming::Reply(
        Tag::Look(gui::look::Tag::Revert),
        Response::Error("not supported yet".into()),
    ));
    assert!(error(&c.window).contains("not supported yet"));
    crate::support::expire_error(&c.window);

    // The selected keyboard goes away and none that can be lit is left.
    let list = |keep: fn(&DeviceEntry) -> bool| {
        let mut list = devices();
        list.retain(keep);
        c.app
            .handle(Incoming::Reply(Tag::ListDevices, Response::Devices(list)));
        c.pump();
    };
    list(|d| d.id.0 == "d4");
    assert!(lighting.get_trouble());
    let keyboard = c.window.global::<gui::KeyboardUi>();
    assert_eq!(keyboard.get_name(), "Wooting UwU RGB");
    assert_eq!(
        lighting.get_sub_action(),
        "",
        "without a driver to offer there is no button: {}",
        lighting.get_sub()
    );

    // One that failed: "Try again" asks the daemon for the list.
    list(|d| matches!(d.status, DeviceStatus::Error(_)));
    assert_eq!(lighting.get_sub_action(), "Try again");
    c.take();
    lighting.invoke_sub_action_clicked();
    assert!(c.take().iter().any(|(r, _)| *r == Request::ListDevices));
}

/// Tab reaches every control, Enter opens a task, and its way back leads to the control that opened it.
#[test]
fn the_setup_works_without_a_mouse() {
    let d = Desk::new(Some("1.8.0"));
    let fine = with_switch(keyboard("d1", "Wooting 60HE+", &[he60_plus()]), lekker());
    d.plug(he60_plus(), vec![fine]);
    let window = &d.c.window;
    go(window, Screen::Keyboard);
    d.c.pump();
    let ui = d.ui();
    // "Check it" has the focus.
    press_text(window, "\n");
    assert_eq!(ui.get_page(), KeyboardPage::Check);
    press_key(window, Key::Escape);
    assert_eq!(ui.get_page(), KeyboardPage::Setup);
    // Change of the layout, Change of the switches, Make white look white.
    press_key(window, Key::Tab);
    press_key(window, Key::Tab);
    press_text(window, "\n");
    assert!(d.sw().get_picker_open(), "the list of switches");
    press_key(window, Key::Escape);
    assert!(!d.sw().get_picker_open());
    press_key(window, Key::Tab);
    press_text(window, "\n");
    d.c.pump();
    assert_eq!(ui.get_page(), KeyboardPage::Calibrate);
    press_key(window, Key::Escape);
    settle();
    assert_eq!(ui.get_page(), KeyboardPage::Setup);
    press_text(window, "\n");
    d.c.pump();
    assert_eq!(
        ui.get_page(),
        KeyboardPage::Calibrate,
        "the focus came back"
    );
    press_key(window, Key::Escape);
    // Remove, and Esc out of the question, then out of the screen.
    press_key(window, Key::Tab);
    press_text(window, "\n");
    assert_eq!(d.sdk().get_phase(), SdkPhase::ConfirmRemove);
    press_key(window, Key::Escape);
    assert_eq!(d.sdk().get_phase(), SdkPhase::None);
    press_key(window, Key::Escape);
    assert_eq!(nav(window).get_screen(), Screen::Lighting);
}

/// The other boards of the design: the 80HE and a full-size one.
#[test]
fn larger_boards_fit() {
    for (name, layout) in [("80he", he80()), ("two", two_he())] {
        let d = Desk::new(Some("1.8.0"));
        let fine = with_switch(
            keyboard("d1", &layout.name, std::slice::from_ref(&layout)),
            lekker(),
        );
        d.plug(layout.clone(), vec![fine]);
        go(&d.c.window, Screen::Keyboard);
        d.c.pump();
        d.shots(&format!("kb-{name}-setup"));
        d.ui().invoke_check();
        d.check_step("d1", 1, led_core::KeyId::Backslash, &layout);
        d.shots(&format!("kb-{name}-check"));
        d.ui().invoke_leave();
        d.ui().invoke_calibrate();
        d.c.pump();
        let at = d.key_at(&layout, led_core::KeyId::KeyH);
        click(&d.c.window, at);
        assert!(
            !chosen_on_stage(&d.c.window).is_empty(),
            "a block is under H"
        );
        d.shots(&format!("kb-{name}-calibrate"));
        d.ui().invoke_leave();
        d.ui().invoke_choose_switch();
        d.sw().invoke_some_differ();
        d.c.pump();
        assert_eq!(d.ui().get_page(), KeyboardPage::Keys);
        click(&d.c.window, at);
        assert_eq!(chosen_on_stage(&d.c.window), ["H"]);
        d.shots(&format!("kb-{name}-keys"));
    }
}
