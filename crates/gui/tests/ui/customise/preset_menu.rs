//! The preset menu of the inspector from before v3, on the stub of the Lighting screen. It goes with
//! `ui/lighting.slint` and `app/layer_presets.rs` once the picker has its own.

use crate::support::{
    click,
    daemon::{Ctx, pid},
    go, press_key, press_text, settle, shell,
};
use gui::{LayerKind, PresetsModel, Screen};
use slint::{ComponentHandle, Model as _};

/// The checks of a step that must all be listed when some fail, so one run says which findings are still open.
#[derive(Default)]
struct Checks(Vec<String>);

impl Checks {
    fn that(&mut self, ok: bool, what: impl FnOnce() -> String) {
        if !ok {
            self.0.push(what());
        }
    }

    fn done(self, step: &str) {
        assert!(self.0.is_empty(), "{step}:\n  {}", self.0.join("\n  "));
    }
}

/// Where the footer's "Save as presetΓÇª" and "All presets" buttons of the open menu are, in the 1100 x 700 window with
/// one Wave layer selected.
const MENU_SAVE_AT: (f32, f32) = (850.0, 614.0);
const MENU_ALL_AT: (f32, f32) = (1000.0, 614.0);

/// The inspector's Preset menu on the real lists (`app/layer_presets.rs`): the rows, the counts and the current row
/// from the built-in presets and a preset of Yours; the name a layer takes; the Undo toast; and where the keyboard
/// goes when the menu closes.
#[test]
fn the_preset_menu_of_the_old_inspector() {
    let c = &Ctx::on(Screen::Lighting);
    let (window, app) = (&c.window, &c.app);
    let (model, pm) = (&c.model(), &window.global::<PresetsModel>());
    model.invoke_pick_profile("work".into());
    c.pump();
    let mut ck = Checks::default();
    let active = c.fake.borrow().active.clone();
    let saved_before = c.fake.borrow().saved.clone();
    go(window, Screen::Lighting);
    c.pump();
    let fresh_wave = || {
        while model.get_layers().row_count() > 0 {
            model.invoke_delete_layer(0);
        }
        model.invoke_add_layer(LayerKind::Wave);
        model.invoke_select_layer(0);
        c.pump();
    };
    let counts = || pm.get_layer_group_counts().iter().collect::<Vec<i32>>();
    let name_at = |i: usize| pm.get_layer_presets().row_data(i).unwrap().name.to_string();
    let layer_name = || c.draft().layers[0].name.clone();
    let apply = |key: &str| {
        pm.invoke_apply_layer_preset(key.into());
        c.pump();
        layer_name()
    };

    // The real built-in Wave presets: 8 rows, none of them Yours, Rainbow checked (a fresh Wave is Rainbow).
    fresh_wave();
    let rows = pm.get_layer_presets().row_count();
    ck.that(rows == 8, || format!("built-in Wave rows: {rows}, not 8"));
    ck.that(counts() == [0, 0, 8], || {
        format!("group counts {:?}, not [0, 0, 8]", counts())
    });
    ck.that(
        pm.get_layer_preset_current() == 0 && name_at(0) == "Rainbow",
        || {
            format!(
                "current {} ({}), not 0 (Rainbow)",
                pm.get_layer_preset_current(),
                name_at(0)
            )
        },
    );
    // A preset of Yours with the same look lists first and is the first the layer equals.
    pm.invoke_open_save(1);
    pm.set_save_name("My rainbow".into());
    pm.invoke_save_edited();
    pm.invoke_save_commit();
    c.pump();
    ck.that(pm.get_layer_presets().row_count() == 9, || {
        format!("rows after Save: {}", pm.get_layer_presets().row_count())
    });
    ck.that(counts() == [1, 0, 8], || {
        format!("group counts after Save {:?}, not [1, 0, 8]", counts())
    });
    ck.that(
        name_at(0) == "My rainbow" && pm.get_layer_preset_current() == 0,
        || {
            format!(
                "first row {} current {}",
                name_at(0),
                pm.get_layer_preset_current()
            )
        },
    );

    // The name a layer takes from a preset: with two presets of the same look, and after a tweak of the speed.
    let first = apply("builtin/effect/rainbow");
    ck.that(first == "Rainbow", || {
        format!("unnamed layer took {first:?}")
    });
    let second = apply("builtin/effect/ocean-wave");
    ck.that(second == "Ocean wave", || {
        format!("with Yours listed first the name stayed {second:?}, not Ocean wave")
    });
    apply("builtin/effect/rainbow");
    model.invoke_set_speed(0.9);
    c.pump();
    let tweaked = apply("builtin/effect/ocean-wave");
    ck.that(tweaked == "Ocean wave", || {
        format!("after a speed tweak the name stayed {tweaked:?}, not Ocean wave")
    });
    model.invoke_rename_layer(0, "Desk glow".into());
    c.pump();
    let own = apply("builtin/effect/rainbow");
    ck.that(own == "Desk glow", || {
        format!("a name of the person became {own:?}")
    });

    // A slider builds no list.
    let built = app.layer_menu_builds();
    for v in [0.2, 0.5, 0.8] {
        model.invoke_set_speed(v);
        c.pump();
    }
    ck.that(app.layer_menu_builds() == built, || {
        format!(
            "a slider built the lists {} times",
            app.layer_menu_builds() - built
        )
    });

    // The Undo toast ends with Revert, Save and another profile's draft.
    let toast_ends = |ck: &mut Checks, how: &str, end: &dyn Fn()| {
        fresh_wave();
        apply("builtin/effect/ocean-wave");
        ck.that(
            shell(window).get_toast_open() && shell(window).get_toast_action() == "Undo",
            || format!("{how}: no Undo toast after a pick"),
        );
        end();
        c.pump();
        // "Undo changes" has an Undo of its own, which does bring the draft back.
        let text = shell(window).get_toast_text();
        if text.starts_with("Undid the changes") {
            return;
        }
        ck.that(
            !(shell(window).get_toast_open() && shell(window).get_toast_action() == "Undo"),
            || {
                format!(
                    "{how}: the Undo toast is still up ({:?}, open: {})",
                    shell(window).get_toast_text(),
                    shell(window).get_toast_open()
                )
            },
        );
        let after = c.draft();
        shell(window).invoke_toast_clicked();
        c.pump();
        ck.that(c.draft() == after, || {
            format!("{how}: Undo still changed the draft")
        });
    };
    toast_ends(&mut ck, "revert", &|| model.invoke_revert_profile());
    toast_ends(&mut ck, "save", &|| model.invoke_save_profile());
    c.fake.borrow_mut().saved = saved_before.clone();
    toast_ends(&mut ck, "another profile", &|| {
        let other = if active == pid("work") {
            "gaming"
        } else {
            "work"
        };
        model.invoke_pick_profile(other.into());
    });
    model.invoke_pick_profile(active.as_str().into());
    c.pump();
    c.fake.borrow_mut().saved = saved_before;
    model.invoke_revert_profile();
    c.pump();

    // The menu closes with the layer, the gallery or the screen it was opened on.
    fresh_wave();
    model.invoke_add_layer(LayerKind::StaticColor);
    c.pump();
    for (how, change) in [
        (
            "another layer",
            &(|| model.invoke_select_layer(1)) as &dyn Fn(),
        ),
        ("the gallery", &|| model.set_gallery_open(true)),
        ("another screen and back", &|| {
            go(window, Screen::Settings);
            settle();
            go(window, Screen::Lighting);
        }),
    ] {
        go(window, Screen::Lighting);
        model.set_gallery_open(false);
        model.invoke_select_layer(0);
        c.pump();
        model.set_preset_menu_open(true);
        settle();
        change();
        settle();
        ck.that(!model.get_preset_menu_open(), || {
            format!("the menu stayed open over {how}")
        });
    }
    model.set_gallery_open(false);
    go(window, Screen::Lighting);
    c.pump();

    // Where the keyboard goes when the menu closes. Esc, a pick and a click outside give it back to the combo (Space
    // opens the menu again); "Save as presetΓÇª" and "All presets" open something else that must keep it.
    fresh_wave();
    model.set_preset_menu_open(true);
    settle();
    press_key(window, slint::platform::Key::Escape);
    ck.that(!model.get_preset_menu_open(), || {
        "Esc did not close the menu".into()
    });
    press_text(window, " ");
    settle();
    ck.that(model.get_preset_menu_open(), || {
        "after Esc the combo did not get the keyboard back".into()
    });
    model.set_preset_menu_open(false);
    settle();
    model.set_preset_menu_open(true);
    settle();
    click(window, MENU_SAVE_AT);
    ck.that(pm.get_save_open(), || {
        "the footer's Save as presetΓÇª did not open the dialog".into()
    });
    press_text(window, "Z");
    settle();
    ck.that(pm.get_save_name().contains('Z'), || {
        format!(
            "typing did not reach the name field: {:?}",
            pm.get_save_name()
        )
    });
    press_text(window, " ");
    settle();
    ck.that(!model.get_preset_menu_open(), || {
        "Space reopened the menu behind the Save dialog".into()
    });
    pm.invoke_save_cancel();
    c.pump();
    model.set_preset_menu_open(true);
    settle();
    click(window, MENU_ALL_AT);
    c.pump();
    ck.that(shell(window).get_screen() == Screen::Presets, || {
        "All presets did not open the Presets view".into()
    });
    press_text(window, " ");
    settle();
    ck.that(!model.get_preset_menu_open(), || {
        "Space opened the menu from the Presets view".into()
    });
    model.set_preset_menu_open(false);
    // "All presets" left the Presets view on effects: the later steps expect it unfiltered.
    pm.invoke_clear_filters();
    go(window, Screen::Lighting);
    model.invoke_revert_profile();
    c.pump();

    // Rename in the menu: a name another preset has (a built-in one, any case) is refused; the own name is not.
    fresh_wave();
    let mine = pm.get_layer_presets().row_data(0).unwrap().key;
    let said = pm.invoke_rename_preset(mine.clone(), "rainbow".into());
    ck.that(said == "A preset with this name exists", || {
        format!("renaming to a built-in name said {said:?}")
    });
    let said = pm.invoke_rename_preset(mine.clone(), "MY RAINBOW".into());
    ck.that(said.is_empty() && name_at(0) == "MY RAINBOW", || {
        format!(
            "renaming to its own name in other letters said {said:?}, row is {:?}",
            name_at(0)
        )
    });
    // Delete it: the menu is back to the built-in rows, and the folder to what it was.
    pm.invoke_delete_preset(mine);
    c.pump();
    ck.that(
        pm.get_layer_presets().row_count() == 8 && counts() == [0, 0, 8],
        || {
            format!(
                "after Delete: {} rows, counts {:?}",
                pm.get_layer_presets().row_count(),
                counts()
            )
        },
    );
    model.invoke_revert_profile();
    c.pump();

    // The detail preview of the Presets view is drawn for the theme at once, not when the view next resizes.
    go(window, Screen::Presets);
    // A reactive preset: its keys are unlit at rest, and unlit keys are what the theme changes.
    let reactive = pm.get_rows().iter().find(|r| r.name == "Movement keys");
    pm.invoke_select(reactive.expect("a built-in reactive preset").key);
    c.pump();
    settle();
    let pixels = || pm.get_preview().to_rgba8().map(|p| p.as_bytes().to_vec());
    let dark = model.get_dark();
    let before = pixels();
    model.invoke_theme_picked(!dark);
    let after = pixels();
    ck.that(before.is_some() && before != after, || {
        format!(
            "the detail preview kept the old theme after the theme changed (drawn: {}, title {:?})",
            before.is_some(),
            pm.get_title()
        )
    });
    model.invoke_theme_picked(dark);
    c.pump();
    go(window, Screen::Lighting);
    c.pump();

    // A reactive tile of the gallery says what it listens to.
    let text = window.global::<gui::GalleryText>();
    let reactive: Vec<_> = model
        .get_add_options()
        .iter()
        .filter(|o| o.group == 2)
        .collect();
    ck.that(!reactive.is_empty(), || {
        "no reactive tile in the gallery".into()
    });
    for o in reactive {
        let said = text.invoke_tile_label(o.label.clone(), o.desc.clone(), true);
        ck.that(said.ends_with("Listens to key presses."), || {
            format!("the label of {} is {said:?}", o.label)
        });
    }
    ck.that(
        !text
            .invoke_tile_label("Wave".into(), "Colors roll by.".into(), false)
            .contains("Listens"),
        || "a tile that does not listen says so".into(),
    );
    ck.done("layer_menu_real");
}
