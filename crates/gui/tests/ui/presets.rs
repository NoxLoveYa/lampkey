//! Presets: the library, trying, adding and saving.

mod online;

use crate::support::{
    daemon::{Ctx, pid},
    error, expire_error, go, settle, shell, shot, shot_both,
};
use gui::{LayerKind, PresetsModel, Prompt, Screen};
use led_core::{EffectKind, ipc::Request, preset::Preset};
use slint::{ComponentHandle, Model as _};

#[test]
fn browse_try_add_save_export_and_import() {
    let c = Ctx::on(Screen::Lighting);
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    let files = c.files();
    model.invoke_pick_profile("work".into());
    c.pump();
    // ---- Presets: browse, try, add, save, export and import ----
    let pm = window.global::<PresetsModel>();
    let key_of = |name: &str| -> String {
        pm.get_rows()
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no preset row named {name}"))
            .key
            .to_string()
    };
    let before = c.draft();
    assert!(!model.get_unsaved());
    go(window, Screen::Presets);
    c.pump();
    assert_eq!(app.preset_row_names(), BUILT_IN);
    assert_eq!(pm.get_rows().row_data(0).unwrap().heading, "BUILT IN  33");
    pm.invoke_select(key_of("Aurora").into());
    c.pump();
    assert_eq!(pm.get_title(), "Aurora");
    assert_eq!(pm.get_add_label(), "Add to profiles");
    shot_both("presets-library", window);
    pm.invoke_select(key_of("Ember ripple").into());
    c.pump();
    assert_eq!(pm.get_add_label(), "Add to Work");
    shot_both("presets-effect", window);

    // The detail card (`docs/PRESETS.md` §4.1): the stage, the facts, and a caption that says which board it shows.
    pm.invoke_select(key_of("Aurora").into());
    c.pump();
    assert_eq!(pm.get_subline(), "Profile · by led-setter");
    assert_eq!(
        (pm.get_facts_label().as_str(), pm.get_facts_text().as_str()),
        ("Layers", "Wave")
    );
    assert_eq!(pm.get_caption_lead(), "On your");
    assert!(
        pm.get_moving(),
        "a wave moves: the caption pill is the play button"
    );
    shot_both("presets-detail-v2-fits", window);
    pm.invoke_select(key_of("WASD focus").into());
    c.pump();
    assert!(!pm.get_moving(), "paint and a color are still");
    assert_eq!(pm.get_facts_text(), "Per-key paint, Static color");
    assert_eq!(
        pm.get_caption_lead(),
        "As made on",
        "keys the board lacks: it starts as made"
    );
    assert!(pm.get_note_warn() && pm.get_can_review());
    shot_both("presets-detail-v2-mapping", window);
    pm.invoke_select(key_of("Ocean wave").into());
    c.pump();
    assert_eq!(pm.get_subline(), "Effect · by led-setter");
    assert_eq!(pm.get_facts_label(), "Effect");
    assert_eq!(pm.get_facts_text(), "Wave · 3 colors · speed 0.8×");
    shot_both("presets-detail-v2-effect", window);
    pm.invoke_select(key_of("Ember ripple").into());
    c.pump();

    // Try on keyboard shows the preset unsaved; Stop gives the saved profile back.
    pm.invoke_try_on();
    let log = c.pump();
    let tried = Ctx::previews(&log).last().map(|p| (*p).clone()).unwrap();
    assert_eq!(tried.layers.len(), before.layers.len() + 1);
    assert_eq!(tried.layers[0].effect.kind(), EffectKind::Ripple);
    assert!(pm.get_trying());
    assert_eq!(pm.get_trying_name(), "Ember ripple");
    assert_eq!(c.draft(), before, "Try never touches the draft");
    shot("presets-try-dark");
    pm.invoke_try_stop();
    let log = c.pump();
    assert!(log.contains(&Request::RevertProfile), "{log:?}");
    assert!(!pm.get_trying());
    assert_eq!(c.draft(), before);
    assert!(!model.get_unsaved());

    // With edits in the draft, every way out of Try sends the draft back: another row, Esc-like Stop, leaving.
    model.invoke_add_layer(LayerKind::Breathing);
    c.pump();
    let edited = c.draft();
    assert_ne!(edited, before);
    pm.invoke_try_on();
    c.pump();
    pm.invoke_select(key_of("Aurora").into());
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(edited.clone()),
        "another row restores the draft with its edits"
    );
    assert!(!pm.get_trying());
    pm.invoke_try_on();
    let log = c.pump();
    assert_eq!(Ctx::previews(&log).last().unwrap().layers.len(), 1);
    go(window, Screen::Lighting);
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(edited.clone()),
        "leaving the view restores the draft with its edits"
    );
    assert!(!pm.get_trying());
    assert_eq!(c.draft(), edited);
    model.invoke_revert_profile();
    c.pump();
    assert_eq!(c.draft(), before);

    // Apply live off: the keyboard never showed the edits, so ending Try gives back the saved profile, and the
    // draft keeps its edits.
    model.invoke_set_apply_live(false);
    model.invoke_add_layer(LayerKind::Breathing);
    c.pump();
    let edited = c.draft();
    assert_ne!(edited, before);
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    pm.invoke_try_stop();
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(before.clone()),
        "the saved profile comes back, not the edits the keyboard never showed"
    );
    assert_eq!(c.draft(), edited, "the edits stay in the draft");
    model.invoke_set_apply_live(true);
    model.invoke_revert_profile();
    c.pump();
    assert_eq!(c.draft(), before);

    // Apply live on, an edit, Apply live off, then Try and Stop: the keyboard showed the edit, so it gets it back.
    model.invoke_add_layer(LayerKind::Breathing);
    c.pump();
    let edited = c.draft();
    model.invoke_set_apply_live(false);
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().unwrap().layers.len(),
        edited.layers.len() + 1,
        "the trial is built on what the keyboard shows"
    );
    pm.invoke_try_stop();
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(edited.clone()),
        "the edits the keyboard showed come back, not the saved profile"
    );
    assert_eq!(c.draft(), edited);
    model.invoke_set_apply_live(true);
    model.invoke_revert_profile();
    c.pump();
    assert_eq!(c.draft(), before);

    // Selecting another preset ends Try, so Keep cannot add a preset that is not on the keyboard.
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    assert!(pm.get_trying());
    pm.set_search("aur".into());
    pm.invoke_filters_changed();
    let log = c.pump();
    assert!(
        !pm.get_trying(),
        "a filter that moves the selection ends Try"
    );
    assert!(log.contains(&Request::RevertProfile), "{log:?}");
    pm.invoke_try_keep();
    let log = c.pump();
    assert!(
        !log.iter()
            .any(|r| matches!(r, Request::ImportProfile { .. })),
        "{log:?}"
    );
    assert_eq!(c.draft(), before, "Keep without a Try adds nothing");
    pm.set_search("".into());
    pm.invoke_filters_changed();
    c.pump();
    // Keep on the preset that is tried adds that one.
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    assert!(pm.get_trying(), "{}", pm.get_title());
    pm.invoke_try_keep();
    let log = c.pump();
    let kept = c.draft();
    assert_eq!(
        kept.layers.len(),
        before.layers.len() + 1,
        "{log:?} {}",
        error(window)
    );
    assert_eq!(kept.layers[0].effect.kind(), EffectKind::Ripple);
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(kept),
        "the keyboard ends on the draft with the layer"
    );
    assert!(!pm.get_trying());
    model.invoke_revert_profile();
    c.pump();
    go(window, Screen::Presets);
    c.pump();

    // The daemon switches the active profile while Try is up: Try ends, and nothing is sent to restore the old one.
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    assert!(pm.get_trying());
    {
        let mut fake = c.fake.borrow_mut();
        fake.active = pid("gaming");
        fake.draft = None;
    }
    let event = c.fake.borrow().active_event();
    c.app.handle(event);
    let log = c.pump();
    assert!(!pm.get_trying());
    assert!(!log.contains(&Request::RevertProfile), "{log:?}");
    model.invoke_pick_profile("work".into());
    c.pump();
    assert_eq!(model.get_profile_name(), "Work");
    assert_eq!(c.draft(), before);
    go(window, Screen::Presets);
    c.pump();

    // A profile preset made on another layout asks where its keys go; Cancel adds nothing.
    let map = window.global::<gui::Mapping>();
    pm.invoke_select(key_of("WASD focus").into());
    assert_eq!(row_warn(&pm, "WASD focus"), "1 key to map");
    // The detail offers the window by itself, too.
    assert!(pm.get_can_review());
    pm.invoke_review();
    c.pump();
    assert!(map.get_open() && map.get_title().contains("WASD focus"));
    map.invoke_cancel();
    c.pump();
    assert!(!map.get_open());
    pm.invoke_add();
    let log = c.pump();
    assert!(
        map.get_open() && map.get_title().contains("WASD focus"),
        "{}",
        map.get_title()
    );
    map.invoke_cancel();
    let log = [log, c.pump()].concat();
    assert!(!map.get_open());
    assert!(
        !log.iter()
            .any(|r| matches!(r, Request::ImportProfile { .. })),
        "Cancel adds nothing: {log:?}"
    );

    // Add a profile preset: a new profile through ImportProfile, then "Use now".
    go(window, Screen::Presets);
    c.pump();
    pm.invoke_select(key_of("Aurora").into());
    pm.invoke_add();
    let log = c.pump();
    let json = log
        .iter()
        .find_map(|r| match r {
            Request::ImportProfile { json } => Some(json.clone()),
            _ => None,
        })
        .expect("the preset goes to the daemon as a profile file");
    assert!(json.contains("Aurora"), "{json}");
    assert_eq!(shell(window).get_toast_text(), "Added Imported to profiles");
    assert_eq!(shell(window).get_toast_action(), "Use now");
    shot("presets-added-dark");
    shell(window).invoke_toast_clicked();
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile {
        id: pid("imported")
    }));
    model.invoke_pick_profile("work".into());
    c.pump();
    assert_eq!(model.get_profile_name(), "Work");

    // Add an effect preset: its layer goes where `insert_index` says and is selected in Lighting.
    let before = c.draft();
    go(window, Screen::Presets);
    c.pump();
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_add();
    c.pump();
    assert_eq!(shell(window).get_screen(), Screen::Lighting);
    let added = c.draft();
    assert_eq!(added.layers.len(), before.layers.len() + 1);
    assert_eq!(added.layers[0].effect.kind(), EffectKind::Ripple);
    assert_eq!(&added.layers[1..], &before.layers[..]);
    assert!(model.get_unsaved());

    // Save the layer as a preset: it shows under Yours, and its file is where the host keeps them.
    pm.invoke_open_save(1);
    assert!(pm.get_save_open());
    assert_eq!(pm.get_save_what(), 1);
    pm.set_save_name("Night ember".into());
    pm.invoke_save_edited();
    pm.invoke_save_tag_add("warm".into());
    pm.invoke_save_tag_add("Warm".into());
    assert_eq!(pm.get_save_tags().row_count(), 1, "a tag is added once");
    pm.set_save_desc("Rings that cool as they spread.".into());
    pm.invoke_save_edited();
    shot("presets-save-dark");
    pm.invoke_save_commit();
    c.pump();
    assert!(!pm.get_save_open());
    assert_eq!(
        std::fs::read_dir(c.host.presets()).unwrap().count(),
        1,
        "one file in the presets folder"
    );
    go(window, Screen::Presets);
    c.pump();
    assert_eq!(
        app.preset_row_names(),
        [BUILT_IN.as_slice(), &["Night ember"]].concat()
    );
    assert_eq!(pm.get_title(), "Night ember");
    assert_eq!(pm.get_chip(), "Yours");
    assert!(
        pm.get_reactive(),
        "a ripple listens to the keys: the Privacy fact shows"
    );
    assert_eq!(pm.get_subline(), "Effect");
    shot_both("presets-detail-v2-reactive", window);

    // Export, then import the file: the layer comes back as it was saved.
    let out = files.join("preset-export.json");
    let _ = std::fs::remove_file(&out);
    *c.host.save_to.borrow_mut() = Some(out.clone());
    pm.invoke_export_file();
    c.pump();
    let exported = Preset::parse(&std::fs::read_to_string(&out).unwrap(), 1_000_000).unwrap();
    exported.validate_for_sharing().unwrap();
    assert_eq!(exported.name, "Night ember");
    assert_eq!(exported.meta.tags, ["warm"]);
    let before = c.draft();
    *c.host.pick.borrow_mut() = Some(out);
    pm.invoke_import_file();
    c.pump();
    let imported = c.draft();
    assert_eq!(imported.layers.len(), before.layers.len() + 1);
    assert_eq!(imported.layers[0], exported.into_layer().unwrap());
    *c.host.pick.borrow_mut() = None;
    // A file that is no preset is refused with its name; nothing is sent.
    let junk = files.join("preset-junk.json");
    std::fs::write(&junk, "{\"not\":\"a preset\"}").unwrap();
    *c.host.pick.borrow_mut() = Some(junk);
    pm.invoke_import_file();
    assert!(c.pump().is_empty());
    assert!(
        error(window).contains("preset-junk.json"),
        "{}",
        error(window)
    );
    *c.host.pick.borrow_mut() = None;
    expire_error(window);
    // Delete asks first and removes the file.
    pm.invoke_delete_selected();
    assert_eq!(model.get_prompt(), Prompt::DeletePreset);
    model.invoke_prompt_primary_clicked();
    c.pump();
    assert_eq!(app.preset_row_names(), BUILT_IN);
    assert_eq!(std::fs::read_dir(c.host.presets()).unwrap().count(), 0);

    // The gallery's Presets tab lists effect presets and adds one straight away.
    model.invoke_revert_profile();
    c.pump();
    go(window, Screen::Lighting);
    model.set_gallery_open(true);
    pm.set_gallery_tab(1);
    settle();
    assert_eq!(
        pm.get_gallery_rows().row_count(),
        31,
        "built-in effects only"
    );
    shot("presets-gallery-dark");
    let before = c.draft();
    pm.invoke_gallery_pick(key_of("Ember ripple").into());
    c.pump();
    assert_eq!(c.draft().layers.len(), before.layers.len() + 1);
    assert!(!model.get_gallery_open());
    model.invoke_revert_profile();
    c.pump();
    pm.set_gallery_tab(0);
}

/// The presets compiled into the app, in list order: profiles, then effects.
const BUILT_IN: [&str; 33] = [
    "Aurora",
    "WASD focus",
    "Rainbow",
    "Ocean wave",
    "Synthwave",
    "Aurora wave",
    "Wildfire",
    "Glacier",
    "Forest",
    "Candy",
    "Sunset gradient",
    "Warm white",
    "Cool white",
    "Dusk",
    "Lagoon",
    "Cyber",
    "Calm blue",
    "Heartbeat",
    "Pastel breath",
    "Glowing coal",
    "Spectrum",
    "Pastel cycle",
    "Neon cycle",
    "Deep sea",
    "Ember ripple",
    "Ice ripple",
    "Toxic ripple",
    "Plasma ripple",
    "Afterglow",
    "Neon trail",
    "Embers",
    "Frost",
    "Movement keys",
];

fn row_warn(pm: &PresetsModel<'_>, name: &str) -> String {
    pm.get_rows()
        .iter()
        .find(|r| r.name == name)
        .map(|r| r.warn.to_string())
        .unwrap_or_default()
}
