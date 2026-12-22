//! Lighting: the look on the keyboard, its state and the strip.

use crate::support::{
    click,
    daemon::{Ctx, devices, held_keys, kinds, pid},
    move_to, shell, shot, shot_both, ux_both, ux_small,
};
use gui::{
    LayerKind, Prompt, Screen,
    app::{LookState, Tag},
    client::Incoming,
};
use led_core::{
    DeviceId, EffectKind, KeyId,
    device::Topic,
    ipc::{Request, Response},
};
use slint::Model as _;

#[test]
fn starts_empty_then_shows_the_keyboard() {
    let c = Ctx::new();
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    let d1 = DeviceId("d1".into());
    // ---- Startup: subscribe, ask for everything, show the empty state ----
    let log = c.pump();
    for wanted in [
        Request::Subscribe(Topic::Devices),
        Request::Subscribe(Topic::Profiles),
        Request::Subscribe(Topic::Preview),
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
    assert!(!model.get_has_keyboard());
    assert_eq!(model.get_profile_name(), "Gaming");
    shot("lighting-empty-dark");
    ux_both("no-keyboard", window);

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
    assert!(model.get_has_keyboard());
    assert_eq!(model.get_selected_name(), "Wooting 60HE");
    assert!(!model.get_unsaved());

    // ---- Lighting with layers: Paint over Wave ----
    assert_eq!(model.get_layers().row_count(), 2);
    assert_eq!(
        model.get_layers().row_data(0).unwrap().kind,
        LayerKind::Paint
    );
    assert_eq!(
        model.get_layers().row_data(1).unwrap().kind,
        LayerKind::Wave
    );
    assert!(
        model.get_layers().row_data(0).unwrap().selected,
        "the top layer starts selected"
    );
    shot_both("lighting-layers", window);
    ux_both("lighting-paint", window);
    ux_small("lighting");
    // A row under the pointer shows its grip and buttons.
    move_to(window, 900.0, 213.0);
    ux_both("row-hover", window);
    move_to(window, 20.0, 20.0);
}

#[test]
fn a_paused_canvas_keeps_its_last_frame() {
    let c = Ctx::on(Screen::Lighting);
    let (_window, model) = (&c.window, c.model());
    // Pause: the canvas keeps its last frame.
    model.invoke_toggle_preview();
    assert!(model.get_preview_paused());
    c.fake.borrow_mut().keys_down = vec![KeyId::KeyA];
    c.pushed_preview();
    assert_eq!(held_keys(&model), 0, "a paused canvas ignores frames");
    c.fake.borrow_mut().keys_down.clear();
    model.invoke_toggle_preview();
    assert!(!model.get_preview_paused());
    c.pump();
}

/// Apply live, Save, another look with unsaved changes, and Undo changes.
#[test]
fn apply_live_save_and_switching() {
    let c = Ctx::on(Screen::Lighting);
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    // ---- Apply live off: edits stay on the screen ----
    model.invoke_set_apply_live(false);
    model.invoke_select_layer(1);
    model.invoke_set_layer_opacity(0.5);
    let log = c.pump();
    assert!(
        Ctx::previews(&log).is_empty(),
        "nothing is sent with Apply live off: {log:?}"
    );
    assert!(model.get_unsaved());
    assert_eq!(app.look_head().state, LookState::Edited);
    model.invoke_set_apply_live(true);
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).len(),
        1,
        "turning it on sends the draft: {log:?}"
    );

    // ---- Save ----
    let draft = c.draft();
    model.invoke_save_profile();
    let log = c.pump();
    assert_eq!(
        log.iter()
            .filter(|r| matches!(r, Request::SaveProfile(p) if *p == draft))
            .count(),
        1
    );
    assert!(!model.get_unsaved());
    assert!(
        Ctx::previews(&log).is_empty(),
        "a preview after Save would start a new draft"
    );
    assert_eq!(
        c.fake.borrow().saved(&pid("gaming")).unwrap().layers[1].opacity,
        0.5
    );
    model.invoke_save_profile();
    assert!(c.pump().is_empty(), "there is nothing to save");

    // ---- Another look takes over at once; the changes wait for their look ----
    model.invoke_add_layer(LayerKind::Spectrum);
    c.pump();
    let edited = c.draft();
    assert_eq!(
        kinds(&edited),
        [EffectKind::Paint, EffectKind::Spectrum, EffectKind::Wave],
        "a full-key effect goes just above the Wave, under the Paint"
    );
    click(window, (90.0, 86.0));
    assert!(
        model.get_profile_menu_open(),
        "the switcher opens the profile menu"
    );
    shot_both("menu-profile", window);
    model.set_profile_menu_open(false);
    model.invoke_pick_profile("work".into());
    assert_eq!(model.get_prompt(), Prompt::None);
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("work") }));
    assert!(log.iter().all(|r| !matches!(r, Request::SaveProfile(_))));
    assert_eq!(model.get_profile_name(), "Work");
    assert!(!model.get_unsaved());
    let gaming = app.my_looks().remove(0);
    assert!(gaming.not_saved && !gaming.on_keyboard);
    assert_eq!(gaming.layers, edited.layers);

    model.invoke_pick_profile("gaming".into());
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("gaming") }));
    assert_eq!(Ctx::previews(&log), [&edited]);
    assert!(model.get_unsaved());
    assert_eq!(c.draft(), edited);

    // ---- Undo changes, and its toast ----
    model.invoke_revert_profile();
    let log = c.pump();
    assert!(log.contains(&Request::RevertProfile));
    assert!(!model.get_unsaved());
    assert_eq!(c.draft().layers, draft.layers);
    assert_eq!(
        shell(window).get_toast_text(),
        "Undid the changes to Gaming"
    );
    shell(window).invoke_toast_clicked();
    c.pump();
    assert!(model.get_unsaved());
    assert_eq!(c.draft(), edited);
}

/// The last keystroke is on disk when the window goes, and the next window starts from it.
#[test]
fn unsaved_changes_outlive_the_window() {
    let c = Ctx::on(Screen::Lighting);
    let model = c.model();
    model.invoke_set_layer_opacity(0.25);
    c.app.flush_drafts();
    let edited = c.draft();
    let again = Ctx::with_host(c.host.clone());
    again.fake.borrow_mut().devices = devices();
    again.pump();
    assert_eq!(again.draft(), edited);
    assert!(again.model().get_unsaved());
}
