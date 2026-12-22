//! My looks.

use crate::support::{
    daemon::{Ctx, pid},
    error, expire_error, shell, shot_both, ux_both,
};
use gui::{Prompt, Screen};
use led_core::ipc::Request;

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
    let log = c.pump();
    assert!(log.contains(&Request::GetProfile { id: pid("night") }));
    assert_eq!(model.get_pd_name(), "Night");
    assert!(!model.get_pd_active());
    assert!(
        model.get_pd_layers().contains("Breathing"),
        "{}",
        model.get_pd_layers()
    );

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

    // New, duplicate.
    model.invoke_new_profile();
    let log = c.pump();
    assert!(log.contains(&Request::CreateProfile {
        name: "New profile".into()
    }));
    assert!(model.get_renaming(), "a new profile asks for its name");
    assert_eq!(model.get_rename_text(), "New profile");
    model.invoke_commit_rename("Streaming".into());
    c.pump();
    model.invoke_duplicate_profile();
    let log = c.pump();
    assert!(matches!(log[0], Request::DuplicateProfile { .. }));
    assert!(app.profile_names().contains(&"Streaming copy".to_string()));

    // Export and import go through the host's file dialogs.
    let out = files.join("export-test.json");
    let _ = std::fs::remove_file(&out);
    *c.host.save_to.borrow_mut() = Some(out.clone());
    model.invoke_export_profile();
    c.pump();
    assert!(std::fs::read_to_string(&out).unwrap().contains("profile"));
    let input = files.join("import-test.json");
    std::fs::write(&input, "{\"a profile file\":1}").unwrap();
    *c.host.pick.borrow_mut() = Some(input);
    model.invoke_import_profile();
    let log = c.pump();
    assert!(log.contains(&Request::ImportProfile {
        json: "{\"a profile file\":1}".into()
    }));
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

    // Delete asks first.
    model.invoke_delete_profile();
    assert_eq!(model.get_prompt(), Prompt::DeleteProfile);
    c.pump();
    shot_both("confirm-delete", window);
    model.invoke_prompt_cancelled();
    assert!(c.pump().is_empty());
    model.invoke_delete_profile();
    model.invoke_prompt_primary_clicked();
    let log = c.pump();
    assert!(log.contains(&Request::DeleteProfile {
        id: pid("imported")
    }));
    assert!(!app.profile_names().contains(&"Imported".to_string()));

    // Edit lighting on another profile makes it active and opens Lighting.
    model.invoke_select_profile("work".into());
    c.pump();
    model.invoke_edit_lighting();
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("work") }));
    assert_eq!(shell(window).get_screen(), Screen::Lighting);
    assert_eq!(model.get_profile_name(), "Work");
}
