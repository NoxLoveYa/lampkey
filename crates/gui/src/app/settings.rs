//! Settings: the daemon's `Settings` plus start-on-login (the OS's) and the theme, which applies at once.

use led_core::{
    Rgb, Settings,
    ipc::Request,
    settings::{FPS_CHOICES, LogLevel, OnExit, Theme},
};
use slint::{ComponentHandle, Model as _, ModelRc, TimerMode, VecModel};

use super::{
    App, SETTINGS_TICK, Tag,
    area::{Area, on},
    stage::to_color,
};
use crate::{LicenceLine, MainWindow, MenuRow, Screen, SettingsUi, Tokens, layer_view};

mod licences;

/// The area `settings`: `ui/settings`, with About and Licences.
pub(crate) struct SettingsArea;

impl Area for SettingsArea {
    fn wire(&self, app: &App, window: &MainWindow) {
        let ui = window.global::<SettingsUi<'_>>();
        on!(app, ui, on_theme_picked, |a, i| a.theme_picked(i as usize));
        on!(app, ui, on_login_toggled, |a, on| a.login_toggled(on));
        on!(app, ui, on_exit_picked, |a, i| a.exit_picked(i as usize));
        on!(app, ui, on_brightness_edited, |a, v| a.brightness_edited(v));
        on!(app, ui, on_fps_picked, |a, i| a.fps_picked(i as usize));
        on!(app, ui, on_rest_toggled, |a, on| a.rest_toggled(on));
        on!(app, ui, on_caps_light_toggled, |a, on| a
            .caps_light_toggled(on));
        on!(app, ui, on_caps_colour_edited, |a, c| a
            .caps_colour_edited(c));
        on!(app, ui, on_updates_toggled, |a, on| a.updates_toggled(on));
        on!(app, ui, on_log_picked, |a, i| a.log_picked(i as usize));
        on!(app, ui, on_open_data_folder, |a| a.open_data_folder());
        on!(app, ui, on_reset, |a| a.reset_settings());
        ui.on_licence_text(|| licences::NOTICES.into());
    }

    fn parent(&self, _: &App, screen: Screen) -> Option<Screen> {
        match screen {
            Screen::About => Some(Screen::Settings),
            Screen::Licences => Some(Screen::About),
            _ => None,
        }
    }

    fn opened(&self, app: &App, _: Screen) {
        if app.state.borrow().screen == Screen::Licences {
            app.fill_licences();
        }
    }

    fn settings_changed(&self, app: &App) {
        app.sync_settings_ui();
    }
}

const THEMES: [Theme; 2] = [Theme::Dark, Theme::Light];
const EXITS: [OnExit; 2] = [OnExit::Restore, OnExit::Keep];
const LOG_LEVELS: [LogLevel; 4] = [
    LogLevel::Error,
    LogLevel::Warn,
    LogLevel::Info,
    LogLevel::Debug,
];
const LOG_NAMES: [&str; 4] = ["Errors only", "Warnings", "Info", "Debug"];

/// Position of `value` in the choices of a control; the first when it is not listed.
fn index_of<T: PartialEq>(options: &[T], value: &T) -> i32 {
    options.iter().position(|o| o == value).unwrap_or(0) as i32
}

fn pick<T: Copy>(options: &[T], i: usize) -> Option<T> {
    options.get(i).copied()
}

fn log_rows(chosen: usize) -> Vec<MenuRow> {
    let row = |(i, name): (usize, &&str)| MenuRow {
        text: (*name).into(),
        checked: i == chosen,
        ..MenuRow::default()
    };
    LOG_NAMES.iter().enumerate().map(row).collect()
}

impl App {
    /// Writes the settings into the Settings screen.
    pub(crate) fn sync_settings_ui(&self) {
        let settings = self.state.borrow().settings.clone();
        let login = self.host.autostart();
        let folder = self
            .host
            .data_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let log = index_of(&LOG_LEVELS, &settings.log_level);
        self.with_settings(|ui| {
            ui.set_theme(index_of(&THEMES, &settings.theme));
            ui.set_login_available(login.is_some());
            ui.set_login(login.unwrap_or(false));
            ui.set_exit(index_of(&EXITS, &settings.on_exit));
            ui.set_brightness(settings.brightness);
            ui.set_brightness_text(layer_view::percent(settings.brightness).into());
            ui.set_fps(index_of(&FPS_CHOICES, &settings.fps_cap));
            ui.set_rest(settings.pause_when_locked);
            ui.set_caps_light(settings.caps_light);
            ui.set_caps_colour(to_color(settings.caps_color));
            ui.set_updates(settings.check_sdk_updates);
            ui.set_log(LOG_NAMES[log as usize].into());
            ui.set_logs(ModelRc::new(VecModel::from(log_rows(log as usize))));
            ui.set_data_folder(folder.as_str().into());
        });
        if let Some(window) = self.window.upgrade() {
            window
                .global::<Tokens<'_>>()
                .set_dark(settings.theme == Theme::Dark);
        }
    }

    /// The text comes with the first visit: it is long and few read it.
    fn fill_licences(&self) {
        self.with_settings(|ui| {
            if ui.get_licence_lines().row_count() > 0 {
                return;
            }
            let lines = licences::lines(&ui.invoke_licence_text())
                .into_iter()
                .map(|line| LicenceLine {
                    text: line.text.into(),
                    heading: line.heading,
                });
            ui.set_licence_lines(ModelRc::new(lines.collect::<VecModel<_>>()));
        });
    }

    fn with_settings(&self, f: impl FnOnce(&SettingsUi<'_>)) {
        if let Some(window) = self.window.upgrade() {
            f(&window.global::<SettingsUi<'_>>());
        }
    }

    pub(crate) fn settings_loaded(&self, settings: Settings) {
        self.state.borrow_mut().settings = settings;
        self.settings_changed();
        self.redraw_preset_preview_for_theme();
    }

    /// The Presets screen draws its preview for the theme (unlit keys); another theme draws it again.
    fn redraw_preset_preview_for_theme(&self) {
        if self.state.borrow().screen.shows_presets() {
            self.sync_presets_ui();
        }
    }

    /// Tells the areas that the settings are others.
    pub(super) fn settings_changed(&self) {
        self.tell(|area| area.settings_changed(self));
    }

    fn send_settings(&self) {
        let settings = self.state.borrow().settings.clone();
        self.send(Request::SetSettings(settings), Tag::SetSettings);
    }

    /// The brightness that still waits for its slider to rest is sent now.
    pub(super) fn flush_settings(&self) {
        if self.settings_timer.running() {
            self.settings_timer.stop();
            self.send_settings();
        }
    }

    /// Applies `edit` to the settings, shows them and sends them: a control shows only what it is told.
    fn change_setting(&self, edit: impl FnOnce(&mut Settings)) {
        edit(&mut self.state.borrow_mut().settings);
        self.sync_settings_ui();
        self.send_settings();
    }

    fn exit_picked(&self, i: usize) {
        if let Some(v) = pick(&EXITS, i) {
            self.change_setting(|s| s.on_exit = v);
        }
    }

    /// The slider sends its value once it has rested a moment, not on every pixel.
    fn brightness_edited(&self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.state.borrow_mut().settings.brightness = v;
        self.with_settings(|ui| ui.set_brightness_text(layer_view::percent(v).into()));
        self.send_settings_soon();
    }

    /// Like the slider: a colour is dragged.
    fn caps_colour_edited(&self, c: slint::Color) {
        self.state.borrow_mut().settings.caps_color = Rgb::new(c.red(), c.green(), c.blue());
        self.with_settings(|ui| ui.set_caps_colour(c));
        self.send_settings_soon();
    }

    fn send_settings_soon(&self) {
        let weak = self.me.clone();
        self.settings_timer
            .start(TimerMode::SingleShot, SETTINGS_TICK, move || {
                if let Some(app) = weak.upgrade() {
                    app.send_settings();
                }
            });
    }

    fn fps_picked(&self, i: usize) {
        if let Some(v) = pick(&FPS_CHOICES, i) {
            self.change_setting(|s| s.fps_cap = v);
        }
    }

    fn rest_toggled(&self, on: bool) {
        self.change_setting(|s| s.pause_when_locked = on);
    }

    fn caps_light_toggled(&self, on: bool) {
        self.change_setting(|s| s.caps_light = on);
    }

    fn updates_toggled(&self, on: bool) {
        self.change_setting(|s| s.check_sdk_updates = on);
    }

    fn log_picked(&self, i: usize) {
        if let Some(v) = pick(&LOG_LEVELS, i) {
            self.change_setting(|s| s.log_level = v);
        }
    }

    fn theme_picked(&self, i: usize) {
        if let Some(v) = pick(&THEMES, i) {
            self.change_setting(|s| s.theme = v);
            self.redraw_preset_preview_for_theme();
        }
    }

    fn login_toggled(&self, on: bool) {
        if let Err(e) = self.host.set_autostart(on) {
            self.show_error(&format!("Couldn't change start on login: {e}"));
        }
        // Shows what the OS says now, also after a failure.
        self.settings_changed();
    }

    fn open_data_folder(&self) {
        let Some(dir) = self.host.data_dir() else {
            return;
        };
        if let Err(e) = self.host.open_folder(&dir) {
            self.show_error(&format!("Couldn't open the folder: {e}"));
        }
    }

    fn reset_settings(&self) {
        self.settings_timer.stop();
        self.state.borrow_mut().settings = Settings::default();
        self.settings_changed();
        self.redraw_preset_preview_for_theme();
        self.send_settings();
        self.toast("Settings are back to the start");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_and_values_map_both_ways() {
        for (i, fps) in FPS_CHOICES.iter().enumerate() {
            assert_eq!(index_of(&FPS_CHOICES, fps), i as i32);
            assert_eq!(pick(&FPS_CHOICES, i), Some(*fps));
        }
        assert_eq!(index_of(&LOG_LEVELS, &LogLevel::Debug), 3);
        assert_eq!(index_of(&EXITS, &OnExit::Keep), 1);
        assert_eq!(pick(&EXITS, 2), None);
        let checked: Vec<bool> = log_rows(3).iter().map(|r| r.checked).collect();
        assert_eq!(checked, [false, false, false, true]);
        // The defaults must land on the entries the screen starts with.
        let d = Settings::default();
        assert_eq!(index_of(&FPS_CHOICES, &d.fps_cap), 1);
        assert_eq!(index_of(&LOG_LEVELS, &d.log_level), 2);
    }
}
