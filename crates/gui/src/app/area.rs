//! The areas of the window: each has a folder in `ui/`, a file in this folder, and one type here that answers what the
//! shell asks. A screen part fills in the hooks it needs in its own file.

use led_core::ipc::Response;

use super::{
    App, customise, devices, effects, keys, layers, lighting, looks, mapping, presets, settings,
    share,
    stage::{StageInput, StageView},
};
use crate::{MainWindow, Screen};

/// What the shell asks an area. Every hook has a default that does nothing.
#[allow(unused_variables, reason = "the names document the hooks")]
pub(crate) trait Area: Sync {
    /// Once, at the start: give the global of the area its models and answer its callbacks ([`on`]).
    fn wire(&self, app: &App, window: &MainWindow) {}

    /// A screen of the area is on show; `from` was before it.
    fn opened(&self, app: &App, from: Screen) {}

    /// A screen of the area was left for `to`, which can be of the same area.
    fn closed(&self, app: &App, to: Screen) {}

    /// Esc that no control used. `true`: something of the area closed (a colour, a search), the screen stays.
    fn escape(&self, app: &App) -> bool {
        false
    }

    /// The back button of the head. `true`: it left something inside the screen (a task), the screen stays.
    fn back(&self, app: &App) -> bool {
        self.escape(app)
    }

    /// Where the back button and Esc lead. `None`: the screen is a place of its own.
    fn parent(&self, app: &App, screen: Screen) -> Option<Screen> {
        None
    }

    /// What the stage of `screen` shows. [`App::refresh_stage`] asks again.
    fn stage(&self, app: &App, screen: Screen) -> StageView {
        StageView::default()
    }

    /// The pointer or the keyboard on an interactive stage.
    fn stage_input(&self, app: &App, input: StageInput) {}

    /// The draft, or which layer of it is selected, changed. `sliders` is false while a slider is dragged: do not
    /// write its value back under the pointer.
    fn draft_changed(&self, app: &App, sliders: bool) {}

    /// The list of looks, the one in use or its name changed.
    fn profiles_changed(&self, app: &App) {}

    /// The keyboard in use has another layout, or there is none now.
    fn layout_changed(&self, app: &App) {}

    /// The list of keyboards or the state of one changed.
    fn devices_changed(&self, app: &App) {}

    /// The settings changed.
    fn settings_changed(&self, app: &App) {}

    /// The daemon answered a request sent with `Tag::Ask(screen, id)`, or refused it with these words.
    fn replied(&self, app: &App, id: u64, answer: Result<Response, String>) {}
}

/// Every area, in the order it hears of a change.
pub(crate) const ALL: [&dyn Area; 12] = [
    &lighting::Lighting,
    &customise::Customise,
    &keys::Keys,
    &layers::Layers,
    &effects::Picker,
    &looks::Looks,
    &presets::Presets,
    &presets::PresetPage,
    &mapping::Match,
    &share::Share,
    &devices::Keyboard,
    &settings::SettingsArea,
];

/// The area a screen belongs to.
pub(crate) fn of(screen: Screen) -> &'static dyn Area {
    match screen {
        Screen::Lighting => &lighting::Lighting,
        Screen::Customise => &customise::Customise,
        Screen::Keys => &keys::Keys,
        Screen::Layers => &layers::Layers,
        Screen::Picker => &effects::Picker,
        Screen::Looks => &looks::Looks,
        Screen::Presets => &presets::Presets,
        Screen::Preset => &presets::PresetPage,
        Screen::Match => &mapping::Match,
        Screen::Share => &share::Share,
        Screen::Keyboard => &devices::Keyboard,
        Screen::Settings | Screen::About | Screen::Licences => &settings::SettingsArea,
    }
}

/// Answers one callback of a Slint global: `on!(app, global, on_picked, |a, i| a.picked(i));`. `a` is the `App`.
macro_rules! on {
    ($app:expr, $global:expr, $register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
        let weak = $app.me.clone();
        $global.$register(move |$($arg),*| {
            if let Some($a) = weak.upgrade() {
                $body
            }
        });
    }};
}
pub(crate) use on;

impl App {
    /// Tells every area. A card whose menu is open can be gone after that.
    pub(crate) fn tell(&self, news: impl Fn(&'static dyn Area)) {
        ALL.iter().for_each(|&area| news(area));
        self.check_card_menu();
    }
}
