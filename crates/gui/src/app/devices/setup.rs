//! The keyboard setup: what the keyboard is, its layout, switches and driver, and where its controls lead.

use std::rc::Rc;

use led_core::{
    DeviceId,
    device::{DeviceEntry, DeviceStatus},
    switches::Status,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    Icons, KeyboardFact, KeyboardSpot, KeyboardUi, MenuRow,
    app::{
        App,
        area::on,
        sdk::Offered,
        stage::{Source, StageView},
    },
    devices::{self, StateAction},
    sample,
    sdk::view::{self, Row},
};

/// The layout of a keyboard as a menu: a heading, then `devices::layout_items`.
fn layout_rows(entry: &DeviceEntry) -> Vec<MenuRow> {
    let items = devices::layout_items(entry);
    if items.is_empty() {
        return Vec::new();
    }
    let heading = MenuRow {
        text: "Layout of your keyboard".into(),
        heading: true,
        ..MenuRow::default()
    };
    std::iter::once(heading)
        .chain(items.into_iter().map(|i| MenuRow {
            text: i.name.into(),
            sub: i.note.into(),
            checked: i.current,
            ..MenuRow::default()
        }))
        .collect()
}

fn model(rows: Vec<MenuRow>) -> ModelRc<MenuRow> {
    ModelRc::new(VecModel::from(rows))
}

impl App {
    pub(super) fn wire_setup(&self, ui: &KeyboardUi<'_>) {
        on!(self, ui, on_name_picked, |a, i| {
            let entry = a.state.borrow().devices.get(i as usize).cloned();
            if let Some(entry) = entry {
                a.show_keyboard(&entry);
            }
        });
        on!(self, ui, on_state_clicked, |a| a.state_clicked());
        on!(self, ui, on_check, |a| {
            if let Some(entry) = a.setup_entry() {
                a.start_check(&entry.id);
            }
        });
        on!(self, ui, on_layout_picked, |a, i| {
            if let Some(entry) = a.setup_entry() {
                a.layout_picked(&entry, i);
            }
        });
        on!(self, ui, on_choose_switch, |a| {
            if let Some(entry) = a.setup_entry() {
                a.open_switch_picker(&entry.id);
            }
        });
        on!(self, ui, on_calibrate, |a| {
            if let Some(entry) = a.setup_entry() {
                a.start_calibration(&entry.id);
            }
        });
        on!(self, ui, on_driver_clicked, |a| {
            if let Some(driver) = a.setup_driver() {
                a.open_install(&driver.id);
            }
        });
        on!(self, ui, on_driver_remove, |a| {
            if let Some(driver) = a.setup_driver() {
                a.sdk_open_remove(&driver.id);
            }
        });
        on!(self, ui, on_other_driver_picked, |a, i| {
            let own = a.setup_driver().map(|d| d.id);
            if let Some(offered) = a.other_drivers(own.as_deref()).get(i as usize) {
                a.sdk_offered(offered);
            }
        });
    }

    /// The keyboard the setup is about: the one it was opened for, else the one in use, else the first.
    pub(in crate::app) fn setup_entry(&self) -> Option<DeviceEntry> {
        let shown = self.state.borrow().keyboard.shown.clone();
        shown
            .and_then(|id| self.entry(&id))
            .or_else(|| self.selected_entry())
            .or_else(|| self.state.borrow().devices.first().cloned())
    }

    /// The keyboard in use as it is lit; any other one is dark.
    pub(super) fn setup_stage(&self) -> StageView {
        let selected = self.state.borrow().selected.clone();
        let entry = self.setup_entry();
        let lit = entry
            .as_ref()
            .is_some_and(|e| selected.as_ref() == Some(&e.id) && devices::is_usable(e));
        if lit {
            return StageView::live();
        }
        StageView {
            source: Source::Colors {
                layout: Rc::new(sample::ansi_60(false)),
                colors: Vec::new(),
            },
            name: "Keyboard, not lit".into(),
            ..StageView::default()
        }
    }

    /// The one thing to do about the trouble of the keyboard.
    fn state_clicked(&self) {
        let Some(entry) = self.setup_entry() else {
            return;
        };
        match devices::state(&entry).action {
            Some(StateAction::InstallSdk) => self.install_for_device(&entry.id),
            Some(StateAction::Retry) => self.retry_devices(),
            None => {}
        }
    }

    /// A row of the layout menu of `entry`; the first one is the heading.
    pub(in crate::app) fn layout_picked(&self, entry: &DeviceEntry, row: i32) {
        let item = usize::try_from(row - 1)
            .ok()
            .and_then(|i| devices::layout_items(entry).into_iter().nth(i));
        if let Some(item) = item {
            self.set_spot(KeyboardSpot::Layout);
            let id = (!item.id.is_empty()).then_some(item.id);
            self.set_layout(entry.id.clone(), id);
        }
    }

    /// The driver the setup shows: the one of its keyboard, or with no keyboard the first one installed.
    fn setup_driver(&self) -> Option<Row> {
        let rows = self.driver_rows();
        match self.setup_entry() {
            Some(entry) => rows.into_iter().find(|r| r.id == entry.provider),
            None => rows.into_iter().find(|r| r.can_remove),
        }
    }

    /// Fills the setup from what is known now.
    pub(in crate::app) fn sync_setup(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<KeyboardUi<'_>>();
        let icons = window.global::<Icons<'_>>();
        let entry = self.setup_entry();

        ui.set_name(
            entry
                .as_ref()
                .map_or("No keyboard", |e| e.name.as_str())
                .into(),
        );
        let rows = self.keyboard_rows(entry.as_ref().map(|e| &e.id));
        ui.set_name_rows(model(if rows.len() > 1 { rows } else { Vec::new() }));
        let state = entry.as_ref().map(devices::state);
        ui.set_state(
            state
                .as_ref()
                .map_or(devices::brand::NONE_TO_SET_UP.into(), |s| {
                    s.text.as_str().into()
                }),
        );
        ui.set_state_trouble(state.as_ref().is_none_or(|s| s.trouble));
        ui.set_state_action(
            state
                .and_then(|s| s.action)
                .map_or("", StateAction::label)
                .into(),
        );

        let unknown = || KeyboardFact {
            name: "Not known yet".into(),
            icon: SharedString::new(),
            line: match entry.as_ref().map(|e| &e.status) {
                Some(DeviceStatus::SdkMissing) => "Needs the driver first".into(),
                Some(DeviceStatus::Refused(_)) => "Left alone".into(),
                _ => "Needs the keyboard first".into(),
            },
        };
        let layout = entry.as_ref().map(devices::layout_line);
        let usable = entry.as_ref().is_some_and(devices::is_usable);
        ui.set_can_check(usable);
        ui.set_should_check(usable && layout.as_ref().is_some_and(|l| l.doubt));
        ui.set_layout(layout.map_or_else(unknown, |l| KeyboardFact {
            name: l.name.into(),
            icon: if l.doubt {
                icons.get_alert()
            } else {
                SharedString::new()
            },
            line: l.line.into(),
        }));
        ui.set_layout_rows(model(entry.as_ref().map(layout_rows).unwrap_or_default()));

        let line = entry.as_ref().and_then(|e| self.switch_line(e));
        ui.set_can_switch(line.as_ref().is_some_and(|l| l.can_choose));
        ui.set_can_calibrate(line.as_ref().is_some_and(|l| l.can_calibrate));
        ui.set_calibrate_tip(
            line.as_ref()
                .map_or("Connect a keyboard first", |l| l.why_not)
                .into(),
        );
        ui.set_switches(line.map_or_else(unknown, |l| KeyboardFact {
            name: l.name.into(),
            icon: match l.status {
                None => SharedString::new(),
                Some(Status::Verified) => icons.get_check_circle(),
                Some(Status::Unverified) => icons.get_help(),
                Some(Status::Unmeasured) => icons.get_alert(),
            },
            line: l.text.into(),
        }));

        let driver = self.setup_driver();
        let others = self.other_drivers(driver.as_ref().map(|d| d.id.as_str()));
        ui.set_other_drivers(model(others.iter().map(Offered::row).collect()));
        ui.set_can_remove(driver.as_ref().is_some_and(|d| d.can_remove));
        ui.set_driver_action(
            match &driver {
                Some(d) if d.can_update => "Update",
                Some(d) if d.can_install => "Install driver",
                _ => "",
            }
            .into(),
        );
        ui.set_driver(match driver {
            Some(d) => KeyboardFact {
                name: d.name.into(),
                icon: match d.status {
                    view::Status::Installed => icons.get_check(),
                    view::Status::Update | view::Status::Installing => icons.get_download(),
                    view::Status::NotInstalled | view::Status::Error => icons.get_alert(),
                },
                line: d.line.into(),
            },
            None => match entry.map(|e| e.status) {
                None => KeyboardFact {
                    name: "None installed".into(),
                    icon: SharedString::new(),
                    line: "Lampkey asks when a keyboard needs one".into(),
                },
                Some(DeviceStatus::SdkMissing) => KeyboardFact {
                    name: "Not available".into(),
                    icon: icons.get_alert(),
                    line: "There is none for this computer yet".into(),
                },
                Some(_) => KeyboardFact {
                    name: "Built in".into(),
                    icon: icons.get_check(),
                    line: "This keyboard needs no other".into(),
                },
            },
        });
    }

    /// For tests: the keyboard the setup shows.
    #[doc(hidden)]
    pub fn setup_shows(&self) -> Option<DeviceId> {
        self.setup_entry().map(|e| e.id)
    }
}
