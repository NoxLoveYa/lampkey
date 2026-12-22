//! Keys: which keys a layer lights, and the tools that choose and paint them. The painting itself is in `paint`.

use slint::ComponentHandle;

use super::{
    App,
    area::{Area, on},
    stage::StageView,
};
use crate::{MainWindow, Model, Screen};

/// The area `keys`: `ui/keys`.
pub(crate) struct Keys;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct KeysState {}

impl Area for Keys {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_canvas_down, |a, x, y, shift, ctrl| a
            .canvas_down((x, y), shift || ctrl));
        on!(app, model, on_canvas_move, |a, x, y, pressed| a
            .canvas_move((x, y), pressed));
        on!(app, model, on_canvas_up, |a, x, y| a.canvas_up((x, y)));
        on!(app, model, on_canvas_leave, |a| a.canvas_leave());
        on!(app, model, on_canvas_arrow, |a, dir| a.canvas_arrow(dir));
        on!(app, model, on_canvas_activate, |a| a.canvas_activate());
        on!(app, model, on_fill_all, |a| a.fill_all());
        on!(app, model, on_clear_paint, |a| a.clear_paint());
        on!(app, model, on_arm_pick, |a| a.arm_pick());
        on!(app, model, on_cancel_pick, |a| a.cancel_pick());
        on!(app, model, on_paint_keys, |a| a.show_paint_layer());
        on!(app, model, on_clear_selection, |a| a.clear_selection());
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Customise)
    }

    fn stage(&self, _: &App, _: Screen) -> StageView {
        StageView::live()
    }
}
