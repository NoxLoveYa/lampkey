//! Layers: the list of layers and the gallery that adds one.

use led_core::{EffectKind, Layout};
use slint::{ModelRc, VecModel};

use super::{App, anim::with_layout};
use crate::{AddOption, LayerKind, stack, thumbs};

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

/// `None` for a scene: the row kind does not say which, and the gallery offers none.
fn effect_kind(kind: LayerKind) -> Option<EffectKind> {
    Some(match kind {
        LayerKind::StaticColor => EffectKind::Static,
        LayerKind::Paint => EffectKind::Paint,
        LayerKind::Breathing => EffectKind::Breathing,
        LayerKind::Wave => EffectKind::Wave,
        LayerKind::Spectrum => EffectKind::Spectrum,
        LayerKind::Ripple => EffectKind::Ripple,
        LayerKind::Fade => EffectKind::Fade,
        LayerKind::Scene => return None,
    })
}

/// One line under the name of a gallery tile.
fn describe(kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::Static => "One solid color",
        EffectKind::Paint => "Paint by hand",
        EffectKind::Breathing => "Fades in and out",
        EffectKind::Wave => "Colors roll by",
        EffectKind::Spectrum => "Cycles all hues",
        EffectKind::Ripple => "Rings on presses",
        EffectKind::Fade => "Glow, then fade",
        EffectKind::Scene(scene) => scene.description(),
    }
}

/// The gallery heading a tile sits under: 0 Color, 1 Animated, 2 Reacts to typing.
fn group(kind: EffectKind) -> i32 {
    match kind {
        EffectKind::Static | EffectKind::Paint => 0,
        EffectKind::Breathing | EffectKind::Wave | EffectKind::Spectrum => 1,
        EffectKind::Ripple | EffectKind::Fade => 2,
        EffectKind::Scene(scene) => 1 + i32::from(scene.needs_input()),
    }
}

/// The add-layer gallery: every effect, in its group, with its picture on `layout`.
pub fn add_options(layout: &Layout, size: (u32, u32)) -> Vec<AddOption> {
    EffectKind::ALL
        .iter()
        .map(|&kind| {
            let colors = thumbs::still(layout, &[thumbs::demo_layer(kind)]);
            AddOption {
                kind: layer_kind(kind),
                label: kind.label().into(),
                desc: describe(kind).into(),
                group: group(kind),
                thumb: thumbs::draw(layout, &colors, size.0, size.1),
            }
        })
        .collect()
}

impl App {
    /// Rebuilds the gallery's pictures for the selected keyboard's layout (or the sample keyboard).
    pub(crate) fn sync_add_options(&self) {
        let size = self.tile_size();
        let options = {
            let s = self.state.borrow();
            with_layout(s.layout.as_ref(), |l| add_options(l, size))
        };
        self.with_model(|m| m.set_add_options(ModelRc::new(VecModel::from(options))));
        self.sync_presets_ui();
    }

    /// `Model.gallery-open` flipped: the gallery shows, or the layers do.
    pub(crate) fn gallery_changed(&self) {
        let layers = self
            .state
            .borrow()
            .draft
            .as_ref()
            .map(|d| d.profile().layers.len());
        self.with_model(|m| {
            m.set_gallery_shown(
                layers.is_some_and(|n| stack::gallery_shown(m.get_gallery_open(), n)),
            );
        });
        self.update_anim();
    }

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
            self.state.borrow_mut().color_index = 0;
        }
        self.pull_picker_from_layer();
        self.sync_draft_ui(true);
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
            self.state.borrow_mut().color_index = 0;
            self.pull_picker_from_layer();
            self.edited(true);
            if let Some(next) = self.with_draft(|d| d.selected()).flatten() {
                self.focus_layer_row(next);
            }
        }
    }

    /// Adds a layer of `kind` where `stack::insert_index` puts it; the gallery closes and its row takes the focus.
    pub(crate) fn add_layer(&self, kind: LayerKind) {
        let Some(kind) = effect_kind(kind) else {
            return;
        };
        if self.with_draft(|d| d.add_layer(kind)).unwrap_or(false) {
            self.with_model(|m| m.set_gallery_open(false));
            self.state.borrow_mut().color_index = 0;
            self.pull_picker_from_layer();
            self.edited(true);
            if let Some(at) = self.with_draft(|d| d.selected()).flatten() {
                self.focus_layer_row(at);
            }
        } else {
            self.show_error("A profile has at most 16 layers. Remove one to add another.");
        }
    }
}
