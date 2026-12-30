//! The keyboards: the list the daemon keeps, the one in use, the button in the bar, and the pages of the keyboard
//! screen. What the setup says is in `devices/setup.rs`, its tasks are in `check.rs`, `switches.rs` and `calibrate.rs`.

use std::time::Duration;

use led_core::{
    BoardProfile, DeviceId, ProfileTrait,
    device::{DeviceEntry, DeviceStatus},
    ipc::Request,
};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};

use super::{
    App, Tag,
    area::{Area, on},
    stage::{StageInput, StageView},
};
use crate::{
    Icons, KeyboardPage, KeyboardSpot, KeyboardTrait, KeyboardUi, LedIcons, MainWindow, MenuRow,
    Screen, devices,
};

mod setup;

/// How long another profile is told, like a message without a button.
const PROFILE_TOLD: Duration = Duration::from_secs(5);

/// The area `keyboard`: `ui/keyboard`, with the button in the bar.
pub(crate) struct Keyboard;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct KeyboardState {
    pub page: KeyboardPage,
    /// The keyboard of the setup, when it is not the one in use: one that cannot be lit.
    pub shown: Option<DeviceId>,
    /// Ends what is told of another profile.
    profile_timer: Timer,
}

fn dimmed_text(left: u8) -> String {
    format!(
        "The keyboard's profile leaves {left}% of the light. Raise its brightness in Wootility."
    )
}

impl Area for Keyboard {
    fn wire(&self, app: &App, window: &MainWindow) {
        let ui = window.global::<KeyboardUi<'_>>();
        on!(app, ui, on_button_picked, |a, i| a
            .keyboard_picked(i as usize));
        on!(app, ui, on_leave, |a| a.leave_task());
        on!(app, ui, on_dimmed_clicked, |a| a.tell_dimmed());
        app.wire_setup(&ui);
        app.wire_check(&ui);
        app.wire_switch_keys(&ui);
    }

    fn opened(&self, app: &App, _: Screen) {
        app.sync_setup();
    }

    /// Whatever leads away from the screen ends its task, so the keyboard gets its lighting back.
    fn closed(&self, app: &App, _: Screen) {
        app.set_page(KeyboardPage::Setup);
        app.end_tasks();
        app.state.borrow_mut().keyboard.shown = None;
        app.set_spot(KeyboardSpot::Check);
    }

    fn escape(&self, app: &App) -> bool {
        // Choosing keys in the calibration is a step of its own.
        if app.cal_choosing_done() {
            return true;
        }
        let in_task = app.page() != KeyboardPage::Setup;
        if in_task {
            app.leave_task();
        }
        in_task
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Lighting)
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        match app.page() {
            KeyboardPage::Setup => app.setup_stage(),
            KeyboardPage::Check => app.check_stage(),
            KeyboardPage::Keys => app.keys_stage(),
            KeyboardPage::Calibrate => app.cal_stage(),
        }
    }

    fn stage_input(&self, app: &App, input: StageInput) {
        match app.page() {
            KeyboardPage::Keys => app.keys_input(input),
            KeyboardPage::Calibrate => app.cal_input(input),
            KeyboardPage::Setup | KeyboardPage::Check => {}
        }
    }

    fn devices_changed(&self, app: &App) {
        app.sync_keyboard_button();
        app.sync_setup();
    }
}

impl App {
    pub(crate) fn entry(&self, id: &DeviceId) -> Option<DeviceEntry> {
        self.state
            .borrow()
            .devices
            .iter()
            .find(|d| &d.id == id)
            .cloned()
    }

    pub(crate) fn devices_listed(&self, list: Vec<DeviceEntry>) {
        self.state.borrow_mut().devices = list;
        self.devices_changed();
    }

    pub(crate) fn device_changed(&self, entry: DeviceEntry) {
        self.cal_device_changed(&entry);
        self.keys_device_changed(&entry);
        match entry.status {
            DeviceStatus::Disconnected | DeviceStatus::Error(_) => self.check_device_gone(
                &entry.id,
                "The keyboard was disconnected, so the layout check stopped.",
            ),
            DeviceStatus::SdkMissing => self.check_device_gone(
                &entry.id,
                "The keyboard's driver is gone, so the layout check stopped.",
            ),
            _ => {}
        }
        self.tell_profile(&entry);
        {
            let mut s = self.state.borrow_mut();
            match s.devices.iter_mut().find(|d| d.id == entry.id) {
                Some(slot) => *slot = entry,
                None => s.devices.push(entry),
            }
        }
        self.devices_changed();
    }

    /// Says so when the keyboard in use went to another of its own profiles.
    fn tell_profile(&self, entry: &DeviceEntry) {
        let before = self.selected_entry().filter(|d| d.id == entry.id);
        let before = before.and_then(|d| d.profile);
        if let (Some(before), Some(now)) = (before, &entry.profile)
            && before.id != now.id
        {
            self.show_profile(now);
        }
    }

    /// What the bulb in the bar says, where it stays longer than a tip.
    fn tell_dimmed(&self) {
        let entry = self.selected_entry();
        if let Some(left) = entry.and_then(|d| d.profile?.dimmed_to()) {
            // Not a failure, but with its mark: nothing was done.
            self.show_error(&dimmed_text(left));
        }
    }

    fn show_profile(&self, profile: &BoardProfile) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let icons = window.global::<LedIcons<'_>>();
        let traits = profile.traits().into_iter().map(|(which, text)| {
            let icon = match which {
                ProfileTrait::Depth => icons.get_depth(),
                ProfileTrait::RapidTrigger => icons.get_rapid(),
                ProfileTrait::Socd => icons.get_socd(),
                ProfileTrait::Analog => icons.get_gamepad(),
                ProfileTrait::Tachyon => icons.get_tachyon(),
                ProfileTrait::Light => icons.get_bulb(),
            };
            KeyboardTrait {
                icon,
                text: text.into(),
                marked: matches!(which, ProfileTrait::Tachyon | ProfileTrait::Light),
            }
        });
        let name = match profile.name.as_str() {
            "" => "Another profile",
            name => name,
        };
        let ui = window.global::<KeyboardUi<'_>>();
        ui.set_profile_name(name.into());
        ui.set_profile_traits(ModelRc::new(traits.collect::<VecModel<_>>()));
        ui.set_profile_said(format!("Profile changed: {}", profile.summary()).into());
        ui.set_profile_open(true);
        let weak = self.window.clone();
        let end = move || {
            if let Some(window) = weak.upgrade() {
                window.global::<KeyboardUi<'_>>().set_profile_open(false);
            }
        };
        let state = self.state.borrow();
        let timer = &state.keyboard.profile_timer;
        timer.start(TimerMode::SingleShot, PROFILE_TOLD, end);
    }

    pub(crate) fn device_removed(&self, id: &DeviceId) {
        self.cal_device_removed(id);
        self.keys_device_removed(id);
        self.check_device_gone(
            id,
            "The keyboard was disconnected, so the layout check stopped.",
        );
        self.state.borrow_mut().devices.retain(|d| &d.id != id);
        self.devices_changed();
    }

    /// The list changed: keep Lighting on a usable device, load its layout, redraw the rows.
    fn devices_changed(&self) {
        let selected = {
            let s = self.state.borrow();
            devices::default_selection(&s.devices, s.selected.as_ref())
        };
        let moved = selected != self.state.borrow().selected;
        if moved {
            self.switch_to(selected);
        }
        self.sync_device_rows();
        self.load_selected_layout();
        self.legends_changed();
    }

    /// Lighting moves to `id`: what belonged to the old keyboard goes.
    fn switch_to(&self, id: Option<DeviceId>) {
        let mut s = self.state.borrow_mut();
        s.selected = id;
        s.layout = None;
        s.frame = None;
        s.selection.clear();
        s.paint.stroke = None;
    }

    /// Asks for the layout in use of the selected device when Lighting doesn't hold it yet; shows the empty
    /// state when the device can't be drawn.
    fn load_selected_layout(&self) {
        let (entry, held) = {
            let s = self.state.borrow();
            let entry = s
                .selected
                .as_ref()
                .and_then(|id| s.devices.iter().find(|d| &d.id == id))
                .cloned();
            (entry, s.layout.as_ref().map(|l| l.id.clone()))
        };
        match entry {
            Some(entry) if devices::is_usable(&entry) => {
                let wanted = entry.layout.as_ref().map(|l| l.id.as_str());
                if held.as_deref() != wanted {
                    self.send(
                        Request::GetLayout {
                            device: entry.id.clone(),
                            layout_id: None,
                        },
                        Tag::Layout(entry.id),
                    );
                }
            }
            _ => {
                if held.is_some() || self.state.borrow().has_keyboard {
                    self.show_no_keyboard();
                }
            }
        }
    }

    pub(crate) fn sync_device_rows(&self) {
        self.tell(|area| area.devices_changed(self));
    }

    pub(super) fn selected_entry(&self) -> Option<DeviceEntry> {
        let selected = self.state.borrow().selected.clone()?;
        self.entry(&selected)
    }

    /// The rows of a menu of the keyboards, in the order of the list.
    fn keyboard_rows(&self, checked: Option<&DeviceId>) -> Vec<MenuRow> {
        let s = self.state.borrow();
        s.devices
            .iter()
            .map(|d| MenuRow {
                text: d.name.as_str().into(),
                sub: devices::status_text(&d.status).into(),
                checked: checked == Some(&d.id),
                ..MenuRow::default()
            })
            .collect()
    }

    /// The button in the bar: the keyboard in use or what is wrong with it, and its menu.
    fn sync_keyboard_button(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let icon = window.global::<Icons<'_>>().get_sliders();
        let selected = self.state.borrow().selected.clone();
        let mut rows = self.keyboard_rows(selected.as_ref());
        let s = self.state.borrow();
        for (row, d) in rows.iter_mut().zip(&s.devices) {
            // Nothing can be done for it until it is plugged in.
            row.disabled = d.status == DeviceStatus::Disconnected;
        }
        rows.push(MenuRow {
            text: "Keyboard setup".into(),
            sub: "Layout, switches and driver".into(),
            icon,
            gap: !rows.is_empty(),
            ..MenuRow::default()
        });
        let in_use = |d: &&DeviceEntry| selected.as_ref() == Some(&d.id);
        let shown = s.devices.iter().find(in_use).or(s.devices.first());
        let ui = window.global::<KeyboardUi<'_>>();
        let text = shown.map_or("No keyboard".into(), |d| {
            // The profile of the board, while it tells it.
            let profile = d.profile.as_ref().map(led_core::BoardProfile::title);
            match profile.filter(|name| !name.is_empty()) {
                Some(profile) => format!("{} \u{b7} {profile}", d.name),
                None => d.name.clone(),
            }
        });
        ui.set_button_text(text.into());
        let dimmed = shown.and_then(|d| d.profile.as_ref()?.dimmed_to());
        ui.set_dimmed(dimmed.map(dimmed_text).unwrap_or_default().into());
        ui.set_trouble(shown.is_none_or(|d| !devices::is_usable(d)));
        ui.set_button_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// The menu of the button in the bar: the keyboards, then the setup. One that cannot be lit yet opens its setup.
    fn keyboard_picked(&self, i: usize) {
        let entry = self.state.borrow().devices.get(i).cloned();
        match entry {
            Some(entry) if devices::is_usable(&entry) => self.show_keyboard(&entry),
            Some(entry) => {
                self.show_keyboard(&entry);
                self.go(Screen::Keyboard);
            }
            None => {
                self.leave_task();
                self.go(Screen::Keyboard);
            }
        }
    }

    /// The setup is about `entry` now, and so is Lighting when it can be lit.
    pub(super) fn show_keyboard(&self, entry: &DeviceEntry) {
        self.leave_task();
        let usable = devices::is_usable(entry);
        self.state.borrow_mut().keyboard.shown = (!usable).then(|| entry.id.clone());
        if usable {
            self.select_device(&entry.id);
        }
        self.sync_setup();
        self.refresh_stage();
    }

    // ---- The pages of the screen ----

    pub(super) fn page(&self) -> KeyboardPage {
        self.state.borrow().keyboard.page
    }

    pub(super) fn with_keyboard_ui(&self, f: impl FnOnce(&KeyboardUi<'_>)) {
        if let Some(window) = self.window.upgrade() {
            f(&window.global::<KeyboardUi<'_>>());
        }
    }

    /// The control of the setup that takes the focus when a task ends.
    pub(super) fn set_spot(&self, spot: KeyboardSpot) {
        self.with_keyboard_ui(|ui| ui.set_spot(spot));
    }

    /// Changes the page of the keyboard screen, on show or not.
    pub(super) fn set_page(&self, page: KeyboardPage) {
        if std::mem::replace(&mut self.state.borrow_mut().keyboard.page, page) == page {
            return;
        }
        self.with_keyboard_ui(|ui| {
            match page {
                KeyboardPage::Setup => {}
                KeyboardPage::Check => ui.set_spot(KeyboardSpot::Check),
                KeyboardPage::Keys => ui.set_spot(KeyboardSpot::Switches),
                KeyboardPage::Calibrate => ui.set_spot(KeyboardSpot::Calibrate),
            }
            ui.set_page(page);
        });
        self.refresh_stage();
    }

    /// Opens a task for `device`, from any screen.
    pub(super) fn open_task(&self, page: KeyboardPage, device: &DeviceId) {
        let other = self.state.borrow().selected.as_ref() != Some(device);
        self.state.borrow_mut().keyboard.shown = other.then(|| device.clone());
        self.sync_setup();
        self.set_page(page);
        self.go(Screen::Keyboard);
    }

    /// Ends the task on show; its page gives way to the setup.
    pub(super) fn leave_task(&self) {
        self.end_tasks();
        self.set_page(KeyboardPage::Setup);
    }

    /// Ends every task and what waits to become one. The daemon gives the keyboard its lighting back.
    fn end_tasks(&self) {
        self.close_check(true);
        self.close_switch_picker();
        self.close_switch_keys();
        self.cal_close();
    }

    /// The daemon has no rescan request: it watches the hardware itself, so "Try again" asks for the list it holds now.
    pub(crate) fn retry_devices(&self) {
        self.send(Request::ListDevices, Tag::ListDevices);
    }

    /// Lighting moves to this keyboard.
    pub(crate) fn select_device(&self, id: &DeviceId) {
        if self.state.borrow().selected.as_ref() == Some(id) || self.entry(id).is_none() {
            return;
        }
        self.switch_to(Some(id.clone()));
        self.sync_device_rows();
        self.load_selected_layout();
    }

    /// Sets the layout of `device`; `None` is Automatic. The new state comes back as a `DeviceChanged` event.
    pub(super) fn set_layout(&self, device: DeviceId, layout_id: Option<String>) {
        self.send(
            Request::SetLayoutOverride {
                device: device.clone(),
                layout_id,
            },
            Tag::SetOverride(device),
        );
    }
}
