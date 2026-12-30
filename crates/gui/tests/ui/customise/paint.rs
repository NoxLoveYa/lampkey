//! The tools of a painted layer, each by the pointer and by keys.

use std::collections::BTreeMap;

use gui::{CustomiseTool, Screen, client::Incoming};
use led_core::{
    DeviceId, EffectSpec, Frame, KeyId, Layer, Rgb, color::lookup_color, device::Event,
    ipc::Request,
};
use slint::{
    ComponentHandle, LogicalPosition, Model as _,
    platform::{Key, PointerEventButton, WindowEvent},
};

use super::{
    board::{ColourPart, key_at},
    ui, with_layers,
};
use crate::support::{click, daemon::Ctx, drag, nav, press_key, press_text, settle, shell};

const RED: Rgb = Rgb::new(255, 0, 0);
const BLUE: Rgb = Rgb::new(0, 0, 255);

fn painted(keys: &[(KeyId, Rgb)]) -> Layer {
    Layer::new(EffectSpec::Paint {
        keys: keys.iter().copied().collect(),
    })
}

/// A look with one painted layer over a still blue.
fn paint_on(keys: &[(KeyId, Rgb)]) -> Ctx {
    let c = with_layers(
        vec![painted(keys), Layer::new(EffectSpec::solid(BLUE))],
        Screen::Customise,
    );
    c.window.global::<gui::LayersUi>().invoke_choose(0);
    c.pump();
    c
}

fn held(c: &Ctx) -> BTreeMap<KeyId, Rgb> {
    match &c.draft().layers[0].effect {
        EffectSpec::Paint { keys } => keys.clone(),
        other => panic!("{other:?}"),
    }
}

/// Chooses a tool with its button.
fn tool(c: &Ctx, i: usize) {
    click(&c.window, ColourPart::Tool(i).at(&c.window, true));
}
const BRUSH: usize = 0;
const SELECT: usize = 1;
const PICK: usize = 2;
const FILL: usize = 3;
const ERASE: usize = 4;

/// Puts the focus on the keyboard, with the cursor on `key`.
fn cursor_on(c: &Ctx, key: KeyId) {
    c.window.global::<gui::Stage>().invoke_pointer_leave();
    let stage = c.window.global::<gui::Stage>();
    // Down to the last row and back is the same for every board: start at the top left.
    for _ in 0..20 {
        stage.invoke_arrow(2);
    }
    for _ in 0..8 {
        stage.invoke_arrow(0);
    }
    let layout = c.fake.borrow().layout.clone();
    let rect = |id: KeyId| layout.keys.iter().find(|k| k.id == id).unwrap().rect;
    let [x, y, w, h] = rect(key);
    let first = layout.keys[0].rect;
    for _ in 0..(y - first[1]).round() as i32 {
        stage.invoke_arrow(1);
    }
    let row = layout.keys.iter().filter(|k| {
        let [kx, ky, _, kh] = k.rect;
        (ky + kh / 2.0 - y - h / 2.0).abs() < 0.3 && kx + 0.01 < x + w / 2.0
    });
    for _ in 0..row.count() - 1 {
        stage.invoke_arrow(3);
    }
}

/// One preview per tick, not per move of the pointer.
#[test]
fn the_brush_paints_the_keys_it_crosses() {
    let c = paint_on(&[(KeyId::Digit1, RED)]);
    let (window, ui) = (&c.window, ui(&c));
    assert!(ui.get_paints() && ui.get_can_paint());
    assert_eq!(ui.get_painted_text(), "1 painted key");
    assert_eq!(
        ui.get_code(),
        "#FF0000",
        "the brush takes the layer's colour"
    );
    ui.invoke_colour_edited(210.0, 0.9, 1.0);
    c.pump();
    assert!(!ui.get_edited(), "another colour of the brush is no edit");
    drag(window, key_at(&c, KeyId::KeyA), key_at(&c, KeyId::KeyF));
    let log = c.pump();
    assert_eq!(Ctx::previews(&log).len(), 1, "{log:?}");
    let keys = held(&c);
    for key in [KeyId::KeyA, KeyId::KeyS, KeyId::KeyD, KeyId::KeyF] {
        assert_eq!(keys.get(&key), Some(&Rgb::new(26, 140, 255)), "{key:?}");
    }
    assert_eq!(keys.len(), 5);
    assert!(
        log.iter().all(|r| !matches!(
            r,
            Request::SetKeyColors { .. } | Request::SetStaticColor { .. }
        )),
        "painting edits the draft, not the daemon's old frame"
    );
    assert!(ui.get_edited());
    assert_eq!(ui.get_painted_text(), "5 painted keys");
    assert_eq!(ui.get_colours().row_count(), 2);

    // A frame drawn before the daemon saw the latest edit must not undo the paint.
    click(window, key_at(&c, KeyId::KeyZ));
    let queued = c.take();
    let stale = Frame::for_layout(&c.fake.borrow().layout, Rgb::BLACK);
    c.app.handle(Incoming::Event(Event::Preview {
        device: DeviceId("d1".into()),
        frame: stale,
        keys_down: vec![],
    }));
    let shown = c.app.frame_colors();
    assert_eq!(shown.get(&KeyId::KeyZ), Some(&Rgb::new(26, 140, 255)));
    c.sent.borrow_mut().extend(queued);
    c.pump();

    // By keys: the cursor and Space.
    cursor_on(&c, KeyId::KeyG);
    window.global::<gui::Stage>().invoke_activate();
    assert!(held(&c).contains_key(&KeyId::KeyG));
}

/// A colour chosen while keys are selected paints them and no others.
#[test]
fn select_then_choose_a_colour() {
    let c = paint_on(&[(KeyId::Digit1, RED)]);
    let (window, ui) = (&c.window, ui(&c));
    tool(&c, SELECT);
    assert_eq!(ui.get_tool(), CustomiseTool::Select);
    let (from, to) = (key_at(&c, KeyId::KeyI), key_at(&c, KeyId::KeyL));
    // The box is on screen while it is dragged.
    let w = window.window();
    let at = |(x, y): (f32, f32)| LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    w.dispatch_event(WindowEvent::PointerMoved { position: at(from) });
    w.dispatch_event(WindowEvent::PointerPressed {
        position: at(from),
        button,
    });
    w.dispatch_event(WindowEvent::PointerMoved { position: at(to) });
    settle();
    assert!(ui.get_boxing() && ui.get_box_width() > 1.0 && ui.get_box_height() > 0.5);
    w.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button,
    });
    settle();
    assert!(!ui.get_boxing());
    let selected = ui.get_selected_keys();
    assert!(selected >= 4, "{selected}");
    assert_eq!(ui.get_painted_text(), format!("{selected} keys selected"));
    assert_eq!(held(&c).len(), 1, "nothing is painted yet");
    ui.invoke_colour_edited(120.0, 1.0, 1.0);
    c.pump();
    let green = Rgb::new(0, 255, 0);
    let keys = held(&c);
    assert_eq!(
        keys.values().filter(|c| **c == green).count() as i32,
        selected
    );
    assert_eq!(keys.get(&KeyId::Digit1), Some(&RED));
    // One undo of the selection, then of the screen.
    press_key(window, Key::Escape);
    assert_eq!(ui.get_selected_keys(), 0);
    assert_eq!(nav(window).get_screen(), Screen::Customise);

    // By keys, the space bar with all its lights is one key.
    cursor_on(&c, KeyId::KeyV);
    let stage = window.global::<gui::Stage>();
    stage.invoke_activate();
    stage.invoke_arrow(1);
    stage.invoke_activate();
    assert_eq!(ui.get_painted_text(), "2 keys selected");
    ui.invoke_colour_edited(0.0, 0.0, 1.0);
    let keys = held(&c);
    assert_eq!(lookup_color(&keys, KeyId::KeyV), Some(Rgb::WHITE));
    let layout = c.fake.borrow().layout.clone();
    for light in layout.keys.iter().filter(|k| k.id.base() == KeyId::Space) {
        assert_eq!(lookup_color(&keys, light.id), Some(Rgb::WHITE));
    }
    ui.invoke_clear();
    assert_eq!(ui.get_selected_keys(), 0, "Select none");
    assert!(!held(&c).is_empty());
}

#[test]
fn pick_takes_the_colour_of_a_key_once() {
    let c = paint_on(&[(KeyId::Digit1, RED)]);
    let (window, ui) = (&c.window, ui(&c));
    tool(&c, PICK);
    click(window, key_at(&c, KeyId::KeyA));
    assert_eq!(ui.get_code(), "#0000FF", "what the layer below shows");
    assert_eq!(ui.get_tool(), CustomiseTool::Brush);
    assert!(!ui.get_edited());
    ui.invoke_tool_picked(CustomiseTool::Pick);
    cursor_on(&c, KeyId::Digit1);
    window.global::<gui::Stage>().invoke_activate();
    assert_eq!(ui.get_code(), "#FF0000");
    assert_eq!(ui.get_tool(), CustomiseTool::Brush);
    // For selected keys: they take it, and stay selected.
    ui.invoke_tool_picked(CustomiseTool::Select);
    click(window, key_at(&c, KeyId::KeyJ));
    assert_eq!(ui.get_selected_keys(), 1);
    ui.invoke_tool_picked(CustomiseTool::Pick);
    click(window, key_at(&c, KeyId::Digit1));
    assert_eq!(held(&c).get(&KeyId::KeyJ), Some(&RED));
    assert_eq!(ui.get_tool(), CustomiseTool::Select);
}

/// The stage shows the daemon's Caps Lock light; a pick takes the look's colour from under it.
#[test]
fn pick_does_not_take_the_caps_lock_light() {
    let c = paint_on(&[(KeyId::Digit1, RED)]);
    let (window, ui) = (&c.window, ui(&c));
    let light = Rgb::new(10, 200, 30);
    c.fake.borrow_mut().lit = Some((KeyId::CapsLock, light));
    c.pushed_preview();
    assert_eq!(c.app.frame_colors()[&KeyId::CapsLock], light);
    tool(&c, PICK);
    click(window, key_at(&c, KeyId::CapsLock));
    c.pump();
    assert_eq!(ui.get_code(), "#0000FF");
    assert_eq!(ui.get_tool(), CustomiseTool::Brush);
    assert_eq!(c.app.frame_colors()[&KeyId::CapsLock], light, "still lit");
    // Selected keys take it into the draft.
    tool(&c, SELECT);
    click(window, key_at(&c, KeyId::KeyJ));
    ui.invoke_tool_picked(CustomiseTool::Pick);
    click(window, key_at(&c, KeyId::CapsLock));
    c.pump();
    assert_eq!(held(&c).get(&KeyId::KeyJ), Some(&BLUE));
    assert_eq!(ui.get_tool(), CustomiseTool::Select);
}

#[test]
fn fill_and_clear_can_be_undone() {
    let c = paint_on(&[(KeyId::Digit1, RED)]);
    let (window, ui) = (&c.window, ui(&c));
    let before = c.draft();
    tool(&c, FILL);
    let all = c.fake.borrow().layout.keys.len();
    assert_eq!(held(&c).len(), all);
    assert_eq!(ui.get_tool(), CustomiseTool::Brush, "Fill acts at once");
    c.pump();
    shell(window).invoke_toast_clicked();
    c.pump();
    assert_eq!(c.draft(), before);
    ui.invoke_clear();
    assert!(held(&c).is_empty() && !ui.get_can_clear());
    assert_eq!(ui.get_painted_text(), "No painted keys");
    assert_eq!(shell(window).get_toast_text(), "Paint cleared");
    shell(window).invoke_toast_clicked();
    assert_eq!(c.draft(), before);

    // By keys: Enter on the button.
    tool(&c, BRUSH);
    for _ in 0..3 {
        press_key(window, Key::RightArrow);
    }
    press_text(window, "\n");
    assert_eq!(held(&c).len(), all);
}

#[test]
fn erase_clears_painted_keys() {
    let c = paint_on(&[
        (KeyId::KeyA, RED),
        (KeyId::KeyS, RED),
        (KeyId::KeyD, RED),
        (KeyId::Space, RED),
    ]);
    let (window, ui) = (&c.window, ui(&c));
    tool(&c, ERASE);
    click(window, key_at(&c, KeyId::KeyP));
    assert!(!ui.get_edited(), "nothing to clear there");
    drag(window, key_at(&c, KeyId::KeyA), key_at(&c, KeyId::KeyS));
    c.pump();
    assert_eq!(held(&c).len(), 2);
    let shown = c.app.frame_colors();
    assert_eq!(
        shown.get(&KeyId::KeyA),
        Some(&BLUE),
        "the layer below shows"
    );
    cursor_on(&c, KeyId::KeyD);
    window.global::<gui::Stage>().invoke_activate();
    assert_eq!(held(&c).into_keys().collect::<Vec<_>>(), [KeyId::Space]);
}

/// A colour of the row is the one of the brush from now on.
#[test]
fn the_colours_of_a_painted_layer() {
    let c = paint_on(&[(KeyId::KeyA, RED), (KeyId::KeyS, BLUE)]);
    let ui = ui(&c);
    assert_eq!(ui.get_colours().row_count(), 2);
    assert!(!ui.get_can_add() && !ui.get_can_remove());
    let blue = ui.get_codes().iter().position(|c| c == "#0000FF").unwrap();
    ui.invoke_colour_clicked(blue as i32);
    assert_eq!(
        (ui.get_code().as_str(), ui.get_open()),
        ("#0000FF", blue as i32)
    );
    assert!(!ui.get_edited());
    // A new colour stands with them before it is used.
    ui.invoke_code_edited("#112233".into());
    assert_eq!(ui.get_colours().row_count(), 3);
    assert_eq!(ui.get_open(), 2);
}

/// Paint on a hidden layer would not be seen, and without a keyboard there is nothing to paint on.
#[test]
fn a_hidden_layer_is_not_painted() {
    let mut layer = painted(&[(KeyId::KeyA, RED)]);
    layer.enabled = false;
    let c = with_layers(vec![layer], Screen::Customise);
    let ui = ui(&c);
    assert!(ui.get_paints() && !ui.get_can_paint());
    assert!(ui.get_hint().contains("hidden"));
    let before = c.draft();
    click(&c.window, key_at(&c, KeyId::KeyG));
    assert_eq!(c.draft(), before);
}
