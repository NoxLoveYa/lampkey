//! Layer presets: the inspector's Preset menu (`docs/LIGHTING.md` §3.8, §4).
//!
//! STUB (Step 0, the Slint contract). The lists stay empty (`layer-presets`, `other-color-presets`,
//! `layer-preset-current` = -1) and every callback does nothing, so the UI shows "Custom" and an empty menu.
//! Dev A replaces the bodies below (steps A3 to A5); the Slint side needs nothing else from Rust.

use slint::ComponentHandle;

use super::App;
use crate::PresetsModel;

impl App {
    /// Fills the layer-preset lists and answers the menu's callbacks. Called once, after `presets_init`.
    pub(crate) fn layer_presets_init(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let m = window.global::<PresetsModel>();
        // A3: fill `layer_presets`, `other_color_presets` and `layer_preset_current`, and refresh them on layer
        // select, edit and store change.
        m.set_layer_preset_current(-1);
        // A4: apply a preset (§4.2) or only its colours, with the undo toast.
        m.on_apply_layer_preset(|_key| {});
        m.on_apply_layer_colors(|_key| {});
        // A5: rename (an error text or "") and delete with the undo toast.
        m.on_rename_preset(|_key, _name| "".into());
        m.on_delete_preset(|_key| {});
    }
}
