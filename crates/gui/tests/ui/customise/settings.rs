//! "More settings": the panel with the settings an effect has of its own.

use gui::{LayersUi, PickerUi, PresetsUi, Screen, client::Incoming};
use led_core::{
    Dials, EffectKind, EffectSpec, Layer, Scene, Unit,
    dial::tide,
    ipc::{Request, Response},
};
use slint::{
    ComponentHandle as _, Model as _,
    platform::{Key, PointerEventButton, WindowEvent},
};

use super::{
    board::board_place,
    colours,
    shots::{assert_fits, boards, on_board, shots},
    ui, with_layers,
};
use crate::support::{
    HEIGHT, WIDTH, advance, click,
    daemon::Ctx,
    drag, go, move_to, press_key, press_text, render, resize, settle, shell, shot_both,
    spoken::{
        AccessibleRole::{self, Button, Groupbox, RadioButton, Slider},
        Spoken, find, focused, spoken,
    },
};

fn tide() -> Layer {
    Layer::new(EffectSpec::default_for(EffectKind::Scene(Scene::Tide)))
}

fn wave() -> Layer {
    Layer::new(EffectSpec::default_for(EffectKind::Wave))
}

/// Customise with one layer, the panel open.
fn opened(layer: Layer) -> Ctx {
    let c = with_layers(vec![layer], Screen::Customise);
    click_on(&c, Button, "More settings");
    assert!(ui(&c).get_settings_open());
    c
}

fn the(c: &Ctx, role: AccessibleRole, name: &str) -> Spoken {
    find(&c.window, role, name)
        .unwrap_or_else(|| panic!("no {role:?} {name:?} in {:#?}", spoken(&c.window)))
}

fn click_on(c: &Ctx, role: AccessibleRole, name: &str) {
    click(&c.window, the(c, role, name).middle());
}

fn there(c: &Ctx, name: &str) -> bool {
    find(&c.window, Button, name).is_some()
}

/// Drags the knob of a setting from the middle of its slider to `share` (0 to 1) of it.
fn slide(c: &Ctx, name: &str, share: f32) {
    let slider = the(c, Slider, name);
    let [left, _, right, _] = slider.place;
    let to = left + 8.0 + share * (right - left - 16.0);
    drag(&c.window, slider.middle(), (to, slider.middle().1));
    settle();
}

/// What the settings of the first layer hold, as in a file.
fn held(c: &Ctx) -> serde_json::Value {
    serde_json::to_value(c.draft().layers[0].effect.settings().unwrap()).unwrap()
}

fn texts(c: &Ctx) -> Vec<String> {
    let rows = ui(c).get_settings_now();
    rows.iter().map(|row| row.text.to_string()).collect()
}

/// Every effect that declares settings, at its defaults.
fn effects_with_settings() -> Vec<EffectSpec> {
    let scenes = Scene::ALL.iter().copied().map(EffectKind::Scene);
    let kinds = EffectKind::ALL.into_iter().chain(scenes);
    let mut effects: Vec<_> = kinds
        .filter(|kind| !kind.dials().is_empty())
        .map(EffectSpec::default_for)
        .collect();
    for effect in &mut effects {
        // One still colour has none.
        if let EffectSpec::Static { colors, .. } = effect {
            colors.push(led_core::Rgb::new(0, 0, 255));
        }
    }
    effects
}

#[test]
fn the_panel_opens_and_closes() {
    let c = opened(tide());
    let (window, ui) = (&c.window, ui(&c));
    assert_eq!(focused(window), "Rest when low", "the first control");
    assert!(!there(&c, "More settings") && find(window, Slider, "Speed").is_none());
    click_on(&c, Button, "Close");
    assert!(!ui.get_settings_open());
    assert_eq!(focused(window), "More settings");
    assert!(find(window, Slider, "Speed").is_some());

    // Esc closes the panel, then the screen.
    click_on(&c, Button, "More settings");
    press_key(window, Key::Escape);
    assert!(!ui.get_settings_open());
    assert_eq!(shell(window).get_screen(), Screen::Customise);
    press_key(window, Key::Escape);
    assert_eq!(shell(window).get_screen(), Screen::Lighting);

    // It goes with the screen.
    go(window, Screen::Customise);
    c.pump();
    click_on(&c, Button, "More settings");
    go(window, Screen::Layers);
    c.pump();
    go(window, Screen::Customise);
    c.pump();
    assert!(!ui.get_settings_open());
    assert_ne!(focused(window), "More settings");
}

/// The panel is on top of an open colour, which is still open when the panel closes.
#[test]
fn an_open_colour_waits_under_the_panel() {
    let c = with_layers(vec![tide()], Screen::Customise);
    ui(&c).invoke_colour_clicked(1);
    settle();
    click_on(&c, Button, "More settings");
    assert_eq!(focused(&c.window), "Rest when low");
    assert!(find(&c.window, Slider, "Hue").is_none());
    press_key(&c.window, Key::Escape);
    assert_eq!(ui(&c).get_open(), 1);
    assert!(find(&c.window, Slider, "Hue").is_some());

    // After an Undo the editor still changes the colour it says is open.
    click_on(&c, Button, "More settings");
    slide(&c, "Foam", 1.0);
    click_on(&c, Button, "Reset all");
    shell(&c.window).invoke_toast_clicked();
    c.pump();
    press_key(&c.window, Key::Escape);
    assert_eq!(ui(&c).get_open(), 1);
    let before = colours(&c, 0);
    ui(&c).invoke_colour_edited(120.0, 1.0, 1.0);
    c.pump();
    let after = colours(&c, 0);
    assert_ne!(after[1], before[1]);
    assert_eq!((after[0], &after[2..]), (before[0], &before[2..]));
}

/// The panel is that of one effect: it closes when an Undo brings back another one on the same layer.
#[test]
fn an_undo_that_changes_the_effect_closes_the_panel() {
    let c = with_layers(vec![wave()], Screen::Picker);
    let picker = c.window.global::<PickerUi>();
    let chip = gui::roles::ALL
        .iter()
        .position(|role| *role == EffectKind::Scene(Scene::Tide).role())
        .unwrap();
    picker.invoke_pick_chip(chip as i32);
    settle();
    let at = picker
        .get_cards()
        .iter()
        .position(|card| card.name == "Tide")
        .unwrap();
    picker.invoke_choose(at as i32);
    settle();
    click_on(&c, Button, "More settings");
    assert!(ui(&c).get_settings_open());
    shell(&c.window).invoke_toast_clicked();
    c.pump();
    assert_eq!(c.draft().layers[0], wave());
    assert!(!ui(&c).get_settings_open());
    assert_ne!(focused(&c.window), "");
}

/// A look made from a preset gets its id a moment later: that is not another look.
#[test]
fn a_look_that_gets_its_id_keeps_what_is_open() {
    let c = Ctx::on(Screen::Presets);
    let presets = c.window.global::<PresetsUi>();
    let at = presets
        .get_cards()
        .iter()
        .position(|card| card.name == "Wildfire")
        .unwrap();
    presets.invoke_use(at as i32);
    // Nothing was answered: the look is still being made.
    go(&c.window, Screen::Customise);
    settle();
    assert_eq!(c.draft().id.as_str(), "new");
    ui(&c).invoke_colour_clicked(1);
    settle();
    click_on(&c, Button, "More settings");
    c.pump();
    assert_ne!(c.draft().id.as_str(), "new");
    assert!(ui(&c).get_settings_open());
    assert_eq!(ui(&c).get_open(), 1);
}

/// Without a look there is no panel, so none takes the next Esc.
#[test]
fn a_look_that_goes_away_takes_the_panel_with_it() {
    let c = Ctx::on(Screen::Presets);
    let presets = c.window.global::<PresetsUi>();
    let at = presets
        .get_cards()
        .iter()
        .position(|card| card.name == "Wildfire")
        .unwrap();
    presets.invoke_use(at as i32);
    go(&c.window, Screen::Customise);
    settle();
    click_on(&c, Button, "More settings");
    assert!(ui(&c).get_settings_open());
    // The daemon does not make it.
    let (_, tag) = (c.take().into_iter())
        .find(|(request, _)| matches!(request, Request::ImportProfile { .. }))
        .expect("the look is asked for");
    let refused = Response::Error("no".into());
    c.app.handle(Incoming::Reply(tag, refused));
    settle();
    assert!(!ui(&c).get_settings_open());
}

/// A drag that the window loses ends as one that was let go: the knob goes to a step.
#[test]
fn a_cancelled_drag_leaves_the_knob_on_a_step() {
    let picture = |let_go: bool| {
        let c = opened(tide());
        let window = c.window.window();
        let slider = the(&c, Slider, "Rest when low");
        let [left, _, right, _] = slider.place;
        // Between two steps of the slider.
        let to = slint::LogicalPosition::new(
            left + 8.0 + 0.32 * (right - left - 16.0),
            slider.middle().1,
        );
        let button = PointerEventButton::Left;
        let from = slint::LogicalPosition::new(slider.middle().0, slider.middle().1);
        window.dispatch_event(WindowEvent::PointerMoved { position: from });
        window.dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button,
        });
        window.dispatch_event(WindowEvent::PointerMoved { position: to });
        if let_go {
            window.dispatch_event(WindowEvent::PointerReleased {
                position: to,
                button,
            });
        }
        window.dispatch_event(WindowEvent::PointerExited);
        settle();
        assert_eq!(held(&c)["rest_low"], 3.0);
        // The slider alone: what is around it moves with the clock.
        let shown = render();
        let width = shown.width() as usize;
        let [l, t, r, b] = slider.place.map(|v| (v * window.scale_factor()) as usize);
        (t..b)
            .flat_map(|y| shown.as_slice()[y * width + l..y * width + r].to_vec())
            .collect::<Vec<_>>()
    };
    assert!(
        picture(false) == picture(true),
        "the knob is between two steps"
    );
}

#[test]
fn a_setting_goes_to_the_layer() {
    let c = opened(tide());
    slide(&c, "Foam", 1.0);
    assert_eq!(held(&c), serde_json::json!({ "foam": 200.0 }));
    assert_eq!(texts(&c)[5], "200%");
    let log = c.pump();
    assert_eq!(Ctx::previews(&log).len(), 1, "a drag is one preview");
    // Between two steps: the nearest.
    slide(&c, "Rest when low", 0.32);
    assert_eq!(held(&c)["rest_low"], 3.0);
    assert_eq!(the(&c, Slider, "Rest when low").value, "3 seconds");
    assert!(ui(&c).get_edited());
}

#[test]
fn a_pair_pushes_and_never_crosses() {
    let c = opened(tide());
    slide(&c, "Lowest point", 1.0);
    assert_eq!(held(&c), serde_json::json!({ "low": 60.0 }));
    slide(&c, "Highest point", 0.0);
    assert_eq!(held(&c), serde_json::json!({ "low": 20.0, "high": 40.0 }));
    assert_eq!(texts(&c)[2..4], ["20%", "40%"]);
    slide(&c, "Lowest point", 1.0);
    assert_eq!(held(&c), serde_json::json!({ "low": 60.0, "high": 80.0 }));
    assert_eq!(texts(&c)[2..4], ["60%", "80%"]);
}

#[test]
fn one_setting_goes_back() {
    let c = opened(tide());
    slide(&c, "Highest point", 1.0);
    slide(&c, "Foam", 0.0);
    assert!(!there(&c, "Reset Lowest point"), "only of a changed one");
    let row = ui(&c).get_settings_now().row_data(3).unwrap();
    assert_eq!(row.back, "Back to 88%");
    click_on(&c, Button, "Reset Highest point");
    assert_eq!(held(&c), serde_json::json!({ "foam": 0.0 }));
    assert!(!there(&c, "Reset Highest point") && there(&c, "Reset Foam"));
    assert_eq!(focused(&c.window), "Highest point", "the button is gone");
    // The knob went back too: a step from there.
    press_key(&c.window, Key::RightArrow);
    assert_eq!(held(&c)["high"], 89.0);
}

#[test]
fn all_settings_go_back_and_can_be_undone() {
    let c = opened(tide());
    assert!(!the(&c, Button, "Reset all").enabled);
    slide(&c, "Foam", 0.0);
    slide(&c, "Uneven waves", 1.0);
    let before = c.draft();
    click_on(&c, Button, "Reset all");
    assert_eq!(held(&c), serde_json::json!({}));
    assert!(!the(&c, Button, "Reset all").enabled);
    assert_eq!(focused(&c.window), "Rest when low");
    let toast = shell(&c.window);
    assert_eq!(
        toast.get_toast_text(),
        "Settings of Tide are back to normal"
    );
    assert_eq!(toast.get_toast_action(), "Undo");
    toast.invoke_toast_clicked();
    c.pump();
    assert_eq!(c.draft(), before);
    assert!(ui(&c).get_settings_open());
    assert_eq!(texts(&c)[4..], ["200%", "0%"]);
}

/// The rows and the values are those of the layer on show, and the panel closes with it.
#[test]
fn another_effect_brings_its_own_settings() {
    let mut calm = tide();
    let held = calm.effect.settings_mut().unwrap();
    held.set(tide::ALL, "rest_low", 4.0);
    let c = with_layers(vec![calm, wave()], Screen::Customise);
    click_on(&c, Button, "More settings");
    let ui = ui(&c);
    let names = || -> Vec<String> {
        let rows = ui.get_settings();
        rows.iter().map(|row| row.name.to_string()).collect()
    };
    let labels = |kind: EffectKind| -> Vec<&str> { kind.dials().iter().map(|d| d.label).collect() };
    assert_eq!(names(), labels(EffectKind::Scene(Scene::Tide)));
    assert_eq!(texts(&c)[0], "4.0 s");
    assert!(ui.get_settings_differ());

    let layers = c.window.global::<LayersUi>();
    layers.invoke_choose(1);
    c.pump();
    assert!(!ui.get_settings_open() && !ui.get_settings_differ());
    assert_eq!(names(), labels(EffectKind::Wave));
    assert_eq!(texts(&c)[0], "100%");
    layers.invoke_choose(0);
    c.pump();
    assert_eq!(texts(&c)[0], "4.0 s");
}

/// The tray chose a look whose layer has no settings: panel and button are gone, and the keys still work.
#[test]
fn the_focus_is_not_lost_with_the_panel() {
    let c = Ctx::on(Screen::Customise);
    click_on(&c, Button, "More settings");
    c.tray("work");
    assert!(!ui(&c).get_settings_open() && !there(&c, "More settings"));
    assert_ne!(focused(&c.window), "");
    press_key(&c.window, Key::Escape);
    assert_eq!(shell(&c.window).get_screen(), Screen::Lighting);
}

#[test]
fn no_button_without_settings() {
    let one_colour = EffectSpec::solid(led_core::Rgb::new(255, 0, 0));
    let c = with_layers(vec![Layer::new(one_colour)], Screen::Customise);
    assert!(!there(&c, "More settings"));
    let c = with_layers(vec![tide()], Screen::Customise);
    assert!(there(&c, "More settings"));
}

/// From the button through the panel and back, with the keys alone.
#[test]
fn the_panel_with_the_keys() {
    let c = with_layers(vec![tide()], Screen::Customise);
    let window = &c.window;
    for _ in 0..16 {
        if focused(window) == "More settings" {
            break;
        }
        press_key(window, Key::Tab);
    }
    assert_eq!(focused(window), "More settings");
    press_text(window, "\n");
    assert_eq!(focused(window), "Rest when low");
    press_key(window, Key::RightArrow);
    assert_eq!(held(&c), serde_json::json!({ "rest_low": 0.5 }));
    press_key(window, Key::PageUp);
    assert_eq!(held(&c)["rest_low"], 5.5);
    press_key(window, Key::End);
    assert_eq!(held(&c)["rest_low"], 10.0);
    // Row by row, each reset after its control.
    press_key(window, Key::Tab);
    assert_eq!(focused(window), "Reset Rest when low");
    press_text(window, "\n");
    assert_eq!(held(&c), serde_json::json!({}));
    assert_eq!(focused(window), "Rest when low");
    for next in ["Rest when high", "Lowest point", "Highest point"] {
        press_key(window, Key::Tab);
        assert_eq!(focused(window), next);
    }
    press_key(window, Key::Home);
    assert_eq!(held(&c), serde_json::json!({ "high": 40.0 }));
    for back in [
        "Lowest point",
        "Rest when high",
        "Rest when low",
        "Close",
        "Reset all",
    ] {
        press_key(window, Key::Backtab);
        assert_eq!(focused(window), back);
    }
    press_text(window, "\n");
    assert_eq!(held(&c), serde_json::json!({}));
    press_key(window, Key::Escape);
    assert_eq!(focused(window), "More settings");
}

#[test]
fn a_choice_by_pointer_and_by_keys() {
    let c = opened(wave());
    click_on(&c, RadioButton, "Bands");
    assert_eq!(held(&c), serde_json::json!({ "edges": 1.0 }));
    let row = ui(&c).get_settings_now().row_data(3).unwrap();
    assert_eq!(row.back, "Back to Blend");
    press_key(&c.window, Key::LeftArrow);
    press_text(&c.window, "\n");
    assert_eq!(held(&c), serde_json::json!({}));
    assert_eq!(focused(&c.window), "Blend", "choosing keeps the focus");
    // Both ways from the middle.
    slide(&c, "Tilt", 0.0);
    assert_eq!(the(&c, Slider, "Tilt").value, "-100 percent");
}

#[test]
fn the_panel_for_a_screen_reader() {
    let mut layer = tide();
    let held = layer.effect.settings_mut().unwrap();
    held.set(tide::ALL, "rest_low", 3.0);
    let c = opened(layer);
    the(&c, Groupbox, "Settings of Tide");
    let sliders: Vec<_> = spoken(&c.window)
        .into_iter()
        .filter(|s| s.role == Slider)
        .map(|s| (s.name, s.value))
        .collect();
    let expected = [
        ("Rest when low", "3 seconds"),
        ("Rest when high", "0 seconds"),
        ("Lowest point", "12 percent"),
        ("Highest point", "88 percent"),
        ("Uneven waves", "100 percent"),
        ("Foam", "100 percent"),
    ];
    let expected = expected.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(sliders, expected);
    assert!(there(&c, "Reset Rest when low"));
}

/// Every effect, with all its settings changed: nothing leaves the dock or lies on another control, in both sizes,
/// and the keyboard stays where it is.
#[test]
fn the_settings_of_every_effect_fit() {
    for mut effect in effects_with_settings() {
        let (kind, dials) = (effect.kind(), effect.kind().dials());
        let held: &mut Dials = effect.settings_mut().unwrap();
        for dial in dials {
            held.set(dials, dial.id, dial.others()[0]);
        }
        let c = with_layers(vec![Layer::new(effect)], Screen::Customise);
        for size in [(900, 600), (WIDTH, HEIGHT)] {
            resize(size.0, size.1);
            settle();
            let board = board_place(&c);
            click_on(&c, Button, "More settings");
            assert_eq!(board_place(&c), board, "{kind:?} at {size:?}");
            assert_fits(&format!("{kind:?} at {size:?}"));
            let group = the(&c, Groupbox, &format!("Settings of {}", kind.label()));
            let [left, top, right, bottom] = group.place;
            let controls: Vec<Spoken> = spoken(&c.window)
                .into_iter()
                .filter(|s| s.role != Groupbox)
                .filter(|s| s.place[0] >= left - 1.0 && s.place[1] >= top - 1.0)
                .collect();
            for (dial, now) in dials.iter().zip(ui(&c).get_settings_now().iter()) {
                let has = |role, name: &str| {
                    let found = controls.iter().any(|s| s.role == role && s.name == name);
                    assert!(found, "{kind:?}: no {name} in {controls:#?}");
                };
                match dial.unit {
                    Unit::Choice(names) => names.iter().for_each(|name| has(RadioButton, name)),
                    _ => has(Slider, dial.label),
                }
                if now.differs {
                    has(Button, &format!("Reset {}", dial.label));
                }
            }
            for (i, a) in controls.iter().enumerate() {
                assert!(
                    a.place[2] <= right + 1.0 && a.place[3] <= bottom + 1.0,
                    "{kind:?}: {a:?}"
                );
                // The items of a choice lie in it.
                for b in controls[i + 1..]
                    .iter()
                    .filter(|_| a.role != AccessibleRole::RadioGroup)
                {
                    let apart = a.place[2] <= b.place[0]
                        || b.place[2] <= a.place[0]
                        || a.place[3] <= b.place[1]
                        || b.place[3] <= a.place[1];
                    assert!(apart, "{kind:?} at {size:?}: {a:?} on {b:?}");
                }
            }
            press_key(&c.window, Key::Escape);
        }
    }
}

/// `customise-settings-<state>[-900x600]-{dark,light}.png`.
#[test]
fn settings_pictures() {
    let (_, board) = &boards()[0];
    let look = |layer: Layer| {
        let c = on_board(board, "Slow shore", vec![layer], Screen::Customise);
        // The daemon of the tests draws no scenes: the window plays the layer itself.
        ui(&c).invoke_set_live(false);
        c.pump();
        // The message about that goes.
        advance(9_000);
        settle();
        c
    };
    let mut shore = tide();
    let held = shore.effect.settings_mut().unwrap();
    for (id, value) in [
        ("rest_low", 3.0),
        ("low", 18.0),
        ("high", 95.0),
        ("foam", 150.0),
    ] {
        held.set(tide::ALL, id, value);
    }
    let c = look(tide());
    shots(&c, "customise-settings-closed");
    click_on(&c, Button, "More settings");
    shots(&c, "customise-settings-tide-usual");

    let c = look(shore);
    click_on(&c, Button, "More settings");
    shots(&c, "customise-settings-tide");
    press_key(&c.window, Key::Tab);
    shot_both("customise-settings-focus", &c.window);
    let (x, y) = the(&c, Button, "Reset Highest point").middle();
    move_to(&c.window, x, y);
    shot_both("customise-settings-hover", &c.window);
    move_to(&c.window, 550.0, 100.0);
    resize(1920, 1080);
    settle();
    shot_both("customise-settings-tide-1920x1080", &c.window);

    let c = look(wave());
    click_on(&c, Button, "More settings");
    click_on(&c, RadioButton, "Bands");
    slide(&c, "Tilt", 0.3);
    c.pump();
    shots(&c, "customise-settings-wave");
    click_on(&c, Button, "Reset all");
    shots(&c, "customise-settings-reset");
}
