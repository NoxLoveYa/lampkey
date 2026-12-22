//! The effect picker: every effect with its picture, and what choosing one does to the layer.

use led_core::{EffectKind, Layout};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    App,
    anim::with_layout,
    area::{Area, on},
    layers::layer_kind,
    stage::StageView,
};
use crate::{AddOption, LayerKind, MainWindow, Model, Screen, stack, thumbs};

/// The area `picker`: `ui/picker`.
pub(crate) struct Picker;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct PickerState {
    /// The add-layer tile under the pointer or the keyboard.
    pub hovered_tile: Option<usize>,
}

impl Area for Picker {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_add_layer, |a, kind| a.add_layer(kind));
        on!(app, model, on_gallery_hover, |a, i, over| a
            .gallery_hover(i, over));
        on!(app, model, on_gallery_changed, |a| a.gallery_changed());
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Customise)
    }

    fn stage(&self, _: &App, _: Screen) -> StageView {
        StageView::live()
    }

    fn layout_changed(&self, app: &App) {
        app.sync_add_options();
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

    /// The gallery's pointer or keyboard moved to a tile (`over`) or left it.
    pub(crate) fn gallery_hover(&self, index: i32, over: bool) {
        let index = index.max(0) as usize;
        {
            let mut s = self.state.borrow_mut();
            if over {
                s.effects.hovered_tile = Some(index);
            } else if s.effects.hovered_tile == Some(index) {
                s.effects.hovered_tile = None;
            }
        }
        self.update_anim();
    }

    /// Adds a layer of `kind` where `stack::insert_index` puts it; the gallery closes and its row takes the focus.
    pub(crate) fn add_layer(&self, kind: LayerKind) {
        let Some(kind) = effect_kind(kind) else {
            return;
        };
        if self.with_draft(|d| d.add_layer(kind)).unwrap_or(false) {
            self.with_model(|m| m.set_gallery_open(false));
            self.state.borrow_mut().paint.color_index = 0;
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
