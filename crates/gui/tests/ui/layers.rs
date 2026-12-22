//! Layers: the order of the layers of a look.

use crate::support::{
    daemon::{Ctx, kinds},
    drag, move_to, settle, ux_both,
};
use gui::{LayerKind, Screen};
use led_core::EffectKind;
use slint::Model as _;

#[test]
fn where_a_layer_goes_and_how_it_moves() {
    let c = Ctx::on(Screen::Layers);
    let (window, model) = (&c.window, c.model());
    // ---- Stack rules: where a layer goes, which one is hidden, drag, no layers, shortcuts ----
    model.invoke_add_layer(LayerKind::Breathing);
    assert_eq!(
        kinds(&c.draft()),
        [EffectKind::Paint, EffectKind::Breathing, EffectKind::Wave],
        "a full-key effect goes above the highest full-key layer"
    );
    model.invoke_add_layer(LayerKind::Fade);
    assert_eq!(
        kinds(&c.draft()),
        [
            EffectKind::Fade,
            EffectKind::Paint,
            EffectKind::Breathing,
            EffectKind::Wave
        ],
        "a reactive effect goes on top"
    );
    let wave_row = model.get_layers().row_data(3).unwrap();
    assert!(
        wave_row.covered && wave_row.sub == "Hidden by Breathing",
        "{wave_row:?}"
    );
    model.invoke_select_layer(3);
    assert!(model.get_insp_covered_note().contains("Breathing"));
    settle();
    ux_both("lighting-covered", window);

    // Drag the Fade row (the grip is the row's left edge) two rows down: one move, the list follows.
    model.invoke_select_layer(0);
    settle();
    move_to(window, 900.0, 175.0);
    drag(window, (776.0, 175.0), (776.0, 175.0 + 2.0 * 38.0));
    settle();
    assert_eq!(
        kinds(&c.draft()),
        [
            EffectKind::Paint,
            EffectKind::Breathing,
            EffectKind::Fade,
            EffectKind::Wave
        ],
        "a drag moves the row to where it is dropped"
    );
    model.invoke_move_layer_to(2, 0);
    assert_eq!(c.draft().layers[0].effect.kind(), EffectKind::Fade);
    c.pump();
    model.invoke_revert_profile();
    c.pump();
}

#[test]
fn hide_move_and_delete() {
    let c = Ctx::on(Screen::Layers);
    let (_window, model) = (&c.window, c.model());
    // Layer list: hide, move, delete.
    model.invoke_toggle_layer(1);
    model.invoke_move_layer(1, true);
    let d = c.draft();
    assert_eq!(kinds(&d), [EffectKind::Wave, EffectKind::Paint]);
    assert!(!d.layers[0].enabled, "the hidden layer moved with its flag");
    model.invoke_delete_layer(1);
    assert_eq!(c.draft().layers.len(), 1);
    c.pump();
    model.invoke_revert_profile();
    c.pump();
}
