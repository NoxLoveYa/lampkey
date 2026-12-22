//! The layout check: the dialog that lights one key at a time and reads which key the user pressed.

use led_core::{DeviceId, KeyId, Layout, device::LayoutCheckState, ipc::Request};
use slint::SharedString;

use super::{
    App, Tag,
    canvas::{CHECK_CAP, LIT, caps},
    stage::to_color,
    sync_model,
};
use crate::{CheckPhase, geometry, keymap, legend};

pub struct Check {
    device: DeviceId,
    /// The layout drawn in the dialog: the one the daemon names for the current step.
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
    pub(crate) fn start_check(&self, device: &DeviceId) {
        let Some(entry) = self.entry(device) else {
            return;
        };
        // Until the first step names a layout, draw the one in use.
        let layout = {
            let s = self.state.borrow();
            if s.selected.as_ref() == Some(device) {
                s.layout.clone()
            } else {
                None
            }
        };
        self.state.borrow_mut().check = Some(Check {
            device: device.clone(),
            layout,
            state: None,
            awaiting: true,
        });
        self.with_model(|m| {
            m.set_check_title(format!("Check the layout of {}", entry.name).into());
            m.set_check_phase(CheckPhase::Starting);
            m.set_check_step(1);
            m.set_check_result(SharedString::new());
            m.set_check_open(true);
        });
        self.draw_check();
        self.send(
            Request::StartLayoutCheck {
                device: device.clone(),
            },
            Tag::CheckStart(device.clone()),
        );
    }

    /// Redraws the dialog's keyboard: neutral caps, the asked key lit.
    fn draw_check(&self) {
        let drawn = {
            let s = self.state.borrow();
            s.check.as_ref().and_then(|check| {
                // The check asks for physical keys: the space bar is one cap, lit as a whole.
                let layout = geometry::whole_keys(check.layout.as_ref()?);
                let lit = check.lit_key();
                let mut rows = caps(&layout, |_| CHECK_CAP);
                for (row, key) in rows.iter_mut().zip(&layout.keys) {
                    if lit == Some(key.id) {
                        row.lit = true;
                        row.color = to_color(LIT);
                        row.ink = to_color(legend::ink_for(LIT));
                    }
                }
                Some((rows, layout.size))
            })
        };
        match drawn {
            Some((rows, size)) => {
                sync_model(&self.check_keys, rows);
                self.with_model(|m| {
                    m.set_check_w(size[0]);
                    m.set_check_h(size[1]);
                });
            }
            None => self.check_keys.set_vec(Vec::new()),
        }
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
            check.state = Some(state.clone());
            fetch
        };
        self.with_model(|m| match &state {
            LayoutCheckState::Step { step, of, .. } => {
                m.set_check_step(i32::from(*step));
                m.set_check_of(i32::from(*of));
                m.set_check_phase(CheckPhase::Step);
            }
            LayoutCheckState::Done { name, .. } => {
                m.set_check_result(SharedString::from(name.as_str()));
                m.set_check_phase(CheckPhase::Done);
            }
            LayoutCheckState::Inconclusive => {
                m.set_check_result("No layout fits your answers. Pick yours from the list.".into());
                m.set_check_phase(CheckPhase::Inconclusive);
            }
        });
        self.draw_check();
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
        self.draw_check();
    }

    /// An answer: the key the user pressed.
    fn check_answer(&self, key: KeyId) {
        let device = {
            let mut s = self.state.borrow_mut();
            let Some(check) = s.check.as_mut() else {
                return;
            };
            if check.awaiting || check.lit_key().is_none() {
                return;
            }
            if key == KeyId::Escape && check.lit_key() != Some(KeyId::Escape) {
                None
            } else {
                check.awaiting = true;
                Some(check.device.clone())
            }
        };
        match device {
            Some(device) => self.send(
                Request::LayoutCheckAnswer {
                    device: device.clone(),
                    pressed: Some(key),
                },
                Tag::CheckAnswer(device),
            ),
            None => self.check_cancel(),
        }
    }

    /// A key press the window reported with its physical position (see `keymap::from_physical`). A key we
    /// have no id for (`None`) is not an answer.
    pub fn check_physical_key(&self, key: Option<KeyId>) {
        if let Some(key) = key {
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

    pub(crate) fn check_cancel(&self) {
        self.close_check(true);
    }

    /// Closes the dialog. `tell_daemon` stops the check so the keyboard gets its colors back; it is false when
    /// the daemon refused the check, so there is nothing to stop. Cancelling a check the daemon already ended
    /// (Done, Inconclusive) is harmless: an error on that reply is only logged.
    pub(crate) fn close_check(&self, tell_daemon: bool) {
        let check = self.state.borrow_mut().check.take();
        self.with_model(|m| m.set_check_open(false));
        if let (Some(check), true) = (check, tell_daemon) {
            self.send(
                Request::CancelLayoutCheck {
                    device: check.device,
                },
                Tag::CheckCancel,
            );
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
        self.send(
            Request::SetLayoutOverride {
                device: device.clone(),
                layout_id: Some(layout_id),
            },
            Tag::SetOverride(device),
        );
    }

    /// The user wants to pick the layout: the list opens in place of the check.
    pub(crate) fn check_choose_manually(&self) {
        let device = self.state.borrow().check.as_ref().map(|c| c.device.clone());
        self.close_check(true);
        if let Some(device) = device {
            self.open_layout_picker(&device);
        }
    }

    /// For tests: the key the dialog asks for.
    #[doc(hidden)]
    pub fn check_lit(&self) -> Option<KeyId> {
        self.state.borrow().check.as_ref().and_then(Check::lit_key)
    }
}
