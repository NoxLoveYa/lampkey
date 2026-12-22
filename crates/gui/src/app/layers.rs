//! Layers: the list of layers of the look.

use led_core::EffectKind;
use slint::ComponentHandle;

use super::{
    App,
    area::{Area, on},
    stage::StageView,
};
use crate::{LayerKind, MainWindow, Model, Screen, stack};

/// The area `layers`: `ui/layers`.
pub(crate) struct Layers;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct LayersState {}

impl Area for Layers {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_select_layer, |a, i| a
            .select_layer(i as usize));
        on!(app, model, on_toggle_layer, |a, i| a
            .toggle_layer(i as usize));
        on!(app, model, on_move_layer, |a, i, up| a
            .move_layer(i as usize, up));
        on!(app, model, on_delete_layer, |a, i| a
            .delete_layer(i as usize));
        on!(app, model, on_move_layer_to, |a, from, to| a
            .move_layer_to(from as usize, to as usize));
        on!(app, model, on_rename_layer, |a, i, name| a
            .rename_layer(i as usize, &name));
        model.on_drop_index(|from, dy, pitch, len| {
            stack::drop_index(from.max(0) as usize, dy, pitch, len.max(0) as usize) as i32
        });
        model.on_row_shift(|row, from, target| {
            stack::make_room(
                row.max(0) as usize,
                from.max(0) as usize,
                target.max(0) as usize,
            )
        });
        app.layer_presets_init();
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Customise)
    }

    fn stage(&self, _: &App, _: Screen) -> StageView {
        StageView::live()
    }
}

pub fn layer_kind(kind: EffectKind) -> LayerKind {
    match kind {
        EffectKind::Static => LayerKind::StaticColor,
        EffectKind::Paint => LayerKind::Paint,
        EffectKind::Breathing => LayerKind::Breathing,
        EffectKind::Wave => LayerKind::Wave,
        EffectKind::Spectrum => LayerKind::Spectrum,
        EffectKind::Ripple => LayerKind::Ripple,
        EffectKind::Fade => LayerKind::Fade,
        EffectKind::Scene(_) => LayerKind::Scene,
    }
}

impl App {
    /// Moves the keyboard focus to row `i` of the layer list, once the list holds it.
    pub(crate) fn focus_layer_row(&self, i: usize) {
        self.with_model(|m| {
            m.set_focus_row(i as i32);
            m.set_focus_row_tick(m.get_focus_row_tick() + 1);
        });
    }

    pub(crate) fn select_layer(&self, i: usize) {
        let Some(before) = self.with_draft(|d| {
            let before = d.selected();
            d.select(i);
            before
        }) else {
            return;
        };
        if before != Some(i) {
            self.state.borrow_mut().paint.color_index = 0;
        }
        self.pull_picker_from_layer();
        self.draft_changed(true);
    }

    pub(crate) fn toggle_layer(&self, i: usize) {
        if self
            .with_draft(|d| d.edit_layer(i, |l| l.enabled = !l.enabled))
            .unwrap_or(false)
        {
            self.edited(true);
        }
    }

    pub(crate) fn move_layer(&self, i: usize, up: bool) {
        if self.with_draft(|d| d.move_layer(i, up)).unwrap_or(false) {
            self.edited(true);
        }
    }

    /// Drag and drop: layer `from` goes to row `to`.
    pub(crate) fn move_layer_to(&self, from: usize, to: usize) {
        if self.with_draft(|d| d.move_to(from, to)).unwrap_or(false) {
            self.edited(true);
        }
    }

    pub(crate) fn rename_layer(&self, i: usize, name: &str) {
        if self
            .with_draft(|d| d.rename_layer(i, name))
            .unwrap_or(false)
        {
            self.edited(true);
        }
    }

    /// Removes layer `i` (down to none: the gallery is then the side panel). The focus goes to the row that took
    /// its place.
    pub(crate) fn delete_layer(&self, i: usize) {
        if self.with_draft(|d| d.remove_layer(i)).unwrap_or(false) {
            self.state.borrow_mut().paint.color_index = 0;
            self.pull_picker_from_layer();
            self.edited(true);
            if let Some(next) = self.with_draft(|d| d.selected()).flatten() {
                self.focus_layer_row(next);
            }
        }
    }
}
