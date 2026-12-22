//! No dialog acts on a key meant for something else.

use std::{cell::Cell, rc::Rc};

use gui::{
    FocusMode, LayersUi, LookDialog, LooksUi, PickRow, PresetsUi, Screen, Sdk, SdkPhase,
    SettingsDialog, SettingsUi, Switches,
};
use slint::{ComponentHandle, ModelRc, VecModel, platform::Key};

use crate::support::{daemon::Ctx, go, press_key, settle};

fn typing(c: &Ctx) -> bool {
    c.window.global::<FocusMode>().get_typing()
}

/// The focus goes into the search of Presets, and the screen goes while it is there.
fn a_field_on_a_screen_that_is_gone() -> Ctx {
    let c = Ctx::on(Screen::Presets);
    c.pump();
    for _ in 0..40 {
        press_key(&c.window, Key::Tab);
        if typing(&c) {
            break;
        }
    }
    assert!(typing(&c), "no field found");
    go(&c.window, Screen::Lighting);
    c.pump();
    settle();
    c
}

/// Which button of the dialog was taken.
#[derive(Clone, Default)]
struct Taken {
    main: Rc<Cell<bool>>,
    cancel: Rc<Cell<bool>>,
}

impl Taken {
    fn main(&self) -> impl Fn() + 'static {
        let flag = self.main.clone();
        move || flag.set(true)
    }

    fn cancel(&self) -> impl Fn() + 'static {
        let flag = self.cancel.clone();
        move || flag.set(true)
    }
}

/// Opens a dialog with `open`, goes `tabs` times on to its Cancel button and presses Enter.
fn enter_on_cancel(name: &str, own_focus: bool, tabs: usize, open: impl Fn(&Ctx, &Taken)) {
    let c = a_field_on_a_screen_that_is_gone();
    let taken = Taken::default();
    open(&c, &taken);
    settle();
    settle();
    assert_eq!(c.window.global::<FocusMode>().get_dialogs(), 1, "{name}");
    let typing_when_open = typing(&c);
    for _ in 0..tabs {
        press_key(&c.window, Key::Tab);
    }
    press_key(&c.window, Key::Return);
    assert!(
        !taken.main.get(),
        "{name}: Enter on Cancel did the main thing"
    );
    assert!(taken.cancel.get(), "{name}: Enter on Cancel did not cancel");
    assert_eq!(typing_when_open, own_focus, "{name}: a field has the focus");
}

fn looks(c: &Ctx, dialog: LookDialog, taken: &Taken) {
    let ui = c.window.global::<LooksUi>();
    ui.on_dialog_accepted(taken.main());
    ui.on_dialog_cancelled(taken.cancel());
    ui.set_name("Work".into());
    ui.set_name_fits(true);
    ui.set_dialog(dialog);
}

#[test]
fn settings() {
    enter_on_cancel("reset", false, 1, |c, taken| {
        let ui = c.window.global::<SettingsUi>();
        ui.on_reset(taken.main());
        ui.set_dialog(SettingsDialog::Reset);
        // Cancel has no callback: the dialog closes and nothing is reset.
        taken.cancel.set(true);
    });
}

#[test]
fn my_looks() {
    enter_on_cancel("delete", false, 1, |c, t| looks(c, LookDialog::Delete, t));
    enter_on_cancel("rename", true, 1, |c, t| looks(c, LookDialog::Rename, t));
}

#[test]
fn presets() {
    enter_on_cancel("rename preset", true, 1, |c, taken| {
        let ui = c.window.global::<PresetsUi>();
        ui.on_rename_done(taken.main());
        ui.on_rename_cancelled(taken.cancel());
        ui.set_rename_open(true);
    });
    enter_on_cancel("delete preset", false, 1, |c, taken| {
        let ui = c.window.global::<PresetsUi>();
        ui.on_delete_done(taken.main());
        ui.on_delete_cancelled(taken.cancel());
        ui.set_delete_open(true);
    });
}

#[test]
fn layers() {
    enter_on_cancel("rename layer", true, 1, |c, taken| {
        let ui = c.window.global::<LayersUi>();
        ui.on_rename(taken.main());
        ui.on_rename_cancel(taken.cancel());
        ui.set_rename_open(true);
    });
    enter_on_cancel("save layer", true, 1, |c, taken| {
        let ui = c.window.global::<LayersUi>();
        ui.on_save(taken.main());
        ui.on_save_cancel(taken.cancel());
        ui.set_save_open(true);
    });
    enter_on_cancel("replace preset", false, 1, |c, taken| {
        let ui = c.window.global::<LayersUi>();
        ui.on_replace(taken.main());
        ui.on_replace_cancel(taken.cancel());
        ui.set_replace_open(true);
    });
}

#[test]
fn driver() {
    enter_on_cancel("driver", false, 1, |c, taken| {
        let sdk = c.window.global::<Sdk>();
        sdk.on_primary_clicked(taken.main());
        sdk.on_cancel_clicked(taken.cancel());
        sdk.set_primary("Install".into());
        sdk.set_cancel_text("Cancel".into());
        sdk.set_can_cancel(true);
        sdk.set_phase(SdkPhase::Consent);
    });
}

#[test]
fn switches() {
    // From the search: the link under the list, then Close.
    enter_on_cancel("switches", true, 2, |c, taken| {
        let ui = c.window.global::<Switches>();
        ui.on_pick_highlighted(taken.main());
        ui.on_import_switch(taken.main());
        ui.on_close_picker(taken.cancel());
        ui.set_rows(ModelRc::new(VecModel::from(vec![PickRow::default()])));
        ui.set_highlight(0);
        ui.set_picker_open(true);
    });
}
