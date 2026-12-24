//! Customise: the effect, the colours and the motion of one layer. Painting is in `paint`, the settings of an
//! effect in `settings`, the pictures in `shots`.

pub mod board;
mod paint;
mod settings;
pub mod shots;

use gui::{CustomiseUi, LayersUi, Screen, host::Host as _};
use led_core::{
    Direction, EffectKind, EffectSpec, Layer, Rgb, Scene,
    effect::{MAX_COLORS, rainbow_palette},
    ipc::Request,
};
use slint::{ComponentHandle, Model as _, platform::Key};

use crate::support::{
    HEIGHT, WIDTH, advance, click, ctrl,
    daemon::{Ctx, pid, profile},
    drag, go, nav, press_alt, press_key, press_text, render, resize, settle, shell,
};
use board::{ColourPart, board_place};

pub fn ui(c: &Ctx) -> CustomiseUi<'_> {
    c.window.global()
}

/// The whole line under the name of the look.
fn sub(ui: &CustomiseUi) -> String {
    format!("{}{}", ui.get_sub(), ui.get_sub_rest())
}

/// The keyboard is connected and the look has `layers`; `screen` is on show.
pub fn with_layers(layers: Vec<Layer>, screen: Screen) -> Ctx {
    let c = Ctx::new();
    {
        let mut fake = c.fake.borrow_mut();
        fake.devices = crate::support::daemon::devices();
        fake.saved = vec![profile("gaming", "Gaming", layers)];
    }
    c.pump();
    go(&c.window, screen);
    c.pump();
    c
}

fn wave(colors: &[Rgb]) -> Layer {
    Layer::new(EffectSpec::Wave {
        speed: 1.0,
        direction: Direction::Right,
        colors: colors.to_vec(),
        settings: Default::default(),
    })
}

fn colours(c: &Ctx, layer: usize) -> Vec<Rgb> {
    c.draft().layers[layer].effect.colors().unwrap().to_vec()
}

const RED: Rgb = Rgb::new(255, 0, 0);
const GREEN: Rgb = Rgb::new(0, 200, 0);
const BLUE: Rgb = Rgb::new(0, 0, 255);

/// Colours, direction and speed in one burst are one preview; Undo changes brings the saved look back.
#[test]
fn a_burst_of_edits_is_one_preview() {
    let c = Ctx::on(Screen::Customise);
    let ui = ui(&c);
    assert_eq!(ui.get_look(), "Gaming");
    assert_eq!(sub(&ui), "Wave, layer 2 of 2", "not the painted layer");
    assert!(!ui.get_edited());
    ui.invoke_add_colour();
    ui.invoke_direction_picked(0);
    ui.invoke_speed_edited(2.5);
    assert!(ui.get_edited());
    assert_eq!(sub(&ui), "Wave, layer 2 of 2. Not saved yet");
    let log = c.pump();
    let previews = Ctx::previews(&log);
    assert_eq!(previews.len(), 1, "{log:?}");
    let EffectSpec::Wave {
        speed,
        direction,
        colors,
        ..
    } = &previews[0].layers[1].effect
    else {
        panic!("{previews:?}")
    };
    assert_eq!((*speed, *direction), (2.5, Direction::Left));
    assert_eq!(colors.len(), 7);
    assert_eq!(colors[..6], rainbow_palette()[..]);
    assert_eq!(ui.get_open(), 6, "the new colour is open");
    assert!(
        !log.iter().any(|r| matches!(r, Request::SaveProfile(_))),
        "nothing is saved by an edit"
    );
    let shown = c.app.frame_colors();
    let a = shown.get(&led_core::KeyId::KeyA).copied();
    assert_eq!(
        a,
        Some(Rgb::new(255, 90, 60)),
        "the painted layer still covers its keys"
    );

    ui.invoke_undo_changes();
    let log = c.pump();
    let reverts = log.iter().filter(|r| **r == Request::RevertProfile);
    assert_eq!(reverts.count(), 1);
    assert!(!ui.get_edited());
    assert_eq!(c.draft(), *c.fake.borrow().saved(&pid("gaming")).unwrap());
    assert_eq!((ui.get_open(), ui.get_layers()), (-1, 2));

    ui.invoke_brightness_edited(0.4);
    ui.invoke_save();
    c.pump();
    assert!(!ui.get_edited());
    let fake = c.fake.borrow();
    assert_eq!(
        fake.saved(&pid("gaming")).unwrap().layers[1].brightness,
        0.4
    );
}

#[test]
fn a_layer_has_1_to_16_colours() {
    for kind in [EffectKind::Wave, EffectKind::Ripple, EffectKind::Static] {
        let c = with_layers(
            vec![Layer::new(EffectSpec::default_for(kind))],
            Screen::Customise,
        );
        let ui = ui(&c);
        while ui.get_can_remove() {
            ui.invoke_remove_colour(ui.get_colours().row_count() as i32 - 1);
        }
        assert_eq!(colours(&c, 0).len(), 1);
        ui.invoke_remove_colour(0);
        assert_eq!(colours(&c, 0).len(), 1, "the only colour stays");
        // One still colour has no direction.
        assert_eq!(
            ui.get_direction() >= 0,
            kind == EffectKind::Wave,
            "{kind:?}"
        );
        ui.invoke_add_colour();
        ui.invoke_add_colour();
        assert_eq!(colours(&c, 0).len(), 3);
        assert_eq!(ui.get_open(), 2, "a new colour comes after the open one");
        assert_eq!(
            ui.get_direction() >= 0,
            kind != EffectKind::Ripple,
            "{kind:?}"
        );

        // The editor changes the open colour and nothing else.
        let before = colours(&c, 0);
        ui.invoke_colour_edited(200.0, 0.8, 0.9);
        let after = colours(&c, 0);
        assert_eq!(after[..2], before[..2]);
        assert_ne!(after[2], before[2]);
        // The open colour is followed when it, or one before it, moves or goes.
        ui.invoke_move_colour(2, 0);
        assert_eq!(colours(&c, 0), [after[2], after[0], after[1]]);
        assert_eq!(ui.get_open(), 0);
        ui.invoke_colour_clicked(2);
        ui.invoke_remove_colour(0);
        assert_eq!(colours(&c, 0), after[..2]);
        assert_eq!(ui.get_open(), 1);
        ui.invoke_colour_clicked(1);
        assert_eq!(ui.get_open(), -1, "a second press closes it");

        while ui.get_can_add() {
            ui.invoke_add_colour();
        }
        assert_eq!(colours(&c, 0).len(), MAX_COLORS);
        ui.invoke_add_colour();
        assert_eq!(colours(&c, 0).len(), MAX_COLORS, "no 17th colour");
    }
}

#[test]
fn a_scene_takes_up_to_six_colours() {
    let scene = EffectKind::Scene(Scene::ALL[0]);
    let c = with_layers(
        vec![Layer::new(EffectSpec::default_for(scene))],
        Screen::Customise,
    );
    let ui = ui(&c);
    while ui.get_can_add() {
        ui.invoke_add_colour();
    }
    assert_eq!(colours(&c, 0).len(), 6);
    ui.invoke_add_colour();
    assert_eq!(colours(&c, 0).len(), 6);
}

/// Every effect: its v3 name, and only the settings it has.
#[test]
fn only_the_settings_an_effect_has() {
    let scenes = Scene::ALL.iter().copied().map(EffectKind::Scene);
    let kinds = EffectKind::ALL.into_iter().chain(scenes);
    for kind in kinds {
        let effect = EffectSpec::default_for(kind);
        let json = serde_json::to_value(&effect).unwrap();
        let c = with_layers(vec![Layer::new(effect.clone())], Screen::Customise);
        let ui = ui(&c);
        let paints = kind == EffectKind::Paint;
        assert_eq!(ui.get_paints(), paints);
        assert_eq!(ui.get_has_speed(), json.get("speed").is_some(), "{kind:?}");
        let one_still = matches!(&effect, EffectSpec::Static { colors, .. } if colors.len() < 2);
        let direction = match kind {
            EffectKind::Scene(scene) => scene.uses_direction(),
            _ => json.get("direction").is_some() && !one_still,
        };
        assert_eq!(ui.get_direction() >= 0, direction, "{kind:?}");
        let settings = if one_still { 0 } else { kind.dials().len() };
        assert_eq!(ui.get_settings().row_count(), settings, "{kind:?}");
        if !paints {
            let count = effect.colors().map_or(0, <[Rgb]>::len);
            assert_eq!(ui.get_colours().row_count(), count, "{kind:?}");
        }
        assert!(!ui.get_effect().is_empty());
        for old in ["Static color", "Per-key paint"] {
            assert_ne!(ui.get_effect(), old);
        }
    }
}

/// The pointer: a press opens a colour, a drag moves it. The keys: arrows, Enter, Delete, Alt with an arrow.
#[test]
fn colours_by_pointer_and_by_keys() {
    let c = with_layers(vec![wave(&[RED, GREEN, BLUE])], Screen::Customise);
    let (window, ui) = (&c.window, ui(&c));
    let at = |i| ColourPart::Swatch { i, of: 3 }.at(window, ui.get_open() >= 0);
    click(window, at(1));
    assert_eq!(ui.get_open(), 1);
    click(window, at(1));
    assert_eq!(ui.get_open(), -1);
    drag(window, at(0), at(2));
    settle();
    assert_eq!(colours(&c, 0), [GREEN, BLUE, RED]);
    assert_eq!(ui.get_open(), -1, "a drag is no press");
    click(window, ColourPart::Plus { of: 3 }.at(window, false));
    assert_eq!(colours(&c, 0).len(), 4);
    assert_eq!(ui.get_open(), 3);
    press_key(window, Key::Escape);
    c.pump();

    // The new colour has the focus: 4 of 4.
    press_key(window, Key::Delete);
    assert_eq!(colours(&c, 0), [GREEN, BLUE, RED]);
    press_key(window, Key::Home);
    press_alt(window, &String::from(char::from(Key::RightArrow)));
    assert_eq!(colours(&c, 0), [BLUE, GREEN, RED]);
    press_key(window, Key::LeftArrow);
    press_text(window, "\n");
    assert_eq!(ui.get_open(), 0);
    press_key(window, Key::End);
    press_text(window, " ");
    assert_eq!(ui.get_open(), 2);
    click(window, ColourPart::Remove.at(window, true));
    assert_eq!(colours(&c, 0), [BLUE, GREEN]);
    assert_eq!(ui.get_open(), 1, "the next one is open");
}

/// One colour, edited with the mouse, with arrows and as a code. The view stays, whatever is typed.
#[test]
fn the_colour_editor_by_mouse_by_arrows_and_by_code() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    let (window, ui) = (&c.window, ui(&c));
    ui.invoke_colour_clicked(0);
    settle();
    let first = || colours(&c, 0)[0];
    // Mouse: the middle of the field, then of the hue.
    let field = |x, y| ColourPart::Shade { x, y }.at(window, true);
    drag(window, field(0.9, 0.1), field(0.5, 0.5));
    settle();
    let c1 = first();
    assert!(
        (120..=136).contains(&c1.r) && (56..=72).contains(&c1.g) && c1.g == c1.b,
        "{c1}"
    );
    click(window, ColourPart::Hue(1.0 / 3.0).at(window, true));
    let c2 = first();
    assert!(c2.g > c2.r && c2.g > c2.b, "green: {c2}");
    let log = c.pump();
    assert!(Ctx::previews(&log).len() <= 2, "{}", log.len());
    // Arrows on the hue, then on the field.
    let hue = ui.get_hue();
    press_key(window, Key::RightArrow);
    assert!((ui.get_hue() - hue - 1.0).abs() < 0.01);
    press_key(window, Key::PageUp);
    assert!((ui.get_hue() - hue - 11.0).abs() < 0.01);
    click(window, field(0.5, 0.5));
    let (sat, val) = (ui.get_sat(), ui.get_val());
    press_key(window, Key::RightArrow);
    press_key(window, Key::DownArrow);
    assert!((ui.get_sat() - sat - 0.01).abs() < 1e-3 && (val - ui.get_val() - 0.01).abs() < 1e-3);
    press_key(window, Key::Home);
    assert_eq!(ui.get_sat(), 0.0);
    // The code.
    click(window, ColourPart::Code.at(window, true));
    ctrl(window, "a");
    for ch in ["#", "1", "e", "6", "b", "f"] {
        press_text(window, ch);
    }
    let whole = first();
    press_text(window, "g");
    assert_eq!(first(), whole, "no code, no change");
    press_text(window, "\n");
    assert!(ui.get_code_wrong());
    press_key(window, Key::Backspace);
    assert!(!ui.get_code_wrong());
    press_text(window, "f");
    assert_eq!(first(), Rgb::new(0x1e, 0x6b, 0xff));
    press_text(window, "\n");
    assert_eq!(ui.get_code(), "#1E6BFF");
    assert_eq!(colours(&c, 0)[1], GREEN);
}

#[test]
fn esc_closes_one_step_at_a_time() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    let (window, ui) = (&c.window, ui(&c));
    let screen = || nav(window).get_screen();
    ui.invoke_colour_clicked(1);
    settle();
    click(window, ColourPart::Code.at(window, true));
    press_key(window, Key::Escape);
    assert_eq!((ui.get_open(), screen()), (-1, Screen::Customise));
    let dialog = window.global::<LayersUi>();
    ui.invoke_rename();
    settle();
    assert!(dialog.get_rename_open());
    press_key(window, Key::Escape);
    assert!(!dialog.get_rename_open());
    assert_eq!(screen(), Screen::Customise);
    press_key(window, Key::Escape);
    assert_eq!(screen(), Screen::Lighting);
}

/// What `run` does when the window goes or Windows ends the session.
#[test]
fn an_edit_of_a_moment_ago_is_on_disk_when_the_process_goes() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    let draft = c.host.data_dir().unwrap().join("drafts/gaming.json");
    ui(&c).invoke_speed_edited(2.5);
    assert!(!draft.exists(), "it waits for its tick");
    c.app.keep_edits();
    let written = std::fs::read_to_string(draft).unwrap();
    assert!(written.contains("2.5"), "{written}");
}

/// The first and last column in which two pictures differ.
fn columns_apart(a: &[u8], b: &[u8]) -> (usize, usize) {
    let width = WIDTH as usize;
    let differ = a.chunks(3).zip(b.chunks(3)).enumerate();
    let columns = differ.filter(|(_, (a, b))| a != b).map(|(i, _)| i % width);
    columns.fold((width, 0), |(from, to), x| (from.min(x), to.max(x)))
}

#[test]
fn a_fading_toast_keeps_its_width() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    ui(&c).invoke_blend_clicked(3);
    settle();
    let open = render();
    assert_eq!(shell(&c.window).get_toast_action(), "Undo");
    advance(20_000);
    slint::platform::update_timers_and_animations();
    assert!(!shell(&c.window).get_toast_open());
    render();
    advance(100);
    slint::platform::update_timers_and_animations();
    let fading = render();
    settle();
    let gone = render();
    let whole = columns_apart(open.as_bytes(), gone.as_bytes());
    let half = columns_apart(fading.as_bytes(), gone.as_bytes());
    assert!(whole.1 > whole.0 + 100, "{whole:?}");
    assert!(
        half.0.abs_diff(whole.0) <= 2 && half.1.abs_diff(whole.1) <= 2,
        "{half:?} while fading, {whole:?} before"
    );
}

/// A blend changes the colours and nothing else, and Undo in the toast brings back the ones from before.
#[test]
fn ready_made_colours_can_be_undone() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    let (window, ui) = (&c.window, ui(&c));
    let before = c.draft();
    assert_eq!(ui.get_blends().row_count(), 8);
    click(window, ColourPart::Blend(0).at(window, false));
    assert_eq!(colours(&c, 0)[0], Rgb::new(0x1f, 0xe0, 0xff), "Star Yume");
    let after = c.draft();
    let EffectSpec::Wave {
        speed, direction, ..
    } = after.layers[0].effect
    else {
        panic!()
    };
    assert_eq!((speed, direction), (1.0, Direction::Right));
    assert_eq!(shell(window).get_toast_action(), "Undo");
    shell(window).invoke_toast_clicked();
    c.pump();
    assert_eq!(c.draft(), before);

    // The menu has all of them, under a heading, and marks the one the layer has.
    ui.invoke_blend_clicked(3);
    ui.invoke_blends_opening();
    let rows: Vec<_> = ui.get_blend_rows().iter().collect();
    assert_eq!(rows.len(), 9);
    assert!(rows[0].heading);
    let checked: Vec<_> = rows.iter().filter(|r| r.checked).collect();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].text, "Absinthe");
    // The one the layer has already: nothing to undo.
    c.pump();
    shell(window).invoke_toast_clicked();
    let held = c.draft();
    ui.invoke_blend_clicked(3);
    c.pump();
    let again = c.draft();
    ui.invoke_blend_clicked(3);
    assert_eq!(c.draft(), again);
    assert_ne!(held, again);
}

/// Off: the keyboard goes back to the saved look, the window shows the edits and the draft stays.
#[test]
fn changes_need_not_show_on_the_keyboard() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    let ui = ui(&c);
    ui.invoke_speed_edited(3.0);
    c.pump();
    ui.invoke_set_live(false);
    let log = c.pump();
    assert!(log.contains(&Request::RevertProfile));
    assert!(ui.get_edited() && !ui.get_live());
    ui.invoke_remove_colour(1);
    let log = c.pump();
    assert!(Ctx::previews(&log).is_empty(), "{log:?}");
    assert_eq!(colours(&c, 0), [RED]);
    let window_shows = render();
    let red = window_shows
        .as_slice()
        .iter()
        .filter(|p| p.r > 200 && p.g < 90 && p.b < 90);
    assert!(red.count() > 5000, "the window shows the edits");
    ui.invoke_set_live(true);
    let log = c.pump();
    assert_eq!(Ctx::previews(&log).len(), 1, "the edits go to the keyboard");
}

/// While the picture is paused an edit still shows.
#[test]
fn a_paused_picture_shows_edits() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    let ui = ui(&c);
    ui.invoke_pause();
    c.pump();
    assert!(ui.get_paused());
    let still = c.picture();
    settle();
    assert_eq!(c.picture(), still);
    ui.invoke_blend_clicked(4);
    c.pump();
    let edited = c.picture();
    assert_ne!(edited, still);
    settle();
    assert_eq!(c.picture(), edited, "and stands still again");
    ui.invoke_pause();
    c.pump();
    assert!(!ui.get_paused());
}

#[test]
fn the_board_never_moves() {
    for size in [(WIDTH, HEIGHT), (900, 600)] {
        let c = Ctx::on(Screen::Customise);
        resize(size.0, size.1);
        settle();
        let (ui, layers) = (ui(&c), c.window.global::<LayersUi>());
        let place = board_place(&c);
        let stays = |what: &str| {
            c.pump();
            assert_eq!(board_place(&c), place, "{what} at {size:?}");
        };
        ui.invoke_colour_clicked(0);
        stays("an open colour, edited");
        ui.invoke_colour_edited(100.0, 1.0, 1.0);
        stays("changes to save");
        while ui.get_can_add() {
            ui.invoke_add_colour();
        }
        stays("16 colours");
        ui.invoke_close_colour();
        stays("two rows of colours");
        ui.invoke_pause();
        stays("paused");
        ui.invoke_pause();
        layers.invoke_choose(0);
        stays("a painted layer");
        ui.invoke_tool_picked(gui::CustomiseTool::Select);
        stays("Select");
        go(&c.window, Screen::Keys);
        stays("Keys");
        go(&c.window, Screen::Customise);
        ui.invoke_rename();
        stays("a dialog");
        layers.invoke_rename_cancel();
        // The last layer can't be deleted here; a look may come without any.
        let empty = with_layers(vec![], Screen::Customise);
        resize(size.0, size.1);
        settle();
        assert_eq!(board_place(&empty), place, "no layers at {size:?}");
    }
}

/// The row of the menu, and the name typed in the dialog.
#[test]
fn a_layer_is_renamed_and_kept_as_a_preset() {
    let c = with_layers(vec![wave(&[RED, GREEN])], Screen::Customise);
    let (window, ui) = (&c.window, ui(&c));
    let dialog = window.global::<LayersUi>();
    ui.invoke_rename();
    settle();
    // The name the layer has now is in the field, selected.
    assert_eq!(dialog.get_rename_text(), "Wave");
    for ch in ["C", "a", "n", "d", "y"] {
        press_text(window, ch);
    }
    press_text(window, "\n");
    c.pump();
    assert!(!dialog.get_rename_open());
    assert_eq!(c.draft().layers[0].name, "Candy");
    assert_eq!(sub(&ui), "Candy, layer 1 of 1. Not saved yet");
    // An empty name is the one of the effect again.
    ui.invoke_rename();
    dialog.set_rename_text("".into());
    dialog.invoke_rename();
    c.pump();
    assert_eq!(sub(&ui), "Wave, layer 1 of 1");

    ui.invoke_save_as_preset();
    settle();
    assert!(dialog.get_save_open());
    assert_eq!(dialog.get_save_text(), "Wave");
}

/// The selected layer stays when one comes back from its keys; from elsewhere the look opens on its main layer.
#[test]
fn the_layer_stays_on_the_way_back() {
    let c = Ctx::on(Screen::Customise);
    let window = &c.window;
    window.global::<LayersUi>().invoke_choose(0);
    for screen in [Screen::Keys, Screen::Layers, Screen::Picker] {
        go(window, screen);
        c.pump();
        go(window, Screen::Customise);
        c.pump();
        assert!(ui(&c).get_paints(), "{screen:?}");
    }
    go(window, Screen::Lighting);
    c.pump();
    go(window, Screen::Customise);
    c.pump();
    assert_eq!(ui(&c).get_effect(), "Wave");
    assert_eq!(ui(&c).get_role().word, "Base");
}

#[test]
fn a_look_without_layers_leads_to_the_effects() {
    let c = with_layers(vec![], Screen::Customise);
    let ui = ui(&c);
    assert!(!ui.get_ready() && ui.get_can_add_layer());
    assert_eq!(sub(&ui), "No layers yet");
    // Nothing to edit, nothing breaks.
    ui.invoke_add_colour();
    ui.invoke_blend_clicked(0);
    ui.invoke_rename();
    ui.invoke_speed_edited(2.0);
    assert!(!c.window.global::<LayersUi>().get_rename_open() && !ui.get_edited());
    c.pump();
}
