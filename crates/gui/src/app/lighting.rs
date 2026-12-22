//! Lighting: the look on the keyboard, its state (applied, saved) and the strip of looks and presets.

use slint::ComponentHandle;

use super::{
    App,
    area::{Area, on},
    stage::StageView,
};
use crate::{MainWindow, Model, Screen};

/// The area `lighting`: `ui/lighting`.
pub(crate) struct Lighting;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct LightingState {}

impl Area for Lighting {
    fn wire(&self, app: &App, window: &MainWindow) {
        let model = window.global::<Model<'_>>();
        on!(app, model, on_set_apply_live, |a, on| a.set_apply_live(on));
        on!(app, model, on_save_profile, |a| a.save_profile());
        on!(app, model, on_revert_profile, |a| a.revert_profile());
        on!(app, model, on_pick_profile, |a, id| a.pick_profile(&id));
        on!(app, model, on_manage_profiles, |a| a.manage_profiles());
        on!(app, model, on_toggle_preview, |a| a.toggle_preview());
    }

    fn closed(&self, app: &App, _: Screen) {
        app.cancel_pick();
    }

    fn stage(&self, _: &App, _: Screen) -> StageView {
        StageView::live()
    }
}
