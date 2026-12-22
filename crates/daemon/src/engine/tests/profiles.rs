//! Profile, draft and settings requests through the engine, with a fake board and the files on a temp folder.

use effects::scale_brightness;
use led_core::{
    EffectSpec, Layer, Profile, ProfileId, Settings,
    device::Event,
    profile::{ActiveProfile, ProfileList},
    settings::OnExit,
};

use super::*;

fn one_board() -> Rig {
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    r
}

fn list(r: &Rig) -> ProfileList {
    match r.req(Request::ListProfiles) {
        Response::Profiles(list) => list,
        other => panic!("expected Profiles, got {other:?}"),
    }
}

fn active(r: &Rig) -> ActiveProfile {
    list(r).active
}

fn get(r: &Rig, id: &ProfileId) -> Profile {
    match r.req(Request::GetProfile { id: id.clone() }) {
        Response::Profile(p) => p,
        other => panic!("expected Profile, got {other:?}"),
    }
}

/// The saved copy of the active profile.
fn saved(r: &Rig) -> Profile {
    get(r, &active(r).id)
}

fn create(r: &Rig, name: &str) -> Profile {
    match r.req(Request::CreateProfile { name: name.into() }) {
        Response::Profile(p) => p,
        other => panic!("expected Profile, got {other:?}"),
    }
}

fn solid(color: Rgb) -> Vec<Layer> {
    vec![Layer::new(EffectSpec::solid(color))]
}

/// Saves `color` as the whole of profile `id`.
fn save_color(r: &Rig, id: &ProfileId, color: Rgb) {
    let mut profile = get(r, id);
    profile.layers = solid(color);
    assert_eq!(r.req(Request::SaveProfile(profile)), Response::Ok);
}

fn is_error(response: &Response) -> bool {
    matches!(response, Response::Error(_))
}

fn paint(keys: &[(KeyId, Rgb)]) -> Request {
    Request::SetKeyColors {
        device: Rig::id("A"),
        keys: keys.iter().copied().collect(),
    }
}

fn profile_files(r: &Rig) -> Vec<PathBuf> {
    let dir = r.dir.path().join("cfg").join("profiles");
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|d| d.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    files.sort();
    files
}

#[test]
fn a_look_is_not_deleted_as_unused_while_it_is_on_the_keyboard() {
    let r = one_board();
    let made = create(&r, "Left over");
    let first = active(&r).id;
    let use_it = |id: &ProfileId| {
        let request = Request::SetActiveProfile { id: id.clone() };
        assert_eq!(r.req(request), Response::Ok);
    };
    let delete = || {
        r.req(Request::DeleteUnused {
            id: made.id.clone(),
        })
    };
    use_it(&made.id);
    assert!(is_error(&delete()));
    use_it(&first);
    assert_eq!(delete(), Response::Ok);
    assert!(list(&r).profiles.iter().all(|p| p.id != made.id));
}

// --- the profile list -------------------------------------------------------------------------------------

#[test]
fn first_run_makes_a_default_profile_on_disk_and_shows_it() {
    let r = one_board();
    let list = list(&r);
    assert_eq!(list.profiles.len(), 1);
    assert_eq!(list.profiles[0].name, "Default");
    assert_eq!(
        list.active,
        ActiveProfile {
            id: list.profiles[0].id.clone(),
            unsaved: false
        }
    );
    assert_eq!(profile_files(&r).len(), 1);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn create_duplicate_rename_export_import_and_delete_round_trip() {
    let r = one_board();
    let made = create(&r, "Work");
    assert_eq!(made.name, "Work");
    assert_eq!(get(&r, &made.id), made);
    assert_eq!(list(&r).profiles.len(), 2);
    assert_eq!(
        active(&r).id,
        list(&r).profiles[0].id,
        "creating does not activate"
    );
    assert_ne!(active(&r).id, made.id);

    let copy = match r.req(Request::DuplicateProfile {
        id: made.id.clone(),
    }) {
        Response::Profile(p) => p,
        other => panic!("{other:?}"),
    };
    assert_eq!(copy.name, "Work copy");
    assert_ne!(copy.id, made.id);

    assert_eq!(
        r.req(Request::RenameProfile {
            id: copy.id.clone(),
            name: "Play".into()
        }),
        Response::Ok
    );
    assert_eq!(get(&r, &copy.id).name, "Play");
    assert!(is_error(&r.req(Request::RenameProfile {
        id: copy.id.clone(),
        name: String::new()
    })));

    let Response::ProfileJson(json) = r.req(Request::ExportProfile {
        id: copy.id.clone(),
    }) else {
        panic!("expected ProfileJson")
    };
    let Response::Profile(imported) = r.req(Request::ImportProfile { json }) else {
        panic!("expected the import to work")
    };
    assert_ne!(imported.id, copy.id, "an import gets a new id");
    assert_eq!(imported.name, "Play 2", "a name clash gets a suffix");
    assert!(is_error(
        &r.req(Request::ImportProfile { json: "{".into() })
    ));

    assert_eq!(profile_files(&r).len(), 4);
    assert_eq!(
        r.req(Request::DeleteProfile {
            id: imported.id.clone()
        }),
        Response::Ok
    );
    assert_eq!(profile_files(&r).len(), 3);
    assert!(is_error(&r.req(Request::GetProfile { id: imported.id })));
}

#[test]
fn the_last_profile_cannot_be_deleted() {
    let r = one_board();
    let only = active(&r).id;
    assert!(is_error(&r.req(Request::DeleteProfile { id: only })));
    assert_eq!(list(&r).profiles.len(), 1);
}

#[test]
fn deleting_the_active_profile_activates_the_first_remaining_one() {
    let r = one_board();
    let other = create(&r, "Zed");
    let default = active(&r).id;
    save_color(&r, &other.id, BLUE);
    assert_eq!(
        r.req(Request::SetActiveProfile {
            id: other.id.clone()
        }),
        Response::Ok
    );
    assert_eq!(r.colors("A"), vec![BLUE; 4]);
    assert_eq!(r.req(Request::DeleteProfile { id: other.id }), Response::Ok);
    assert_eq!(active(&r).id, default);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

// --- switching ----------------------------------------------------------------------------------------------

#[test]
fn switching_the_active_profile_changes_what_the_board_shows() {
    let r = one_board();
    let red = create(&r, "Red");
    let blue = create(&r, "Blue");
    save_color(&r, &red.id, RED);
    save_color(&r, &blue.id, BLUE);

    assert_eq!(
        r.req(Request::SetActiveProfile { id: red.id.clone() }),
        Response::Ok
    );
    assert_eq!(r.colors("A"), vec![RED; 4]);
    assert_eq!(
        r.req(Request::SetActiveProfile {
            id: blue.id.clone()
        }),
        Response::Ok
    );
    assert_eq!(r.colors("A"), vec![BLUE; 4]);
    assert_eq!(active(&r).id, blue.id);
    assert!(is_error(&r.req(Request::SetActiveProfile {
        id: ProfileId::new("nope").unwrap()
    })));
    assert_eq!(active(&r).id, blue.id, "a failed switch changes nothing");
}

#[test]
fn the_active_profile_is_remembered_across_a_restart() {
    let r = one_board();
    let other = create(&r, "Other");
    save_color(&r, &other.id, GREEN);
    r.req(Request::SetActiveProfile {
        id: other.id.clone(),
    });
    let r = r.restart();
    r.plug("A");
    assert_eq!(active(&r).id, other.id);
    assert_eq!(r.colors("A"), vec![GREEN; 4]);
}

// --- the draft -----------------------------------------------------------------------------------------------

#[test]
fn a_preview_shows_without_writing_and_revert_and_save_end_it() {
    let r = one_board();
    let before = fs::read_to_string(&profile_files(&r)[0]).unwrap();
    let mut draft = saved(&r);
    draft.layers = solid(RED);

    assert_eq!(r.req(Request::PreviewProfile(draft.clone())), Response::Ok);
    assert_eq!(r.colors("A"), vec![RED; 4]);
    assert!(active(&r).unsaved);
    assert_eq!(fs::read_to_string(&profile_files(&r)[0]).unwrap(), before);
    assert_eq!(
        saved(&r).layers,
        solid(DEFAULT_COLOR),
        "the saved profile is untouched"
    );

    // Revert: the saved profile again, and the reply carries it.
    let Response::Profile(back) = r.req(Request::RevertProfile) else {
        panic!("expected Profile")
    };
    assert_eq!(back.layers, solid(DEFAULT_COLOR));
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
    assert!(!active(&r).unsaved);

    // Save: written, and no longer a draft.
    assert_eq!(r.req(Request::PreviewProfile(draft.clone())), Response::Ok);
    assert_eq!(r.req(Request::SaveProfile(draft)), Response::Ok);
    assert!(!active(&r).unsaved);
    assert_eq!(r.colors("A"), vec![RED; 4]);
    assert_eq!(saved(&r).layers, solid(RED));
    assert_ne!(fs::read_to_string(&profile_files(&r)[0]).unwrap(), before);
}

#[test]
fn only_the_active_and_valid_profile_can_be_previewed() {
    let r = one_board();
    let other = create(&r, "Other");
    assert!(is_error(&r.req(Request::PreviewProfile(other))));
    let mut bad = saved(&r);
    bad.brightness = 2.0;
    assert!(is_error(&r.req(Request::PreviewProfile(bad))));
    assert!(!active(&r).unsaved);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn a_draft_ends_when_another_profile_is_activated_or_its_own_is_deleted() {
    let r = one_board();
    let default = active(&r).id;
    let other = create(&r, "Other");

    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    assert!(active(&r).unsaved);
    r.req(Request::SetActiveProfile {
        id: other.id.clone(),
    });
    assert!(!active(&r).unsaved, "SetActiveProfile drops the draft");
    r.req(Request::SetActiveProfile {
        id: default.clone(),
    });
    assert_eq!(
        r.colors("A"),
        vec![DEFAULT_COLOR; 4],
        "and the old draft did not come back"
    );

    // Activating the profile that is already active drops its draft too.
    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    r.req(Request::SetActiveProfile { id: default });
    assert!(!active(&r).unsaved);

    // Deleting the profile the draft belongs to.
    r.req(Request::SetActiveProfile {
        id: other.id.clone(),
    });
    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    assert!(active(&r).unsaved);
    assert_eq!(r.req(Request::DeleteProfile { id: other.id }), Response::Ok);
    assert!(!active(&r).unsaved);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn deleting_the_active_profile_ends_its_draft_even_when_settings_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("cfg");
    fs::create_dir_all(&cfg).unwrap();
    // A settings file from a newer version is never written over, so the new active profile cannot be saved.
    // The profile is gone all the same: no error, which would have the GUI put it back.
    fs::write(cfg.join("settings.json"), r#"{"schema":99,"settings":"x"}"#).unwrap();
    let r = Rig::start(
        Fake::new(vec![board("A", "ansi", LayoutStatus::Exact)]),
        dir,
        true,
    );
    r.plug("A");
    let default = active(&r).id;
    let other = create(&r, "Other");

    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    assert!(active(&r).unsaved);
    let delete = Request::DeleteProfile {
        id: default.clone(),
    };
    assert_eq!(r.req(delete), Response::Ok);
    let now = list(&r);
    assert_eq!(
        now.active,
        ActiveProfile {
            id: other.id,
            unsaved: false
        }
    );
    assert!(now.profiles.iter().all(|p| p.id != default));
    // The board shows the new active profile (a fresh one), not the painted draft of the deleted one.
    assert!(!r.colors("A").contains(&RED), "the draft is gone");
}

#[test]
fn a_draft_ends_when_its_connection_closes() {
    let r = one_board();
    let gui = Client::new();
    let mut draft = saved(&r);
    draft.layers = solid(RED);
    assert_eq!(
        r.engine.request(&gui, Request::PreviewProfile(draft)),
        Response::Ok
    );
    assert_eq!(r.colors("A"), vec![RED; 4]);

    r.engine.client_gone(gui.id);
    assert!(!active(&r).unsaved);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn a_draft_stays_while_another_connection_closes() {
    let r = one_board();
    let other = Client::new();
    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    r.engine.client_gone(other.id);
    assert!(active(&r).unsaved);
}

#[test]
fn renaming_keeps_the_draft_and_gives_it_the_new_name() {
    let r = one_board();
    let id = active(&r).id;
    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    assert_eq!(
        r.req(Request::RenameProfile {
            id,
            name: "Renamed".into()
        }),
        Response::Ok
    );
    assert!(active(&r).unsaved);
    // The draft is what gets saved: its edits and the new name both survive.
    let Response::Profile(back) = r.req(Request::RevertProfile) else {
        panic!("expected Profile")
    };
    assert_eq!(back.name, "Renamed");
}

// --- M1 painting edits the draft ------------------------------------------------------------------------------

#[test]
fn key_colors_go_into_the_draft_and_merge_into_one_paint_layer() {
    let r = one_board();
    assert_eq!(r.req(paint(&[(KeyId::KeyA, RED)])), Response::Ok);
    let d = DEFAULT_COLOR;
    assert_eq!(r.colors("A"), [RED, d, d, d]);
    assert!(active(&r).unsaved);
    assert_eq!(saved(&r).layers, solid(d), "nothing was saved");

    assert_eq!(
        r.req(paint(&[(KeyId::Space, BLUE), (KeyId::KeyA, GREEN)])),
        Response::Ok
    );
    assert_eq!(r.colors("A"), [GREEN, d, d, BLUE]);

    // Revert drops the paint.
    let Response::Profile(back) = r.req(Request::RevertProfile) else {
        panic!("expected Profile")
    };
    assert_eq!(back.layers, solid(d));
    assert_eq!(r.colors("A"), vec![d; 4]);
}

#[test]
fn a_painted_draft_is_saved_with_save_profile() {
    let r = one_board();
    r.req(paint(&[(KeyId::KeyA, RED)]));
    let mut draft = saved(&r);
    // What the GUI would send: the saved profile plus the paint layer it was told about.
    draft.layers.insert(
        0,
        Layer::new(EffectSpec::Paint {
            keys: [(KeyId::KeyA, RED)].into(),
        }),
    );
    assert_eq!(r.req(Request::SaveProfile(draft.clone())), Response::Ok);
    assert!(!active(&r).unsaved);
    assert_eq!(saved(&r), draft);
    assert_eq!(
        r.colors("A"),
        [RED, DEFAULT_COLOR, DEFAULT_COLOR, DEFAULT_COLOR]
    );
}

#[test]
fn static_color_replaces_the_layers_and_set_frame_makes_one_paint_layer() {
    let r = one_board();
    r.req(paint(&[(KeyId::KeyA, RED)]));
    assert_eq!(
        r.req(Request::SetStaticColor {
            device: Rig::id("A"),
            color: GREEN
        }),
        Response::Ok
    );
    assert_eq!(r.colors("A"), vec![GREEN; 4]);
    assert!(active(&r).unsaved);

    let colors = [RED, GREEN, BLUE, Rgb::WHITE];
    assert_eq!(
        r.req(Request::SetFrame {
            device: Rig::id("A"),
            frame: frame_of(&colors)
        }),
        Response::Ok
    );
    assert_eq!(r.colors("A"), colors);
    assert_eq!(
        r.req(Request::GetFrame {
            device: Rig::id("A")
        }),
        Response::Frame(frame_of(&colors))
    );
    assert!(matches!(
        r.req(Request::SetFrame {
            device: Rig::id("A"),
            frame: frame_of(&colors[..3])
        }),
        Response::Error(_)
    ));
    assert_eq!(r.colors("A"), colors, "a refused frame changes nothing");
    assert_eq!(saved(&r).layers, solid(DEFAULT_COLOR));
}

#[test]
fn more_paint_keys_than_a_layer_holds_are_refused() {
    use led_core::effect::MAX_PAINT_KEYS;
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact)]);
    r.plug("A");
    let keys: BTreeMap<KeyId, Rgb> = (0..=MAX_PAINT_KEYS as u16)
        .map(|n| (KeyId::Grid(n), RED))
        .collect();
    let reply = r.req(Request::SetKeyColors {
        device: Rig::id("A"),
        keys,
    });
    assert!(is_error(&reply), "{reply:?}");
    assert!(!active(&r).unsaved);
}

// --- events -----------------------------------------------------------------------------------------------------

fn profile_events(r: &Rig) -> Vec<Event> {
    r.events()
        .into_iter()
        .filter(|e| matches!(e, Event::ProfilesChanged | Event::ActiveProfile(_)))
        .collect()
}

#[test]
fn profile_subscribers_hear_about_lists_and_the_active_profile() {
    let r = one_board();
    assert_eq!(r.req(Request::Subscribe(Topic::Profiles)), Response::Ok);
    assert!(profile_events(&r).is_empty(), "nothing yet");

    let made = create(&r, "Two");
    assert_eq!(profile_events(&r), [Event::ProfilesChanged]);

    r.req(Request::SetActiveProfile {
        id: made.id.clone(),
    });
    assert_eq!(
        profile_events(&r),
        [Event::ActiveProfile(ActiveProfile {
            id: made.id.clone(),
            unsaved: false
        })]
    );

    // A draft marks the active profile unsaved, once, however many edits follow.
    r.req(paint(&[(KeyId::KeyA, RED)]));
    r.req(paint(&[(KeyId::KeyZ, RED)]));
    assert_eq!(
        profile_events(&r),
        [Event::ActiveProfile(ActiveProfile {
            id: made.id.clone(),
            unsaved: true
        })]
    );
    r.req(Request::RevertProfile);
    assert_eq!(
        profile_events(&r),
        [Event::ActiveProfile(ActiveProfile {
            id: made.id.clone(),
            unsaved: false
        })]
    );

    r.req(Request::RenameProfile {
        id: made.id.clone(),
        name: "2".into(),
    });
    r.req(Request::DeleteProfile { id: made.id });
    let events = profile_events(&r);
    assert_eq!(events.first(), Some(&Event::ProfilesChanged));
    assert!(events.iter().any(|e| matches!(e, Event::ActiveProfile(_))));

    assert_eq!(r.req(Request::Unsubscribe(Topic::Profiles)), Response::Ok);
    create(&r, "Three");
    assert!(profile_events(&r).is_empty());
}

#[test]
fn the_tray_is_told_the_profiles_and_the_status() {
    let r = one_board();
    let made = create(&r, "Zed");
    r.req(Request::SetActiveProfile {
        id: made.id.clone(),
    });
    let tray = r.host.tray.lock().unwrap();
    let last = tray.last().expect("the tray model was published");
    assert_eq!(last.status, "Fake A \u{b7} Zed");
    assert_eq!(last.active.as_deref(), Some(made.id.as_str()));
    let names: Vec<&str> = last.profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Default", "Zed"]);
    let published = tray.len();
    drop(tray);
    // Nothing changed: nothing is sent.
    r.req(Request::ListProfiles);
    assert_eq!(r.host.tray.lock().unwrap().len(), published);
}

// --- settings -----------------------------------------------------------------------------------------------------

#[test]
fn settings_round_trip_persist_and_reach_the_host() {
    let r = one_board();
    assert_eq!(
        r.req(Request::GetSettings),
        Response::Settings(Settings::default())
    );
    let changed = Settings {
        fps_cap: 15,
        pause_when_locked: false,
        on_exit: OnExit::Keep,
        ..Settings::default()
    };
    assert_eq!(r.req(Request::SetSettings(changed.clone())), Response::Ok);
    assert_eq!(
        r.req(Request::GetSettings),
        Response::Settings(changed.clone())
    );
    assert_eq!(r.host.settings.lock().unwrap().last(), Some(&changed));

    let stored = fs::read_to_string(r.dir.path().join("cfg").join("settings.json")).unwrap();
    assert!(
        stored.contains("\"fps_cap\": 15") || stored.contains("\"fps_cap\":15"),
        "{stored}"
    );

    let r = r.restart();
    assert_eq!(r.req(Request::GetSettings), Response::Settings(changed));
}

#[test]
fn invalid_settings_are_refused_and_nothing_changes() {
    let r = one_board();
    for bad in [
        Settings {
            fps_cap: 45,
            ..Settings::default()
        },
        Settings {
            brightness: 1.5,
            ..Settings::default()
        },
    ] {
        assert!(is_error(&r.req(Request::SetSettings(bad))));
    }
    assert_eq!(
        r.req(Request::GetSettings),
        Response::Settings(Settings::default())
    );
}

#[test]
fn brightness_scales_what_the_board_gets_but_not_the_profile() {
    let r = one_board();
    let settings = Settings {
        brightness: 0.5,
        ..Settings::default()
    };
    assert_eq!(r.req(Request::SetSettings(settings)), Response::Ok);
    let mut half = Frame::filled(4, DEFAULT_COLOR);
    scale_brightness(&mut half, 0.5);
    assert_ne!(half[0], DEFAULT_COLOR);
    assert_eq!(
        r.colors("A"),
        half.to_vec(),
        "the global brightness applies live"
    );

    // Profile brightness multiplies with it.
    let mut quarter = saved(&r);
    quarter.brightness = 0.5;
    assert_eq!(r.req(Request::PreviewProfile(quarter)), Response::Ok);
    let mut want = Frame::filled(4, DEFAULT_COLOR);
    scale_brightness(&mut want, 0.25);
    assert_eq!(r.colors("A"), want.to_vec());
    assert_eq!(saved(&r).brightness, 1.0);
}
