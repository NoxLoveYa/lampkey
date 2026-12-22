//! My looks.

use crate::support::{
    daemon::{Ctx, pid},
    error, expire_error, shell, shot_both, ux_both,
};
use gui::{Prompt, Screen, app::LookState};
use led_core::{EffectSpec, Layer, Profile, Rgb, ipc::Request, profile_file::ProfileFile};

#[test]
fn the_list_of_looks() {
    let c = Ctx::on(Screen::Lighting);
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    let files = c.files();
    // ---- Profiles screen ----
    model.invoke_manage_profiles();
    assert_eq!(shell(window).get_screen(), Screen::Looks);
    c.pump();
    assert_eq!(app.profile_names(), ["Gaming", "Night", "Work"]);
    assert_eq!(model.get_pd_name(), "Gaming");
    assert!(model.get_pd_active());
    assert_eq!(model.get_pd_status(), "Active on Wooting 60HE");
    assert!(
        model.get_pd_thumb_w() > 100.0 && model.get_pd_thumb_h() > 50.0,
        "the detail card tells the size its picture is shown at"
    );
    shot_both("profiles", window);
    ux_both("profiles", window);

    model.invoke_select_profile("night".into());
    c.pump();
    assert_eq!(model.get_pd_name(), "Night");
    assert!(!model.get_pd_active());
    assert!(
        model.get_pd_layers().contains("Breathing"),
        "{}",
        model.get_pd_layers()
    );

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
    model.invoke_start_rename();
    assert!(model.get_renaming());
    model.invoke_commit_rename("Bedtime".into());
    let log = c.pump();
    assert!(log.contains(&Request::RenameProfile {
        id: pid("night"),
        name: "Bedtime".into()
    }));
    assert_eq!(model.get_pd_name(), "Bedtime");
    assert!(!model.get_renaming());
    model.invoke_start_rename();
    model.invoke_commit_rename("   ".into());
    assert!(error(window).contains("1 to 64"));
    model.invoke_cancel_rename();
    expire_error(window);

    // New goes on the keyboard; a duplicate does not.
    model.invoke_new_profile();
    let log = c.pump();
    assert_eq!(imported(&log).name, "New look");
    assert!(
        log.iter()
            .any(|r| matches!(r, Request::SetActiveProfile { .. }))
    );
    assert_eq!(model.get_pd_name(), "New look");
    assert!(model.get_pd_active());
    model.invoke_duplicate_profile();
    let log = c.pump();
    assert_eq!(imported(&log).name, "New look copy");
    assert!(
        log.iter()
            .all(|r| !matches!(r, Request::SetActiveProfile { .. }))
    );
    assert_eq!(model.get_pd_name(), "New look copy");
    assert_eq!(
        shell(window).get_toast_text(),
        "Added New look copy to My looks"
    );

    // Export and import go through the host's file dialogs.
    let out = files.join("export-test.json");
    *c.host.save_to.borrow_mut() = Some(out.clone());
    model.invoke_export_profile();
    assert!(c.pump().is_empty(), "the GUI writes the file itself");
    let written = ProfileFile::from_json(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(written.name, "New look copy");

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
    model.invoke_import_profile();
    let log = c.pump();
    assert!(log.contains(&Request::ImportProfile { json }));
    assert_eq!(model.get_pd_name(), "Imported");
    // A cancelled dialog sends nothing.
    *c.host.pick.borrow_mut() = None;
    model.invoke_import_profile();
    assert!(c.pump().is_empty());
    // A file over the daemon's limit is refused in the GUI; nothing is sent.
    let big = files.join("big-import-test.json");
    std::fs::write(&big, vec![b' '; 1_100_000]).unwrap();
    *c.host.pick.borrow_mut() = Some(big);
    model.invoke_import_profile();
    assert!(c.pump().is_empty());
    assert!(
        error(window).contains("too large to be a profile"),
        "{}",
        error(window)
    );
    *c.host.pick.borrow_mut() = None;
    expire_error(window);

    // Delete asks first; the toast after it brings the look back.
    let id = app
        .my_looks()
        .into_iter()
        .find(|l| l.name == "Imported")
        .unwrap()
        .id;
    model.invoke_delete_profile();
    assert_eq!(model.get_prompt(), Prompt::DeleteProfile);
    c.pump();
    shot_both("confirm-delete", window);
    model.invoke_prompt_cancelled();
    assert!(c.pump().is_empty());
    model.invoke_delete_profile();
    model.invoke_prompt_primary_clicked();
    let log = c.pump();
    assert!(log.contains(&Request::DeleteProfile { id }));
    assert!(!app.profile_names().contains(&"Imported".to_string()));
    assert_eq!(shell(window).get_toast_text(), "Deleted Imported");
    assert_eq!(shell(window).get_toast_action(), "Undo");
    shell(window).invoke_toast_clicked();
    let log = c.pump();
    assert_eq!(imported(&log).name, "Imported");
    assert!(app.profile_names().contains(&"Imported".to_string()));

    // Edit lighting on another look puts it on the keyboard and opens Lighting.
    model.invoke_select_profile("work".into());
    c.pump();
    model.invoke_edit_lighting();
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("work") }));
    assert_eq!(shell(window).get_screen(), Screen::Lighting);
    assert_eq!(model.get_profile_name(), "Work");
}

/// The profile file of the only import in `log`.
fn imported(log: &[Request]) -> ProfileFile {
    let mut files = log.iter().filter_map(|r| match r {
        Request::ImportProfile { json } => Some(ProfileFile::from_json(json).unwrap()),
        _ => None,
    });
    let file = files.next().expect("an import");
    assert!(files.next().is_none(), "one import: {log:?}");
    file
}
