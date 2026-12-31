//! The keyboards: the list the daemon keeps, the one in use, the button in the bar, and the pages of the keyboard
//! screen. What the setup says is in `devices/setup.rs`, its tasks are in `check.rs`, `switches.rs` and `calibrate.rs`.

use std::{rc::Rc, time::Duration};

use led_core::{
    BoardProfile, DeviceId,
    device::{DeviceEntry, DeviceStatus},
    ipc::Request,
};
use slint::{
    ComponentHandle, Model as _, ModelRc, Timer, TimerMode, VecModel,
    winit_030::winit::event::{TouchPhase, WindowEvent},
};

use super::{
    App, Tag,
    area::{Area, on},
    lighting::LIGHT_ON,
    stage::{StageInput, StageView},
};
use crate::{
    BulbNote, Icons, KeyboardPage, KeyboardSpot, KeyboardUi, LedIcons, MainWindow, MenuRow, Screen,
    devices,
};

mod setup;

/// How long a profile is told, like a message without a button.
const PROFILE_TOLD: Duration = Duration::from_secs(5);

/// The area `keyboard`: `ui/keyboard`, with the button in the bar.
pub(crate) struct Keyboard;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct KeyboardState {
    pub page: KeyboardPage,
    /// The keyboard of the setup, when it is not the one in use: one that cannot be lit.
    pub shown: Option<DeviceId>,
    /// Ends the message about a profile.
    pub(super) profile_timer: Timer,
    /// The number of the profile the bar was last filled for.
    bulb_of: Option<u32>,
    /// The rows of the menu of the button in the bar. One model for good: a menu on show keeps the rows that stay,
    /// and the keyboard's focus with them.
    rows: Rc<VecModel<MenuRow>>,
}

impl Area for Keyboard {
    fn wire(&self, app: &App, window: &MainWindow) {
        let ui = window.global::<KeyboardUi<'_>>();
        let rows = app.state.borrow().keyboard.rows.clone();
        ui.set_button_rows(ModelRc::from(rows));
        on!(app, ui, on_button_picked, |a, i| a
            .keyboard_picked(i as usize));
        on!(app, ui, on_leave, |a| a.leave_task());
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
        if !devices::is_usable(&entry) {
            self.board_gone(&entry.id);
        }
        {
            let mut s = self.state.borrow_mut();
            match s.devices.iter_mut().find(|d| d.id == entry.id) {
                Some(slot) => *slot = entry,
                None => s.devices.push(entry),
            }
        }
        self.devices_changed();
    }

    pub(crate) fn device_removed(&self, id: &DeviceId) {
        self.cal_device_removed(id);
        self.keys_device_removed(id);
        self.check_device_gone(
            id,
            "The keyboard was disconnected, so the layout check stopped.",
        );
        self.board_gone(id);
        self.state.borrow_mut().devices.retain(|d| &d.id != id);
        self.devices_changed();
    }

    /// The board went: what it told of its profile goes with it, and what it tells next is no news.
    fn board_gone(&self, id: &DeviceId) {
        if self.state.borrow().labels_of.as_ref() == Some(id) {
            self.forget_profile();
        }
    }

    /// Nothing is known of the profile of the keyboard on show any more.
    pub(super) fn forget_profile(&self) {
        {
            let mut s = self.state.borrow_mut();
            (s.profile, s.profile_seen) = (None, None);
        }
        self.end_profile_message();
        self.sync_keyboard_button();
    }

    /// The keyboard on the stage told which profile it is on, or that it cannot. The first one since it was shown is
    /// no news.
    pub(super) fn profile_arrived(&self, profile: Option<BoardProfile>) {
        let withdrawn = profile.is_none();
        let news = {
            let mut s = self.state.borrow_mut();
            if s.profile == profile {
                return;
            }
            let other = |p: &&BoardProfile| s.profile_seen.is_some_and(|seen| seen != p.id);
            let news = profile.as_ref().filter(other).is_some();
            if let Some(profile) = &profile {
                s.profile_seen = Some(profile.id);
            }
            s.profile = profile;
            news
        };
        self.sync_keyboard_button();
        if news {
            self.tell_profile();
        } else if withdrawn {
            self.end_profile_message();
        }
    }

    /// A press anywhere in the window closes the note of the bar's bulb; one on the bulb then holds it again. Slint
    /// tells no one of a press that nothing takes, so it is heard from the window itself, and nothing is taken from it.
    pub fn close_note_on_press(&self, event: &WindowEvent) {
        let touched = matches!(event, WindowEvent::Touch(t) if t.phase == TouchPhase::Started);
        let clicked = matches!(event, WindowEvent::MouseInput { state, .. } if state.is_pressed());
        if clicked || touched {
            self.with_keyboard_ui(|ui| ui.set_bulb_note(BulbNote::Closed));
        }
    }

    /// The profile of the keyboard of the bar's button, when that is the one on the stage.
    fn shown_profile(&self) -> Option<BoardProfile> {
        let s = self.state.borrow();
        let shown = s.selected.as_ref().or(s.devices.first().map(|d| &d.id));
        s.profile.clone().filter(|_| s.labels_of.as_ref() == shown)
    }

    /// The program of the maker of that keyboard, where its profiles are set, if there is one.
    fn shown_software(&self) -> Option<&'static str> {
        let s = self.state.borrow();
        let shown = s.selected.as_ref().or(s.devices.first().map(|d| &d.id));
        let entry = s.devices.iter().find(|d| Some(&d.id) == shown)?;
        brands::factory(&entry.provider)?.software()
    }

    /// Says what the keyboard's profile is and does, for a while. Not over a layout check, a calibration or a dialog.
    fn tell_profile(&self) {
        let busy = matches!(self.page(), KeyboardPage::Check | KeyboardPage::Calibrate)
            || self.state.borrow().shell.veiled;
        let (Some(window), Some(profile), false) =
            (self.window.upgrade(), self.shown_profile(), busy)
        else {
            return;
        };
        let ui = window.global::<KeyboardUi<'_>>();
        ui.set_profile_name(devices::profile_name(&profile).into());
        let facts = devices::profile_facts(&profile, self.shown_software());
        ui.set_profile_facts(facts.into());
        ui.set_profile_open(true);
        let weak = self.me.clone();
        let end = move || {
            if let Some(app) = weak.upgrade() {
                app.end_profile_message();
            }
        };
        let state = self.state.borrow();
        let timer = &state.keyboard.profile_timer;
        timer.start(TimerMode::SingleShot, PROFILE_TOLD, end);
    }

    pub(super) fn end_profile_message(&self) {
        self.state.borrow().keyboard.profile_timer.stop();
        self.with_keyboard_ui(|ui| ui.set_profile_open(false));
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
    }

    /// Lighting moves to `id`: what belonged to the old keyboard goes.
    fn switch_to(&self, id: Option<DeviceId>) {
        self.end_profile_message();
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
        let own = window.global::<LedIcons<'_>>();
        let light_off = self.told_light_off();
        let profile = self.shown_profile();
        let software = self.shown_software();
        // Another board has no profile to show until it has told its own, so the profile's number tells both.
        let of = profile.as_ref().map(|p| p.id);
        let before = std::mem::replace(&mut self.state.borrow_mut().keyboard.bulb_of, of);
        let other_profile = before != of;
        let selected = self.state.borrow().selected.clone();
        let mut rows = self.keyboard_rows(selected.as_ref());
        let s = self.state.borrow();
        for (row, d) in rows.iter_mut().zip(&s.devices) {
            // Nothing can be done for it until it is plugged in.
            row.disabled = d.status == DeviceStatus::Disconnected;
        }
        // The whole of it, for the keyboard and for a screen reader: picking it tells it again.
        if let Some(profile) = &profile {
            rows.push(MenuRow {
                text: format!("Profile: {}", devices::profile_name(profile)).into(),
                sub: devices::profile_facts(profile, software).into(),
                icon: own.get_kbd(),
                gap: true,
                ..MenuRow::default()
            });
        }
        if light_off {
            rows.push(MenuRow {
                text: LIGHT_ON.into(),
                icon: own.get_light(),
                gap: true,
                ..MenuRow::default()
            });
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
        let device = shown.map_or("No keyboard", |d| d.name.as_str());
        // Dark is the first thing to know of it; the profile is in the tip and the menu.
        let name = match &profile {
            _ if light_off => "light off",
            profile => profile.as_ref().map_or("", |p| p.name.as_str()),
        };
        let text = match name {
            "" => device.into(),
            name => format!("{device} \u{b7} {name}"),
        };
        ui.set_button_text(text.into());
        ui.set_tachyon(profile.as_ref().is_some_and(|p| p.tachyon));
        ui.set_tachyon_note(devices::tachyon_note(software).into());
        // Switched off, there is no light to leave less of.
        let lit = profile.as_ref().filter(|_| !light_off);
        let dimmed = lit
            .map(|p| devices::dimmed_note(p, software))
            .unwrap_or_default();
        // The note was opened about the profile before, also where its words are the same.
        if other_profile || dimmed.is_empty() {
            ui.set_bulb_note(BulbNote::Closed);
        }
        ui.set_dimmed(dimmed.into());
        let tip = profile.as_ref().map(|p| {
            let facts = devices::profile_facts(p, software);
            let parts = [devices::profile_name(p), &facts];
            let told: Vec<_> = parts.into_iter().filter(|s| !s.is_empty()).collect();
            format!("Profile: {}", told.join(" \u{b7} "))
        });
        ui.set_button_tip(tip.unwrap_or_default().into());
        ui.set_trouble(shown.is_none_or(|d| !devices::is_usable(d)));
        ui.set_light_off(light_off);
        update_rows(&s.keyboard.rows, rows);
    }

    /// The light is switched off, and there is a keyboard it could shine on: without one that is the news.
    fn told_light_off(&self) -> bool {
        let usable = self
            .selected_entry()
            .is_some_and(|d| devices::is_usable(&d));
        usable && self.state.borrow().light_off
    }

    /// Asks the daemon to switch the light of the keyboards; its event says that it is.
    pub(crate) fn switch_light(&self, on: bool) {
        self.send(Request::SetLight(on), Tag::SetLight);
    }

    /// The light was switched, here or in the tray.
    pub(crate) fn light_switched(&self, on: bool) {
        let was_off = std::mem::replace(&mut self.state.borrow_mut().light_off, !on);
        if was_off == on {
            self.sync_device_rows();
        }
    }

    /// The menu of the button in the bar: the keyboards, then the setup. One that cannot be lit yet opens its setup.
    fn keyboard_picked(&self, i: usize) {
        // After the keyboards come the row of the profile and the one of the light, while there is one.
        let mut after = self.state.borrow().devices.len();
        if self.shown_profile().is_some() {
            if i == after {
                return self.tell_profile();
            }
            after += 1;
        }
        if self.told_light_off() && i == after {
            return self.switch_light(true);
        }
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
        if matches!(page, KeyboardPage::Check | KeyboardPage::Calibrate) {
            self.end_profile_message();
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

/// Makes `model` hold `rows`, touching only those that differ.
fn update_rows(model: &VecModel<MenuRow>, rows: Vec<MenuRow>) {
    let old: Vec<_> = model.iter().collect();
    let front = old.iter().zip(&rows).take_while(|(a, b)| a == b).count();
    let ends = old[front..].iter().rev().zip(rows[front..].iter().rev());
    let back = ends.take_while(|(a, b)| a == b).count();
    let (was, is) = (old.len() - front - back, rows.len() - front - back);
    for (i, row) in rows.into_iter().skip(front).take(is).enumerate() {
        if i < was {
            model.set_row_data(front + i, row);
        } else {
            model.insert(front + i, row);
        }
    }
    for _ in is..was {
        model.remove(front + is);
    }
}
