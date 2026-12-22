//! The effect picker.

use crate::support::{
    click, ctrl,
    daemon::{Ctx, kinds},
    error, press_text, settle, shot, shot_both, ux_both, ux_small,
};
use gui::{LayerKind, Screen, Tool};
use led_core::{EffectKind, EffectSpec, Profile};
use slint::{Model as _, SharedString};

#[test]
fn adding_a_layer() {
    let c = Ctx::on(Screen::Picker);
    let (window, model) = (&c.window, c.model());
    // ---- Add layer ----
    model.set_tool(Tool::Brush);
    assert!(!model.get_gallery_shown());
    model.set_gallery_open(true);
    settle();
    assert!(model.get_gallery_shown(), "Add layer swaps in the gallery");
    shot_both("add-layer", window);
    ux_both("add-layer", window);
    ux_small("add-layer");
    // Only a tile with something to play is hot; a plain color keeps its still and costs no timer.
    model.invoke_gallery_hover(0, true);
    assert_eq!(
        model.get_gallery_hot(),
        -1,
        "Static color has nothing to play"
    );
    model.invoke_gallery_hover(3, true);
    assert_eq!(model.get_gallery_hot(), 3, "Wave plays while hovered");
    model.invoke_gallery_hover(3, false);
    assert_eq!(
        model.get_gallery_hot(),
        -1,
        "and stops when the pointer leaves"
    );
    model.invoke_add_layer(LayerKind::Ripple);
    settle();
    shot("ux-layer-added");
    assert!(
        !model.get_gallery_open() && !model.get_gallery_shown(),
        "a pick closes the gallery"
    );
    assert!(model.get_insp_reactive());
    assert!(model.get_react_hint());
    assert_eq!(model.get_layers().row_count(), 3);
    assert_eq!(
        model.get_layers().row_data(0).unwrap().kind,
        LayerKind::Ripple
    );
    let log = c.pump();
    assert_eq!(
        kinds(Ctx::previews(&log)[0]),
        [EffectKind::Ripple, EffectKind::Paint, EffectKind::Wave]
    );
    let ripple_color = |p: &Profile| match &p.layers[0].effect {
        EffectSpec::Ripple { colors, .. } => colors[0],
        other => panic!("{other:?}"),
    };
    let first = ripple_color(&c.draft());
    model.set_hue(280.0);
    model.invoke_color_edited();
    c.pump();
    assert_ne!(
        ripple_color(&c.draft()),
        first,
        "the picker is the Ripple's color"
    );
    shot_both("inspector-ripple", window);

    // The layer limit is explained, not silent.
    for _ in 0..13 {
        model.invoke_add_layer(LayerKind::StaticColor);
    }
    assert_eq!(model.get_layers().row_count(), 16);
    assert!(!model.get_can_add_layer());
    model.invoke_add_layer(LayerKind::Wave);
    assert!(error(window).contains("16 layers"), "{}", error(window));
    model.invoke_revert_profile();
    c.pump();
    assert!(
        error(window).is_empty(),
        "the next action that works clears the error"
    );
}

#[test]
fn no_layers_and_the_shortcut() {
    let c = Ctx::on(Screen::Picker);
    let (window, model) = (&c.window, c.model());
    // Down to no layers: the gallery is the side panel, with no way back.
    for _ in 0..model.get_layers().row_count() {
        model.invoke_delete_layer(0);
    }
    settle();
    assert!(!model.get_has_layer() && model.get_layers().row_count() == 0);
    assert!(
        model.get_gallery_shown(),
        "no layers: the gallery is the empty state"
    );
    shot("ux-empty-profile");
    model.invoke_add_layer(LayerKind::StaticColor);
    settle();
    assert!(!model.get_gallery_shown() && model.get_has_layer());
    model.invoke_revert_profile();
    c.pump();

    // Shortcuts: Ctrl+L opens the gallery, Esc closes it.
    click(window, (380.0, 390.0));
    ctrl(window, "l");
    assert!(model.get_gallery_open(), "Ctrl+L adds a layer");
    press_text(window, &SharedString::from(slint::platform::Key::Escape));
    settle();
    assert!(!model.get_gallery_open(), "Esc closes the gallery");
}
