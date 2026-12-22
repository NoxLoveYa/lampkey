//! The layout check: lights one key at a time and reads which key the user pressed.

use std::rc::Rc;

use led_core::{DeviceId, KeyId, Layout, Rgb, device::LayoutCheckState, ipc::Request};

use super::{
    App, Tag,
    area::on,
    stage::{Source, StageView},
};
use crate::{KeyboardCheck, KeyboardPage, KeyboardUi, devices, geometry, keymap, sample};

pub struct Check {
    device: DeviceId,
    /// The layout on the stage: the one the daemon names for the current step.
    layout: Option<Layout>,
    state: Option<LayoutCheckState>,
    /// A request is on its way: key presses wait for its reply.
    awaiting: bool,
}

impl Check {
    fn lit_key(&self) -> Option<KeyId> {
        match &self.state {
            Some(LayoutCheckState::Step { key, .. }) => Some(*key),
            _ => None,
        }
    }
}

impl App {
    pub(super) fn wire_check(&self, ui: &KeyboardUi<'_>) {
        on!(self, ui, on_check_key, |a, text| a.check_key_text(&text));
        on!(self, ui, on_check_skip, |a| a.check_skip());
        on!(self, ui, on_check_use, |a| a.check_confirm());
        on!(self, ui, on_check_layout_picked, |a, i| a
            .check_layout_picked(i));
    }

    /// Starts the check of `device` and shows it, from any screen.
    pub(crate) fn start_check(&self, device: &DeviceId) {
        if self.entry(device).is_none() {
            return;
        }
        // A calibration or a page of single keys still waiting for its layout would open over the check.
        self.with_ctl(|c| {
            c.cal_waiting = None;
            c.keys_waiting = None;
        });
        // Until the first step names a layout, the stage shows the one in use.
        let layout = {
            let s = self.state.borrow();
            s.layout
                .clone()
                .filter(|_| s.selected.as_ref() == Some(device))
        };
        self.state.borrow_mut().check = Some(Check {
            device: device.clone(),
            layout,
            state: None,
            awaiting: true,
        });
        self.sync_check();
        self.open_task(KeyboardPage::Check, device);
        self.refresh_stage();
        self.send(
            Request::StartLayoutCheck {
                device: device.clone(),
            },
            Tag::CheckStart(device.clone()),
        );
    }

    /// A dark keyboard with the asked key lit, like the real one.
    pub(super) fn check_stage(&self) -> StageView {
        let s = self.state.borrow();
        let check = s.check.as_ref();
        let lit = check.and_then(Check::lit_key);
        // The check asks for physical keys: the space bar is one key, lit as a whole.
        let layout = match check.and_then(|c| c.layout.as_ref()) {
            Some(layout) => geometry::whole_keys(layout),
            None => sample::ansi_60(false),
        };
        let colors = layout
            .keys
            .iter()
            .map(|k| {
                if lit == Some(k.id) {
                    Rgb::WHITE
                } else {
                    Rgb::BLACK
                }
            })
            .collect();
        StageView {
            source: Source::Colors {
                layout: Rc::new(layout),
                colors,
            },
            selected: lit.into_iter().collect(),
            name: "Keyboard with the lit key".into(),
            ..StageView::default()
        }
    }

    /// The words of the check.
    fn sync_check(&self) {
        let (device, state) = {
            let s = self.state.borrow();
            let Some(check) = &s.check else { return };
            (check.device.clone(), check.state.clone())
        };
        let entry = self.entry(&device);
        self.with_keyboard_ui(|ui| {
            ui.set_check_asks_esc(matches!(
                &state,
                Some(LayoutCheckState::Step {
                    key: KeyId::Escape,
                    ..
                })
            ));
            match &state {
                None => {
                    ui.set_check_step(1);
                    ui.set_check_phase(KeyboardCheck::Starting);
                }
                Some(LayoutCheckState::Step { step, of, .. }) => {
                    ui.set_check_step(i32::from(*step));
                    ui.set_check_of(i32::from(*of));
                    ui.set_check_phase(KeyboardCheck::Step);
                }
                Some(LayoutCheckState::Done {
                    layout_id, name, ..
                }) => {
                    let short = entry.as_ref().map_or_else(
                        || name.clone(),
                        |e| devices::layout_name(e, layout_id, name),
                    );
                    ui.set_check_result(short.into());
                    ui.set_check_phase(KeyboardCheck::Done);
                }
                Some(LayoutCheckState::Inconclusive) => ui.set_check_phase(KeyboardCheck::Unsure),
            }
        });
    }

    pub(crate) fn check_state(&self, device: &DeviceId, state: LayoutCheckState) {
        let fetch = {
            let mut s = self.state.borrow_mut();
            let Some(check) = s.check.as_mut().filter(|c| &c.device == device) else {
                return;
            };
            check.awaiting = false;
            let fetch = match &state {
                LayoutCheckState::Step { layout_id, .. }
                    if check.layout.as_ref().map(|l| l.id.as_str()) != Some(layout_id.as_str()) =>
                {
                    Some(layout_id.clone())
                }
                _ => None,
            };
            check.state = Some(state);
            fetch
        };
        self.sync_check();
        self.refresh_stage();
        if let Some(id) = fetch {
            self.send(
                Request::GetLayout {
                    device: device.clone(),
                    layout_id: Some(id.clone()),
                },
                Tag::CheckLayout(device.clone(), id),
            );
        }
    }

    /// The layout of the current step arrived.
    pub(crate) fn check_layout(&self, device: &DeviceId, id: &str, layout: Layout) {
        {
            let mut s = self.state.borrow_mut();
            let Some(check) = s.check.as_mut().filter(|c| &c.device == device) else {
                return;
            };
            let wanted = matches!(&check.state, Some(LayoutCheckState::Step { layout_id, .. }) if layout_id == id);
            if !wanted {
                return;
            }
            check.layout = Some(layout);
        }
        self.refresh_stage();
    }

    /// An answer: the key the user pressed. Esc and Tab lead out of the check and to its buttons, unless they are the
    /// lit key.
    fn check_answer(&self, key: KeyId) {
        let device = {
            let mut s = self.state.borrow_mut();
            let Some(check) = s.check.as_mut().filter(|c| !c.awaiting) else {
                return;
            };
            let Some(lit) = check.lit_key() else { return };
            if matches!(key, KeyId::Escape | KeyId::Tab) && key != lit {
                return;
            }
            check.awaiting = true;
            check.device.clone()
        };
        self.send(
            Request::LayoutCheckAnswer {
                device: device.clone(),
                pressed: Some(key),
            },
            Tag::CheckAnswer(device),
        );
    }

    /// A key press the window reported with its physical position (see `keymap::from_physical`). A key we
    /// have no id for (`None`) is not an answer, and neither is Enter on a button of the check.
    pub fn check_physical_key(&self, key: Option<KeyId>) {
        let mut listens = false;
        self.with_keyboard_ui(|ui| listens = ui.get_check_listens());
        if let Some(key) = key.filter(|_| listens) {
            self.check_answer(key);
        }
    }

    /// A key press as Slint text: the fallback when the physical hook isn't installed.
    pub(crate) fn check_key_text(&self, text: &str) {
        if self.state.borrow().physical_keys {
            return;
        }
        if let Some(key) = keymap::from_text(text) {
            self.check_answer(key);
        }
    }

    pub(crate) fn check_skip(&self) {
        let device = {
            let mut s = self.state.borrow_mut();
            let Some(check) = s.check.as_mut() else {
                return;
            };
            if check.awaiting || check.lit_key().is_none() {
                return;
            }
            check.awaiting = true;
            check.device.clone()
        };
        self.send(
            Request::LayoutCheckAnswer {
                device: device.clone(),
                pressed: None,
            },
            Tag::CheckAnswer(device),
        );
    }

    /// Ends the check; its page gives way to the setup. `tell_daemon` stops the check so the keyboard gets its colours
    /// back; it is false when the daemon refused the check, so there is nothing to stop. Cancelling a check the daemon
    /// already ended (Done, Inconclusive) is harmless: an error on that reply is only logged.
    pub(crate) fn close_check(&self, tell_daemon: bool) {
        let check = self.state.borrow_mut().check.take();
        if self.page() == KeyboardPage::Check {
            self.set_page(KeyboardPage::Setup);
        }
        if let (Some(check), true) = (check, tell_daemon) {
            self.send(
                Request::CancelLayoutCheck {
                    device: check.device,
                },
                Tag::CheckCancel,
            );
        }
    }

    /// The keyboard of the check, or its driver, went away: `why` says which.
    pub(super) fn check_device_gone(&self, id: &DeviceId, why: &str) {
        let checked = self
            .state
            .borrow()
            .check
            .as_ref()
            .is_some_and(|c| &c.device == id);
        if checked {
            self.close_check(true);
            self.show_error(why);
        }
    }

    pub(crate) fn check_confirm(&self) {
        let found = {
            let s = self.state.borrow();
            s.check.as_ref().and_then(|c| match &c.state {
                Some(LayoutCheckState::Done { layout_id, .. }) => {
                    Some((c.device.clone(), layout_id.clone()))
                }
                _ => None,
            })
        };
        let Some((device, layout_id)) = found else {
            return;
        };
        self.close_check(true);
        self.set_layout(device, Some(layout_id));
    }

    /// "Choose myself": the check ends and the layout is the one picked.
    fn check_layout_picked(&self, row: i32) {
        let device = self.state.borrow().check.as_ref().map(|c| c.device.clone());
        self.close_check(true);
        if let Some(entry) = device.and_then(|d| self.entry(&d)) {
            self.layout_picked(&entry, row);
        }
    }

    /// For tests: the key the check asks for.
    #[doc(hidden)]
    pub fn check_lit(&self) -> Option<KeyId> {
        self.state.borrow().check.as_ref().and_then(Check::lit_key)
    }
}
