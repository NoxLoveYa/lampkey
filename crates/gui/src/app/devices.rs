//! The device list, the title bar switcher and the layout list.

use led_core::{DeviceId, device::DeviceEntry, ipc::Request};
use slint::SharedString;

use super::{App, Tag};
use crate::{
    DeviceRow, LayoutOption, StatusKind,
    devices::{self, Kind},
};

fn status_kind(kind: Kind) -> StatusKind {
    match kind {
        Kind::Ok => StatusKind::Ok,
        Kind::Warn => StatusKind::Warn,
        Kind::Neutral => StatusKind::Neutral,
        Kind::Err => StatusKind::Err,
    }
}

fn slint_row(row: devices::Row) -> DeviceRow {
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
        sdk_missing: row.sdk_missing,
        in_use: row.in_use,
        usable: row.usable,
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
        s.stroke = None;
        s.batcher.take();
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

    fn sync_device_rows(&self) {
        let (rows, selected) = {
            let s = self.state.borrow();
            let rows: Vec<devices::Row> = s
                .devices
                .iter()
                .map(|d| devices::row(d, s.selected.as_ref() == Some(&d.id)))
                .collect();
            (rows, s.selected.clone())
        };
        let shown = rows
            .iter()
            .find(|r| r.in_use)
            .map(|r| (r.name.clone(), r.status, r.kind));
        self.devices_model
            .set_vec(rows.into_iter().map(slint_row).collect::<Vec<_>>());
        self.with_model(|m| {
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
    }

    /// The user picks a keyboard in the title bar menu.
    pub(crate) fn select_device(&self, id: &DeviceId) {
        self.with_model(|m| m.set_device_menu_open(false));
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
        self.state.borrow_mut().picker_device = Some(id.clone());
        self.with_model(|m| {
            m.set_picker_title(format!("Layout of {}", entry.name).into());
            m.set_picker_open(true);
        });
    }

    /// A layout was chosen in the list; "" is Auto. The new state comes back as a `DeviceChanged` event.
    pub(crate) fn layout_picked(&self, id: &str) {
        self.with_model(|m| m.set_picker_open(false));
        let Some(device) = self.state.borrow_mut().picker_device.take() else {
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
