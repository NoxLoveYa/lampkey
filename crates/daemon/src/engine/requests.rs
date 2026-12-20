//! The engine's answers to GUI requests.

use led_core::{
    DeviceId, Frame, Layout, ProviderError,
    device::{DeviceStatus, LayoutCheckState, Topic},
    devices_file::LayoutSource,
    ipc::{Request, Response},
};

use super::{
    Engine, Slot,
    devices::{Device, black_frame, lit_key_frame, remap_frame, send_frame},
    layout_check::{Candidate, Check, Outcome},
};
use crate::client::Client;

impl Engine {
    pub(super) fn handle(&mut self, client: &Client, request: Request) -> Response {
        match request {
            Request::ListDevices => {
                Response::Devices(self.devices.iter().map(Device::entry).collect())
            }
            Request::Subscribe(Topic::Devices) => {
                self.bus.subscribe(client.clone());
                Response::Ok
            }
            Request::Unsubscribe(Topic::Devices) => {
                self.bus.unsubscribe(client.id);
                Response::Ok
            }
            Request::GetLayout { device, layout_id } => self.get_layout(&device, layout_id),
            Request::SetStaticColor { device, color } => {
                self.change_frame(&device, |layout, _| Ok(Frame::for_layout(layout, color)))
            }
            Request::SetKeyColors { device, keys } => self.change_frame(&device, |layout, now| {
                let mut frame = now.cloned().unwrap_or_else(|| black_frame(layout));
                frame.paint(layout, &keys);
                Ok(frame)
            }),
            Request::SetFrame { device, frame } => self.change_frame(&device, |layout, _| {
                if frame.fits(layout) {
                    Ok(frame)
                } else {
                    Err(format!(
                        "the frame has {} colors but the layout has {} keys",
                        frame.len(),
                        layout.keys.len()
                    ))
                }
            }),
            Request::GetFrame { device } => match self.live_index(&device) {
                Ok(idx) => {
                    let live = self.devices[idx]
                        .live
                        .as_ref()
                        .expect("checked by live_index");
                    Response::Frame(
                        live.frame
                            .clone()
                            .unwrap_or_else(|| black_frame(&live.layout)),
                    )
                }
                Err(message) => Response::Error(message),
            },
            Request::SetLayoutOverride { device, layout_id } => {
                self.set_override(&device, layout_id)
            }
            Request::StartLayoutCheck { device } => self.start_check(client, &device),
            Request::LayoutCheckAnswer { device, pressed } => {
                let idx = match self.live_index(&device) {
                    Ok(idx) => idx,
                    Err(message) => return Response::Error(message),
                };
                let live = self.devices[idx]
                    .live
                    .as_mut()
                    .expect("checked by live_index");
                let Some(active) = &mut live.check else {
                    return Response::Error("no layout check is running on this keyboard".into());
                };
                let outcome = active.check.answer(pressed);
                present(&mut self.slots, &mut self.devices, idx, outcome)
            }
            Request::CancelLayoutCheck { device } => match self.find(&device) {
                Some(idx) => {
                    end_check(&mut self.slots, &mut self.devices, idx);
                    Response::Ok
                }
                None => Response::Error(unknown(&device)),
            },
            // M2: implemented by the daemon session (profile store, drafts, preview stream).
            Request::Subscribe(Topic::Preview | Topic::Profiles)
            | Request::Unsubscribe(Topic::Preview | Topic::Profiles)
            | Request::ListProfiles
            | Request::GetProfile { .. }
            | Request::CreateProfile { .. }
            | Request::DuplicateProfile { .. }
            | Request::RenameProfile { .. }
            | Request::DeleteProfile { .. }
            | Request::SetActiveProfile { .. }
            | Request::ImportProfile { .. }
            | Request::ExportProfile { .. }
            | Request::SaveProfile(_)
            | Request::PreviewProfile(_)
            | Request::RevertProfile
            | Request::GetSettings
            | Request::SetSettings(_) => Response::Error("not supported yet".into()),
            // Answered by the IPC server before it reaches the engine.
            Request::Hello { .. } | Request::OpenGui => {
                Response::Error("not a device request".into())
            }
        }
    }

    fn find(&self, id: &DeviceId) -> Option<usize> {
        self.devices.iter().position(|d| &d.id == id)
    }

    /// Index of a device that has a layout (its SDK is loaded and lists it), or the error to send back.
    fn live_index(&self, id: &DeviceId) -> Result<usize, String> {
        let idx = self.find(id).ok_or_else(|| unknown(id))?;
        let dev = &self.devices[idx];
        if dev.live.is_some() {
            return Ok(idx);
        }
        Err(match &dev.status {
            DeviceStatus::SdkMissing => format!("the vendor SDK for {} is not installed", dev.name),
            DeviceStatus::Error(message) => format!("{}: {message}", dev.name),
            _ => format!("{} is not ready", dev.name),
        })
    }

    fn get_layout(&mut self, device: &DeviceId, layout_id: Option<String>) -> Response {
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let live = self.devices[idx]
            .live
            .as_ref()
            .expect("checked by live_index");
        let Some(id) = layout_id.filter(|id| *id != live.layout.id) else {
            return Response::Layout(live.layout.clone());
        };
        // Only layouts this keyboard offers: the provider would also build a grid of any size on request.
        let offered = id == live.info.layout
            || live.choices.iter().any(|c| c.id == id)
            || live
                .check
                .as_ref()
                .is_some_and(|active| active.check.candidates().iter().any(|c| c.choice.id == id));
        if !offered {
            return Response::Error(format!("{id:?} is not a layout of this keyboard"));
        }
        match self.slots[live.slot].provider().and_then(|p| p.layout(&id)) {
            Some(layout) => Response::Layout(layout),
            None => Response::Error(format!("no layout {id:?} for this keyboard")),
        }
    }

    /// Sets the device's frame to what `make` builds from the layout and the current frame, and sends it.
    fn change_frame(
        &mut self,
        device: &DeviceId,
        make: impl FnOnce(&Layout, Option<&Frame>) -> Result<Frame, String>,
    ) -> Response {
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let dev = &mut self.devices[idx];
        let live = dev.live.as_mut().expect("checked by live_index");
        let new = match make(&live.layout, live.frame.as_ref()) {
            Ok(frame) => frame,
            Err(message) => return Response::Error(message),
        };
        if live.frame.as_ref() == Some(&new) {
            return Response::Ok; // the board already shows it
        }
        let slot = live.slot;
        live.frame = Some(new);
        match self.slots[slot].provider() {
            Some(provider) => match send_frame(provider, dev) {
                Ok(()) => Response::Ok,
                Err(message) => Response::Error(message),
            },
            None => Response::Ok,
        }
    }

    fn set_override(&mut self, device: &DeviceId, layout_id: Option<String>) -> Response {
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        end_check(&mut self.slots, &mut self.devices, idx);
        let dev = &mut self.devices[idx];
        let live = dev.live.as_mut().expect("checked by live_index");
        let Some(provider) = self.slots[live.slot].provider() else {
            return Response::Error("the vendor SDK is not loaded".into());
        };
        let (layout, status, saved) = match layout_id {
            Some(id) => {
                if id != live.info.layout && !live.choices.iter().any(|c| c.id == id) {
                    return Response::Error(format!("{id:?} is not a layout of this keyboard"));
                }
                let Some(layout) = provider.layout(&id) else {
                    return Response::Error(format!("no layout {id:?} for this keyboard"));
                };
                let source = if live.last_check_result.as_deref() == Some(id.as_str()) {
                    LayoutSource::Check
                } else {
                    LayoutSource::Manual
                };
                let saved = self.store.remember(live.key.clone(), id, source);
                (layout, led_core::LayoutStatus::UserOverride, saved)
            }
            None => {
                let Some(layout) = provider.layout(&live.info.layout) else {
                    return Response::Error(format!("layout {} is missing", live.info.layout));
                };
                let saved = self.store.forget(&live.key);
                (layout, live.info.layout_status, saved)
            }
        };
        live.frame = live.frame.take().map(|frame| {
            if live.layout.id == layout.id {
                frame
            } else {
                remap_frame(&frame, &live.layout, &layout)
            }
        });
        live.layout = layout;
        live.layout_status = status;
        if dev.status != DeviceStatus::Disconnected {
            dev.status = DeviceStatus::from_layout(status);
        }
        let sent = send_frame(provider, dev);
        match (saved, sent) {
            (Ok(()), Ok(())) => Response::Ok,
            (Err(message), _) | (_, Err(message)) => Response::Error(message),
        }
    }

    fn start_check(&mut self, client: &Client, device: &DeviceId) -> Response {
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let dev = &mut self.devices[idx];
        if !dev.connected() {
            return Response::Error(format!("{} is not connected", dev.name));
        }
        let live = dev.live.as_mut().expect("checked by live_index");
        if live.check.as_ref().is_some_and(|c| c.client != client.id) {
            return Response::Error("a layout check is already running on this keyboard".into());
        }
        let Some(provider) = self.slots[live.slot].provider() else {
            return Response::Error("the vendor SDK is not loaded".into());
        };
        let candidates = live
            .choices
            .iter()
            .filter_map(|choice| {
                let layout = provider.layout(&choice.id)?;
                Some(Candidate {
                    choice: choice.clone(),
                    layout,
                })
            })
            .collect();
        let (check, outcome) = Check::start(candidates);
        live.check = Some(super::devices::ActiveCheck {
            client: client.id,
            check,
        });
        present(&mut self.slots, &mut self.devices, idx, outcome)
    }
}

fn unknown(id: &DeviceId) -> String {
    format!("no such device: {id}")
}

/// Turns a check outcome into the reply: lights the next key, or ends the check.
fn present(slots: &mut [Slot], devices: &mut [Device], idx: usize, outcome: Outcome) -> Response {
    match outcome {
        Outcome::Step { key, step, of } => {
            let dev = &mut devices[idx];
            let live = dev.live.as_ref().expect("a check runs on a live device");
            let active = live
                .check
                .as_ref()
                .expect("a step comes from a running check");
            let Some(layout) = active.check.layout_with(key).cloned() else {
                end_check(slots, devices, idx);
                return Response::Error(format!("no layout has the key {key}"));
            };
            let frame = lit_key_frame(&layout, key);
            let Some(provider) = slots[live.slot].provider() else {
                return Response::Error("the vendor SDK is not loaded".into());
            };
            match provider.write_frame(&dev.id, &layout, &frame) {
                Ok(()) => Response::LayoutCheck(LayoutCheckState::Step {
                    step,
                    of,
                    key,
                    layout_id: layout.id,
                }),
                Err(e) => {
                    if matches!(e, led_core::ProviderError::Disconnected) {
                        dev.status = DeviceStatus::Disconnected;
                    }
                    if let Some(live) = dev.live.as_mut() {
                        live.check = None;
                    }
                    Response::Error(format!("cannot light the key: {e}"))
                }
            }
        }
        Outcome::Done(candidate) => {
            let live = devices[idx]
                .live
                .as_mut()
                .expect("a check runs on a live device");
            let active = live
                .check
                .as_ref()
                .expect("done comes from a running check");
            let Candidate { choice, .. } = &active.check.candidates()[candidate];
            let state = LayoutCheckState::Done {
                layout_id: choice.id.clone(),
                name: choice.name.clone(),
                variant: choice.variant,
            };
            live.last_check_result = Some(choice.id.clone());
            end_check(slots, devices, idx);
            Response::LayoutCheck(state)
        }
        Outcome::Inconclusive => {
            end_check(slots, devices, idx);
            Response::LayoutCheck(LayoutCheckState::Inconclusive)
        }
    }
}

/// Stops a check (if one runs) and puts the board back: the user's frame, or the vendor's own lighting when the
/// user never set one (for this board only).
pub(super) fn end_check(slots: &mut [Slot], devices: &mut [Device], idx: usize) {
    let Some(live) = devices[idx].live.as_mut() else {
        return;
    };
    if live.check.take().is_none() {
        return;
    }
    let slot = live.slot;
    let touched = live.frame.is_some();
    let Some(provider) = slots[slot].provider() else {
        return;
    };
    if touched {
        if let Err(e) = send_frame(provider, &mut devices[idx]) {
            log::warn!("cannot restore the frame: {e}");
        }
        return;
    }
    // Only this board goes back to the vendor's lighting: the others, and the provider, stay as they are.
    let dev = &mut devices[idx];
    match provider.restore(&dev.id) {
        Ok(()) => {}
        Err(ProviderError::Disconnected) => dev.status = DeviceStatus::Disconnected,
        Err(e) => log::warn!("{}: cannot hand the board back: {e}", dev.id),
    }
}
