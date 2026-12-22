//! Customise: the effect and the colours of one layer.

use std::cell::Cell;

use crate::support::{
    HEIGHT, WIDTH, click,
    daemon::{Ctx, pid},
    drag, go, move_to, press_key, press_text, resize, set_dark, settle, shell, shot, shot_both,
    ux_both, ux_small,
};
use gui::{LayerKind, MainWindow, Model, PresetsModel, Screen, app::App};
use led_core::{EffectSpec, KeyId, Rgb, ipc::Request};
use slint::{
    ComponentHandle, LogicalPosition, Model as _,
    platform::{PointerEventButton, WindowEvent},
};

/// Palette, direction and speed in one burst are one preview; Revert brings the saved look back.
#[test]
fn wave_controls_edit_the_draft() {
    let c = Ctx::on(Screen::Customise);
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    // ---- Wave inspector: palette, direction and speed in one burst are one preview ----
    model.invoke_select_layer(1);
    assert!(
        model.get_insp_has_colors() && model.get_insp_has_speed() && model.get_insp_has_direction()
    );
    assert!(!model.get_insp_reactive());
    shot_both("inspector-wave", window);
    model.invoke_add_color();
    model.invoke_set_direction(0);
    model.invoke_set_speed(0.75);
    assert!(model.get_unsaved(), "an edit marks the draft unsaved");
    let log = c.pump();
    let previews = Ctx::previews(&log);
    assert_eq!(
        previews.len(),
        1,
        "a burst of edits is one preview: {log:?}"
    );
    let EffectSpec::Wave {
        speed,
        direction,
        colors,
    } = &previews[0].layers[1].effect
    else {
        panic!("{previews:?}")
    };
    assert_eq!(*direction, led_core::Direction::Left);
    assert!((speed - 2.5).abs() < 0.01, "slider 0.75 is 2.5x: {speed}");
    assert_eq!(colors.len(), 7, "the add button appended a color");
    assert_eq!(colors[..6], led_core::effect::rainbow_palette()[..]);
    assert!(
        log.iter().all(|r| !matches!(r, Request::SaveProfile(_))),
        "nothing is saved by an edit"
    );
    // The daemon's answer to the preview is what the canvas shows now.
    let waved = app.frame_colors();
    assert_eq!(
        waved.get(&KeyId::KeyA).copied(),
        Some(Rgb::new(255, 90, 60)),
        "the paint layer still covers its keys"
    );

    ux_both("lighting-wave-dirty", window);
    ux_small("lighting-wave");

    // Revert: the daemon drops its draft and the GUI starts again from the saved profile.
    model.invoke_revert_profile();
    let log = c.pump();
    assert_eq!(
        log.iter().filter(|r| **r == Request::RevertProfile).count(),
        1
    );
    assert!(!model.get_unsaved());
    assert_eq!(c.draft(), *c.fake.borrow().saved(&pid("gaming")).unwrap());
    assert_eq!(model.get_layers().row_count(), 2);
}

/// The colour picker edits the selected swatch.
#[test]
fn the_color_list_has_1_to_16_colors() {
    let c = Ctx::on(Screen::Customise);
    let (window, model) = (&c.window, c.model());
    // ---- The color list: 1, 3 and 16 colors; the picker edits the selected swatch ----
    for (kind, name, strip) in [
        (LayerKind::Wave, "wave", true),
        (LayerKind::Ripple, "ripple", false),
        (LayerKind::StaticColor, "static", true),
    ] {
        model.invoke_add_layer(kind);
        c.pump();
        let at = model.get_selected_layer() as usize;
        let colors = |c: &Ctx| c.draft().layers[at].effect.colors().unwrap().to_vec();
        assert!(model.get_insp_has_colors() && model.get_insp_picker());
        // Down to one color: the remove button stops there.
        while model.get_insp_swatches().row_count() > 1 {
            model.invoke_remove_color(model.get_insp_swatches().row_count() as i32 - 1);
            c.pump();
        }
        assert_eq!(colors(&c).len(), 1);
        assert!(!model.get_insp_can_remove_color() && model.get_insp_can_add_color());
        model.invoke_remove_color(0);
        assert_eq!(colors(&c).len(), 1, "the only color stays");
        assert_eq!(
            model.get_insp_has_direction(),
            kind == LayerKind::Wave,
            "{name}: a single static color has no direction"
        );
        assert_eq!(model.get_insp_has_strip(), kind == LayerKind::Wave);
        ux_both(&format!("colors-{name}-1"), window);

        for _ in 0..2 {
            model.invoke_add_color();
            c.pump();
        }
        assert_eq!(colors(&c).len(), 3);
        assert_eq!(model.get_insp_swatch(), 2, "a new color is selected");
        assert_eq!(model.get_insp_has_strip(), strip, "{name}: strip");
        assert_eq!(
            model.get_insp_has_direction(),
            kind == LayerKind::Wave || kind == LayerKind::StaticColor,
            "{name}: direction"
        );
        // The picker edits the selected swatch and nothing else.
        let before = colors(&c);
        model.set_hue(200.0);
        model.set_sat(0.8);
        model.set_val(0.9);
        model.invoke_color_edited();
        c.pump();
        let after = colors(&c);
        assert_eq!(after[..2], before[..2]);
        assert_ne!(after[2], before[2]);
        model.invoke_select_color(0);
        assert_eq!(model.get_insp_swatch(), 0);
        model.set_hue(20.0);
        model.invoke_color_edited();
        c.pump();
        assert_ne!(colors(&c)[0], after[0]);
        assert_eq!(colors(&c)[1..], after[1..]);
        // Moving a color: the selection follows it.
        let moved = colors(&c);
        model.invoke_move_color(0, 2);
        c.pump();
        assert_eq!(colors(&c), [moved[1], moved[2], moved[0]]);
        assert_eq!(model.get_insp_swatch(), 2);
        if kind == LayerKind::Wave {
            // The real pointer: a click selects swatch 1, a drag from swatch 0 to the third cell moves it there.
            // Off the center: the close button of a hovered swatch sits in its top right corner.
            let cell = |i: f32| (781.0 + 32.0 * i, 418.0);
            click(window, cell(1.0));
            c.pump();
            assert_eq!(model.get_insp_swatch(), 1, "a click selects");
            let before = colors(&c);
            drag(window, cell(0.0), cell(2.0));
            c.pump();
            assert_eq!(
                colors(&c),
                [before[1], before[2], before[0]],
                "a drag moves"
            );
            move_to(window, 20.0, 20.0);
        }
        ux_both(&format!("colors-{name}-3"), window);

        while model.get_insp_swatches().row_count() < 16 {
            model.invoke_add_color();
        }
        c.pump();
        assert_eq!(colors(&c).len(), 16);
        assert!(!model.get_insp_can_add_color() && model.get_insp_can_remove_color());
        model.invoke_add_color();
        assert_eq!(colors(&c).len(), 16, "no 17th color");
        ux_both(&format!("colors-{name}-16"), window);
        model.invoke_revert_profile();
        c.pump();
    }
    assert_eq!(model.get_layers().row_count(), 2);
}

/// The preset menu on the real lists, the smallest window, and pictures of every state.
#[test]
fn the_preset_menu_and_the_inspector() {
    let c = Ctx::on(Screen::Customise);
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    model.invoke_pick_profile("work".into());
    c.pump();
    let pm = window.global::<PresetsModel>();
    layer_menu_real(&c, app, &model, &pm);
    inspector_fits_small_window(&c, &model);
    lighting_v2_states(&c, &model, &pm);
}

/// A state of docs/LIGHTING.md §5, as `lv2-<name>[-900x600]-{dark,light}.png`, to look at beside
/// `mockup/shots/lighting-v2-<name>*.png`. `prep(small)` sets the state up again after each window size change.
fn lv2(name: &str, window: &MainWindow, prep: impl Fn(bool)) {
    for small in [false, true] {
        if small {
            resize(900, 600);
        }
        prep(small);
        settle();
        let size = if small { "-900x600" } else { "" };
        shot(&format!("lv2-{name}{size}-dark"));
        set_dark(window, false);
        shot(&format!("lv2-{name}{size}-light"));
        set_dark(window, true);
    }
    resize(WIDTH, HEIGHT);
    settle();
}

/// An effect preset of the inspector's menu, with a strip made from `colors`.
fn menu_preset(
    key: &str,
    name: &str,
    group: i32,
    kind: LayerKind,
    colors: &[(u8, u8, u8)],
) -> gui::LayerPresetRow {
    let color = |(r, g, b): (u8, u8, u8)| slint::Color::from_rgb_u8(r, g, b);
    let strip = colors
        .windows(2)
        .map(|w| gui::StripStop {
            a: color(w[0]),
            b: color(w[1]),
        })
        .chain((colors.len() == 1).then(|| gui::StripStop {
            a: color(colors[0]),
            b: color(colors[0]),
        }))
        .collect::<Vec<_>>();
    gui::LayerPresetRow {
        key: key.into(),
        name: name.into(),
        group,
        kind,
        strip: slint::ModelRc::new(slint::VecModel::from(strip)),
        yours: group == 0,
    }
}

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

/// Where the footer's "Save as preset…" and "All presets" buttons of the open menu are, in the 1100 x 700 window with
/// one Wave layer selected.
const MENU_SAVE_AT: (f32, f32) = (850.0, 614.0);
const MENU_ALL_AT: (f32, f32) = (1000.0, 614.0);

/// The inspector's Preset menu on the real lists (`app/layer_presets.rs`): the rows, the counts and the current row
/// from the built-in presets and a preset of Yours; the name a layer takes; the Undo toast; and where the keyboard
/// goes when the menu closes.
fn layer_menu_real(c: &Ctx, app: &App, model: &Model<'_>, pm: &PresetsModel<'_>) {
    let window = &c.window;
    let mut ck = Checks::default();
    let active = c.fake.borrow().active.clone();
    let saved_before = c.fake.borrow().saved.clone();
    go(window, Screen::Customise);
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
            go(window, Screen::Customise);
        }),
    ] {
        go(window, Screen::Customise);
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
    go(window, Screen::Customise);
    c.pump();

    // Where the keyboard goes when the menu closes. Esc, a pick and a click outside give it back to the combo (Space
    // opens the menu again); "Save as preset…" and "All presets" open something else that must keep it.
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
        "the footer's Save as preset… did not open the dialog".into()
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
    go(window, Screen::Customise);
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
    let settings = window.global::<gui::SettingsUi>();
    settings.invoke_theme_picked(i32::from(dark));
    let after = pixels();
    ck.that(before.is_some() && before != after, || {
        format!(
            "the detail preview kept the old theme after the theme changed (drawn: {}, title {:?})",
            before.is_some(),
            pm.get_title()
        )
    });
    settings.invoke_theme_picked(i32::from(!dark));
    c.pump();
    go(window, Screen::Customise);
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

/// The smallest window the app supports.
const SMALL_SIZE: (u32, u32) = (900, 600);

/// The inspector's content must fit its box (no scrolling) in the smallest window: a reactive layer with its privacy
/// note, and 16 colours with a direction. Paint with its colour picker scrolls.
fn inspector_fits_small_window(c: &Ctx, model: &Model<'_>) {
    let window = &c.window;
    let mut ck = Checks::default();
    resize(SMALL_SIZE.0, SMALL_SIZE.1);
    go(window, Screen::Customise);
    let fresh = |kind: LayerKind| {
        while model.get_layers().row_count() > 0 {
            model.invoke_delete_layer(0);
        }
        model.invoke_add_layer(kind);
        model.invoke_select_layer(0);
        c.pump();
        settle();
    };
    fresh(LayerKind::Ripple);
    ck.that(model.get_insp_reactive(), || {
        "the Ripple layer is not reactive".into()
    });
    ck.that(!model.get_insp_overflow(), || {
        "reactive layer with the privacy note: the inspector is taller than its box".into()
    });
    fresh(LayerKind::Paint);
    ck.that(model.get_insp_picker(), || {
        "Paint shows no inline picker".into()
    });
    fresh(LayerKind::Wave);
    while model.get_insp_swatches().row_count() < 16 {
        model.invoke_add_color();
    }
    c.pump();
    settle();
    ck.that(model.get_insp_swatches().row_count() == 16, || {
        "no 16 colours".into()
    });
    ck.that(!model.get_insp_overflow(), || {
        "16 colours and a direction: the inspector is taller than its box".into()
    });
    model.invoke_revert_profile();
    resize(WIDTH, HEIGHT);
    c.pump();
    settle();
    ck.done("inspector_fits_small_window");
}

/// Every state of the Lighting redesign (docs/LIGHTING.md §5) in both themes and both window sizes. The preset
/// lists are fake: the real ones come from `app/layer_presets.rs`.
fn lighting_v2_states(c: &Ctx, model: &Model<'_>, pm: &PresetsModel<'_>) {
    use slint::VecModel;
    let window = &c.window;
    let fake_presets = [
        menu_preset(
            "yours/night-drive",
            "Night drive",
            0,
            LayerKind::Wave,
            &[(255, 60, 120), (255, 176, 0)],
        ),
        menu_preset(
            "builtin/rainbow",
            "Rainbow",
            2,
            LayerKind::Wave,
            &[
                (255, 0, 0),
                (255, 176, 0),
                (0, 220, 80),
                (0, 120, 255),
                (160, 0, 255),
            ],
        ),
        menu_preset(
            "builtin/ocean-wave",
            "Ocean wave",
            2,
            LayerKind::Wave,
            &[(0, 60, 200), (0, 200, 220)],
        ),
        menu_preset(
            "builtin/synthwave",
            "Synthwave",
            2,
            LayerKind::Wave,
            &[(190, 40, 220), (60, 120, 255), (0, 220, 230)],
        ),
        menu_preset(
            "builtin/aurora",
            "Aurora",
            2,
            LayerKind::Wave,
            &[(0, 220, 160), (60, 120, 255)],
        ),
        menu_preset(
            "builtin/wildfire",
            "Wildfire",
            2,
            LayerKind::Wave,
            &[(255, 120, 0), (255, 30, 30)],
        ),
        menu_preset(
            "builtin/glacier",
            "Glacier",
            2,
            LayerKind::Wave,
            &[(230, 245, 255), (60, 160, 255)],
        ),
        menu_preset(
            "builtin/sunset",
            "Sunset",
            2,
            LayerKind::Wave,
            &[(255, 80, 60), (255, 200, 60)],
        ),
    ];
    let others = [
        menu_preset(
            "builtin/ember",
            "Ember",
            2,
            LayerKind::Ripple,
            &[(255, 120, 0), (255, 40, 0)],
        ),
        menu_preset(
            "builtin/neon",
            "Neon pink",
            2,
            LayerKind::StaticColor,
            &[(255, 40, 180)],
        ),
        menu_preset(
            "builtin/glow",
            "Warm glow",
            2,
            LayerKind::Breathing,
            &[(255, 180, 80)],
        ),
    ];
    pm.set_layer_presets(slint::ModelRc::new(VecModel::from(fake_presets.to_vec())));
    pm.set_other_color_presets(slint::ModelRc::new(VecModel::from(others.to_vec())));
    pm.set_gallery_count_text("3 of 16 layers".into());
    // The headers' counts are what `sync_layer_presets` writes for real rows; fake rows need their own.
    let group_counts = (0..3).map(|g| fake_presets.iter().filter(|r| r.group == g).count() as i32);
    pm.set_layer_group_counts(slint::ModelRc::new(VecModel::from(
        group_counts.collect::<Vec<_>>(),
    )));

    // Three layers: Paint over the Wave over a Static base. The Wave is the layer under edit.
    go(window, Screen::Customise);
    let build = || {
        while model.get_layers().row_count() > 0 {
            model.invoke_delete_layer(0);
        }
        for kind in [LayerKind::StaticColor, LayerKind::Wave, LayerKind::Paint] {
            model.invoke_add_layer(kind);
        }
        c.pump();
    };
    build();
    let wave = (0..model.get_layers().row_count())
        .find(|i| model.get_layers().row_data(*i).unwrap().kind == LayerKind::Wave)
        .unwrap() as i32;
    let static_row = (0..model.get_layers().row_count())
        .find(|i| model.get_layers().row_data(*i).unwrap().kind == LayerKind::StaticColor)
        .unwrap() as i32;
    model.invoke_select_layer(wave);
    while model.get_insp_swatches().row_count() > 3 {
        model.invoke_remove_color(model.get_insp_swatches().row_count() as i32 - 1);
    }
    c.pump();
    pm.set_layer_preset_current(3);
    lv2("wave3", window, |_| {});

    // The colour popover: colour 2 of 3, lined up with its swatch.
    lv2("color", window, |_| {
        model.invoke_select_color(1);
        model.set_color_pop_open(true);
    });
    model.set_color_pop_open(false);

    // The preset menu with a Yours row under the pointer and the current preset checked.
    lv2("presets", window, |small| {
        // The colour popover's steps above recomputed it from the real presets (none equals this layer).
        pm.set_layer_preset_current(3);
        model.set_preset_menu_open(true);
        move_to(window, 900.0, if small { 407.0 } else { 421.0 });
    });
    model.set_preset_menu_open(false);
    move_to(window, 20.0, 20.0);

    // Layer rows: a grip on each; the pointer on the last row (↓ is disabled there).
    lv2("rows", window, |small| {
        move_to(window, 776.0, if small { 242.0 } else { 251.0 });
    });
    move_to(window, 20.0, 20.0);

    // Dragging the middle row up: lifted, with the row above sliding down.
    lv2("drag", window, |small| {
        let (x, y) = (776.0, if small { 206.0 } else { 213.0 });
        let w = window.window();
        let at = |y: f32| LogicalPosition::new(x, y);
        w.dispatch_event(WindowEvent::PointerMoved { position: at(y) });
        w.dispatch_event(WindowEvent::PointerPressed {
            position: at(y),
            button: PointerEventButton::Left,
        });
        for i in 1..=5 {
            w.dispatch_event(WindowEvent::PointerMoved {
                position: at(y - 5.0 * i as f32),
            });
        }
        settle();
    });
    window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(776.0, 190.0),
            button: PointerEventButton::Left,
        });
    move_to(window, 20.0, 20.0);
    c.pump();
    build();
    model.invoke_select_layer(wave);

    // A single colour: no direction and no speed. Nothing above the Static layer covers it.
    model.invoke_delete_layer(wave);
    model.invoke_select_layer(static_row - 1);
    while model.get_insp_swatches().row_count() > 1 {
        model.invoke_remove_color(model.get_insp_swatches().row_count() as i32 - 1);
    }
    c.pump();
    pm.set_layer_preset_current(-1);
    lv2("static", window, |_| {});

    // 16 colours on the Wave: no "+", two rows of swatches, and the inspector must not scroll.
    build();
    model.invoke_select_layer(wave);
    while model.get_insp_swatches().row_count() < 16 {
        model.invoke_add_color();
    }
    c.pump();
    // The assert comes after the shots, so a failing run still leaves them to look at.
    let overflowed = Cell::new(false);
    lv2("wave16", window, |_| {
        settle();
        overflowed.set(overflowed.get() || model.get_insp_overflow());
    });
    assert!(
        !overflowed.get(),
        "wave16: the inspector's content is taller than its box"
    );
    // Save a layer as a preset.
    pm.invoke_open_save(1);
    pm.set_save_layer_only(true);
    pm.set_save_name("Rainbow 16".into());
    lv2("save", window, |_| {});
    pm.invoke_save_cancel();
    pm.set_save_layer_only(false);

    // The gallery: effects, then presets (one of them Yours).
    model.set_gallery_open(true);
    pm.set_gallery_tab(0);
    lv2("gallery", window, |_| {});
    pm.set_gallery_tab(1);
    let real_rows = pm.get_gallery_rows();
    let mut rows: Vec<_> = real_rows.iter().collect();
    rows[0].yours = true;
    pm.set_gallery_rows(slint::ModelRc::new(VecModel::from(rows)));
    lv2("gallery-presets", window, |_| {});
    pm.set_gallery_rows(real_rows);
    pm.set_gallery_tab(0);
    model.set_gallery_open(false);
    model.invoke_revert_profile();
    c.pump();
}
