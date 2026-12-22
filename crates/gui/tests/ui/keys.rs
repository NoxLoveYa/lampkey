//! Keys: the tools that choose and paint keys.

use crate::support::{
    click,
    daemon::{Ctx, held_keys, paint_keys},
    drag, settle, shot, shot_both,
};
use gui::{Screen, Tool, client::Incoming, sample};
use led_core::{DeviceId, Frame, KeyId, Rgb, device::Event, ipc::Request};

/// One preview per tick, not per move of the pointer.
#[test]
fn the_brush_and_the_selection_paint_the_draft() {
    let c = Ctx::on(Screen::Keys);
    let (window, model) = (&c.window, c.model());
    let app = &c.app;
    let ansi = sample::ansi_60(false);
    let d1 = DeviceId("d1".into());
    // ---- The brush paints into the draft's paint layer; one preview per tick, not per move ----
    model.invoke_select_layer(0);
    model.set_tool(Tool::Brush);
    model.set_hue(210.0);
    model.set_sat(0.9);
    model.set_val(1.0);
    model.invoke_color_edited();
    settle();
    let before_keys = paint_keys(&c.draft(), 0);
    drag(window, (330.0, 300.0), (470.0, 300.0));
    let log = c.pump();
    let previews = Ctx::previews(&log);
    assert_eq!(previews.len(), 1, "one preview per tick: {log:?}");
    assert!(
        paint_keys(&c.draft(), 0) >= before_keys + 3,
        "a drag paints the keys it crosses"
    );
    assert!(
        log.iter().all(|r| !matches!(
            r,
            Request::SetKeyColors { .. } | Request::SetStaticColor { .. }
        )),
        "painting edits the draft, not the daemon's old frame"
    );
    assert!(model.get_unsaved());
    shot("lighting-unsaved-dark");

    // A frame rendered before the daemon saw the latest edit must not undo the paint.
    let before = app.frame_colors();
    model.set_hue(30.0);
    model.invoke_color_edited();
    drag(window, (330.0, 340.0), (400.0, 340.0));
    settle();
    let queued = c.take();
    let stale = Frame::for_layout(&ansi, Rgb::BLACK);
    app.handle(Incoming::Event(Event::Preview {
        device: d1.clone(),
        frame: stale,
        keys_down: vec![],
    }));
    assert_ne!(app.frame_colors(), before);
    assert!(
        app.frame_colors().values().any(|c| *c != Rgb::BLACK),
        "a frame from before the edit was drawn over the paint"
    );
    c.sent.borrow_mut().extend(queued);
    c.pump();

    // Select tool + color edit paints exactly the selected keys, fill all paints every key.
    model.set_tool(Tool::Select);
    drag(window, (330.0, 260.0), (440.0, 330.0));
    let selected = model.get_selection_count();
    assert!(selected >= 2, "box selection: {selected}");
    let n = paint_keys(&c.draft(), 0);
    model.set_hue(120.0);
    model.invoke_color_edited();
    let after = paint_keys(&c.draft(), 0);
    assert!(after >= n && after <= n + selected as usize);
    c.pump();
    model.invoke_fill_all();
    c.pump();
    assert_eq!(paint_keys(&c.draft(), 0), ansi.keys.len());
    model.invoke_clear_paint();
    c.pump();
    assert_eq!(paint_keys(&c.draft(), 0), 0);
    model.invoke_revert_profile();
    c.pump();
    assert!(!model.get_unsaved());
}

#[test]
fn one_click_picks_a_color() {
    let c = Ctx::on(Screen::Keys);
    let (window, model) = (&c.window, c.model());
    // Eyedropper of the picker: one click on a key picks into the picker and the brush stays.
    model.invoke_select_layer(0);
    model.set_tool(Tool::Brush);
    model.invoke_arm_pick();
    assert!(model.get_pick_armed());
    click(window, (350.0, 305.0));
    assert!(!model.get_pick_armed(), "one pick, then it stops waiting");
    assert_eq!(model.get_tool(), Tool::Brush);
    model.invoke_arm_pick();
    model.invoke_cancel_pick();
    assert!(!model.get_pick_armed());
    c.pump();
}

#[test]
fn held_keys_sink() {
    let c = Ctx::on(Screen::Keys);
    let (window, model) = (&c.window, c.model());
    // ---- Keys held: the caps sink while pressed ----
    c.fake.borrow_mut().keys_down = vec![KeyId::KeyA, KeyId::KeyS, KeyId::KeyD];
    c.pushed_preview();
    assert_eq!(held_keys(&model), 3);
    shot_both("lighting-keys-held", window);
    c.fake.borrow_mut().keys_down.clear();
    c.pushed_preview();
    assert_eq!(held_keys(&model), 0);
}
