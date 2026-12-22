//! The device list, the title bar switcher and the layout list.

use led_core::{DeviceId, device::DeviceEntry, ipc::Request};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App, Tag,
    area::{Area, on},
};
use crate::{
    DeviceRow, Icons, KeyboardUi, LayoutOption, MainWindow, MenuRow, Model, Screen, StatusKind,
    SwitchLine,
    devices::{self, Kind},
};

/// The area `keyboard`: `ui/keyboard`, with the button in the bar.
pub(crate) struct Keyboard;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct KeyboardState {
    /// The keyboard whose layout list is open.
    pub picker_device: Option<DeviceId>,
}

impl Area for Keyboard {
    fn wire(&self, app: &App, window: &MainWindow) {
        let ui = window.global::<KeyboardUi<'_>>();
        on!(app, ui, on_button_picked, |a, i| a
            .keyboard_picked(i as usize));
        let model = window.global::<Model<'_>>();
        let id = |id: SharedString| DeviceId(id.to_string());
        on!(app, model, on_select_device, |a, d| a.select_device(&id(d)));
        on!(app, model, on_open_layout_picker, |a, d| a
            .open_layout_picker(&id(d)));
        on!(app, model, on_layout_picked, |a, id| a.layout_picked(&id));
        on!(app, model, on_start_check, |a, d| a.start_check(&id(d)));
        on!(app, model, on_check_skip, |a| a.check_skip());
        on!(app, model, on_check_cancel, |a| a.check_cancel());
        on!(app, model, on_check_confirm, |a| a.check_confirm());
        on!(app, model, on_check_choose_manually, |a| a
            .check_choose_manually());
        on!(app, model, on_check_key_text, |a, text| a
            .check_key_text(&text));
        on!(app, model, on_retry_device, |a, _id| a.retry_devices());
        on!(app, model, on_banner_clicked, |a| a.banner_clicked());
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Lighting)
    }

    fn devices_changed(&self, app: &App) {
        app.sync_keyboard_button();
    }
}

fn status_kind(kind: Kind) -> StatusKind {
    match kind {
        Kind::Ok => StatusKind::Ok,
        Kind::Warn => StatusKind::Warn,
        Kind::Neutral => StatusKind::Neutral,
        Kind::Err => StatusKind::Err,
    }
}

fn slint_row(row: devices::Row, switch: SwitchLine) -> DeviceRow {
    DeviceRow {
        id: SharedString::from(row.id.0.as_str()),
        name: row.name.into(),
        meta: row.meta.into(),
        note: row.note.into(),
        note_kind: status_kind(row.note_kind),
        status: row.status.into(),
        kind: status_kind(row.kind),
        layout_label: row.layout_label.into(),
        can_pick_layout: row.can_pick_layout,
        can_check: row.can_check,
        can_retry: row.can_retry,
        sdk_missing: row.sdk_missing,
        install_label: row.install_label.into(),
        in_use: row.in_use,
        usable: row.usable,
        switch,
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
    }

    /// Lighting moves to `id`: what belonged to the old keyboard goes.
    fn switch_to(&self, id: Option<DeviceId>) {
        self.commit_recent();
        let mut s = self.state.borrow_mut();
        s.selected = id;
        s.layout = None;
        s.frame = None;
        s.selection.clear();
        s.cursor = None;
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
                if held.is_some() || self.keys_are_live() {
                    self.show_no_keyboard();
                }
            }
        }
    }

    fn keys_are_live(&self) -> bool {
        self.with_model(|m| m.get_has_keyboard()).unwrap_or(false)
    }

    pub(crate) fn sync_device_rows(&self) {
        let (rows, lines, selected, attention) = {
            let s = self.state.borrow();
            let rows: Vec<devices::Row> = s
                .devices
                .iter()
                .map(|d| devices::row(d, s.selected.as_ref() == Some(&d.id)))
                .collect();
            let attention = s
                .devices
                .iter()
                .filter(|d| devices::needs_attention(d))
                .count();
            (
                rows,
                self.switch_lines(&s.devices),
                s.selected.clone(),
                attention,
            )
        };
        let shown = rows
            .iter()
            .find(|r| r.in_use)
            .map(|r| (r.name.clone(), r.status, r.kind));
        self.devices_model.set_vec(
            rows.into_iter()
                .zip(lines)
                .map(|(row, line)| slint_row(row, line))
                .collect::<Vec<_>>(),
        );
        self.sync_banner();
        self.with_model(|m| {
            m.set_devices_attention(attention as i32);
            m.set_selected_device(SharedString::from(
                selected.map(|d| d.0).unwrap_or_default(),
            ));
            match &shown {
                Some((name, status, kind)) => {
                    m.set_selected_name(name.as_str().into());
                    m.set_selected_status((*status).into());
                    m.set_selected_kind(status_kind(*kind));
                }
                None => {
                    m.set_selected_name("No keyboard".into());
                    m.set_selected_status(SharedString::new());
                    m.set_selected_kind(StatusKind::Neutral);
                }
            }
        });
        self.tell(|area| area.devices_changed(self));
    }

    /// The button in the bar: the keyboard in use or what is wrong with it, and its menu.
    fn sync_keyboard_button(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let icon = window.global::<Icons<'_>>().get_sliders();
        let s = self.state.borrow();
        let in_use = |d: &DeviceEntry| s.selected.as_ref() == Some(&d.id);
        let mut rows: Vec<MenuRow> = s
            .devices
            .iter()
            .map(|d| {
                let row = devices::row(d, in_use(d));
                MenuRow {
                    text: d.name.as_str().into(),
                    sub: row.status.into(),
                    checked: in_use(d),
                    disabled: !row.usable,
                    ..MenuRow::default()
                }
            })
            .collect();
        rows.push(MenuRow {
            text: "Keyboard setup".into(),
            sub: "Layout, switches and driver".into(),
            icon,
            gap: !rows.is_empty(),
            ..MenuRow::default()
        });
        let shown = s.devices.iter().find(|d| in_use(d)).or(s.devices.first());
        let ui = window.global::<KeyboardUi<'_>>();
        ui.set_button_text(shown.map_or("No keyboard", |d| d.name.as_str()).into());
        ui.set_trouble(shown.is_none_or(|d| !devices::is_usable(d)));
        ui.set_button_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// The menu of the button in the bar: the keyboards, then its setup.
    fn keyboard_picked(&self, i: usize) {
        let id = self.state.borrow().devices.get(i).map(|d| d.id.clone());
        match id {
            Some(id) => self.select_device(&id),
            None => self.go(Screen::Keyboard),
        }
    }

    /// The device the banner over the stage talks about: the one Lighting draws, else the first one listed (so a
    /// keyboard that can't be lit is still explained on the empty stage).
    fn banner_entry(&self) -> Option<DeviceEntry> {
        let s = self.state.borrow();
        s.selected
            .as_ref()
            .and_then(|id| s.devices.iter().find(|d| &d.id == id))
            .or_else(|| s.devices.first())
            .cloned()
    }

    fn sync_banner(&self) {
        let banner = self.banner_entry().as_ref().and_then(devices::banner);
        self.with_model(|m| match banner {
            Some(b) => {
                m.set_banner_subject(b.name.as_str().into());
                m.set_banner_message(b.message.as_str().into());
                m.set_banner_kind(status_kind(b.kind));
                m.set_banner_action(b.action.map_or("", devices::BannerAction::label).into());
            }
            None => {
                m.set_banner_subject(SharedString::new());
                m.set_banner_message(SharedString::new());
                m.set_banner_action(SharedString::new());
            }
        });
    }

    /// The banner's one button: check the layout, or ask for the device list again.
    pub(crate) fn banner_clicked(&self) {
        let Some(entry) = self.banner_entry() else {
            return;
        };
        match devices::banner(&entry).and_then(|b| b.action) {
            Some(devices::BannerAction::CheckLayout) => self.start_check(&entry.id),
            Some(devices::BannerAction::Retry) => self.retry_devices(),
            Some(devices::BannerAction::InstallSdk) => self.install_for_device(&entry.id),
            None => {}
        }
    }

    /// The daemon has no rescan request: it watches the hardware itself, so Retry asks for the list it holds now.
    pub(crate) fn retry_devices(&self) {
        self.send(Request::ListDevices, Tag::ListDevices);
    }

    /// The user picks a keyboard in the title bar menu.
    pub(crate) fn select_device(&self, id: &DeviceId) {
        if self.state.borrow().selected.as_ref() == Some(id) || self.entry(id).is_none() {
            return;
        }
        self.switch_to(Some(id.clone()));
        self.sync_device_rows();
        self.load_selected_layout();
    }

    /// Opens the layout list of `id`: Auto first, then the choices.
    pub(crate) fn open_layout_picker(&self, id: &DeviceId) {
        let Some(entry) = self.entry(id) else { return };
        let items = devices::layout_items(&entry);
        if items.is_empty() {
            return;
        }
        self.picker_model.set_vec(
            items
                .into_iter()
                .map(|i| LayoutOption {
                    id: i.id.into(),
                    name: i.name.into(),
                    note: i.note.into(),
                    current: i.current,
                })
                .collect::<Vec<_>>(),
        );
        self.state.borrow_mut().keyboard.picker_device = Some(id.clone());
        self.with_model(|m| {
            m.set_picker_title(format!("Layout of {}", entry.name).into());
            m.set_picker_open(true);
        });
    }

    /// A layout was chosen in the list; "" is Auto. The new state comes back as a `DeviceChanged` event.
    pub(crate) fn layout_picked(&self, id: &str) {
        self.with_model(|m| m.set_picker_open(false));
        let Some(device) = self.state.borrow_mut().keyboard.picker_device.take() else {
            return;
        };
        let layout_id = (!id.is_empty()).then(|| id.to_owned());
        self.send(
            Request::SetLayoutOverride {
                device: device.clone(),
                layout_id,
            },
            Tag::SetOverride(device),
        );
    }
}
