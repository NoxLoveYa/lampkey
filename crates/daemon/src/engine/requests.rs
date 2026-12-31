//! The engine's answers to GUI requests.

use std::sync::Arc;

use led_core::{
    DeviceId,
    device::{DeviceStatus, Event, LayoutCheckState, Topic},
    devices_file::LayoutSource,
    ipc::{Request, Response},
    switches::SwitchSetting,
};

use super::{
    Engine, Slot,
    devices::{Device, hand_back, lit_key_frame, remap_frame, restore_board, send_frame},
    layout_check::{Candidate, Check, Outcome},
    providers::BEING_UPDATED,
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
                if !self.light {
                    client.outbox.push_event(Event::Light(false));
                }
                Response::Ok
            }
            Request::Unsubscribe(Topic::Devices) => {
                self.bus.unsubscribe(client.id);
                Response::Ok
            }
            Request::SetLight(on) => {
                // The round that follows a request brings the boards, the keys and the tray in line.
                if on != self.light {
                    log::info!("the light is switched {}", if on { "on" } else { "off" });
                    self.light = on;
                    self.bus.push(Event::Light(on));
                }
                Response::Ok
            }
            Request::ShowLabels { device } => self.show_labels(client, device),
            Request::GetLayout { device, layout_id } => self.get_layout(&device, layout_id),
            // The scene's frame as authored: the GUI paints from it and the board's correction is applied once,
            // on the way out.
            Request::GetFrame { device } => match self.live_index(&device) {
                Ok(idx) => match self.scenes.get(&device).filter(|s| !s.raw.is_empty()) {
                    Some(scene) => Response::Frame(scene.raw.clone()),
                    None => Response::Error(format!("{} has no frame yet", self.devices[idx].name)),
                },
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
            Request::SetStaticColor { .. }
            | Request::SetKeyColors { .. }
            | Request::SetFrame { .. }
            | Request::Subscribe(Topic::Preview | Topic::Profiles)
            | Request::Unsubscribe(Topic::Preview | Topic::Profiles)
            | Request::ListProfiles
            | Request::GetProfile { .. }
            | Request::RenameProfile { .. }
            | Request::DeleteProfile { .. }
            | Request::DeleteUnused { .. }
            | Request::SetActiveProfile { .. }
            | Request::ImportProfile { .. }
            | Request::SaveProfile(_)
            | Request::PreviewProfile(_)
            | Request::RevertProfile
            | Request::GetSettings
            | Request::SetSettings(_) => self.profile_request(client, request),
            Request::ReloadProvider { id } => self.reload_provider(client, &id),
            Request::UnloadProvider { id } => self.unload_provider(client, &id),
            Request::SetSwitch { device, switch } => self.set_switch(&device, switch),
            Request::ShowCalibration {
                device,
                pattern,
                plain,
            } => self.show_calibration(client, &device, pattern, &plain),
            Request::EndCalibration { device } => self.end_calibration_request(client, &device),
            // Answered by the IPC server before it reaches the engine.
            Request::Hello { .. } | Request::OpenGui => {
                Response::Error("not a device request".into())
            }
        }
    }

    pub(super) fn find(&self, id: &DeviceId) -> Option<usize> {
        self.devices.iter().position(|d| &d.id == id)
    }

    /// Index of a device that has a layout (its SDK is loaded and lists it), or the error to send back.
    pub(super) fn live_index(&self, id: &DeviceId) -> Result<usize, String> {
        let idx = self.find(id).ok_or_else(|| unknown(id))?;
        let dev = &self.devices[idx];
        if dev.live.is_some() {
            return Ok(idx);
        }
        Err(match &dev.status {
            DeviceStatus::SdkMissing if self.is_held(dev.provider) => {
                format!("{}: {BEING_UPDATED}", dev.name)
            }
            DeviceStatus::SdkMissing => format!("the vendor SDK for {} is not installed", dev.name),
            DeviceStatus::Error(message) => format!("{}: {message}", dev.name),
            DeviceStatus::Refused(why) => format!("{}: {}", dev.name, DeviceStatus::refusal(why)),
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
        match self.slots[live.slot].brand.layout(&id) {
            Some(layout) => Response::Layout(layout),
            None => Response::Error(format!("no layout {id:?} for this keyboard")),
        }
    }

    fn set_override(&mut self, device: &DeviceId, layout_id: Option<String>) -> Response {
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let dev = &mut self.devices[idx];
        let live = dev.live.as_mut().expect("checked by live_index");
        let brand = self.slots[live.slot].brand;
        let Some(provider) = self.slots[live.slot].provider() else {
            return Response::Error("the vendor SDK is not loaded".into());
        };
        let (layout, status, saved) = match layout_id {
            Some(id) => {
                if id != live.info.layout && !live.choices.iter().any(|c| c.id == id) {
                    return Response::Error(format!("{id:?} is not a layout of this keyboard"));
                }
                let Some(layout) = brand.layout(&id) else {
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
                let Some(layout) = brand.layout(&live.info.layout) else {
                    return Response::Error(format!("layout {} is missing", live.info.layout));
                };
                let saved = self.store.forget(&live.key);
                (layout, live.info.layout_status, saved)
            }
        };
        // A bad id was refused above and left a check or calibration alone. From here the board gets the new
        // layout's frame: the check's keys and the test pattern are drawn for the old one, so they just end.
        let overridden = live.check.take().is_some() | live.calibration.take().is_some();
        live.frame = live.frame.take().map(|frame| {
            if live.layout.id == layout.id {
                frame
            } else {
                remap_frame(&frame, &live.layout, &layout)
            }
        });
        live.layout = layout;
        live.rebuild_correction();
        live.layout_status = status;
        let untouched = live.frame.is_none();
        if dev.status != DeviceStatus::Disconnected {
            dev.status = DeviceStatus::from_layout(status);
        }
        let sent = send_frame(provider, dev, true);
        if overridden && untouched {
            hand_back(provider, dev);
        }
        match (saved, sent) {
            (Ok(()), Ok(())) => Response::Ok,
            // The layout holds for this run either way: only a refusal is an `Error`.
            (Err(message), _) => Response::Applied(format!("it was not saved: {message}")),
            (_, Err(message)) => {
                Response::Applied(format!("the keyboard did not get it: {message}"))
            }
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
        if live.calibration.is_some() {
            return Response::Error("Finish the calibration first.".into());
        }
        if live.check.as_ref().is_some_and(|c| c.client != client.id) {
            return Response::Error("a layout check is already running on this keyboard".into());
        }
        if self.slots[live.slot].provider().is_none() {
            return Response::Error("the vendor SDK is not loaded".into());
        }
        let brand = self.slots[live.slot].brand;
        let candidates = live
            .choices
            .iter()
            .filter_map(|choice| {
                let layout = brand.layout(&choice.id)?;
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

    /// `SetSwitch`: validates, saves to `devices.json` (the choice holds for this run even when saving fails: the
    /// reply is `Applied` then, `Error` only for a refusal), rebuilds the board's correction and sends its frame again. A board that is unplugged keeps the new frame and
    /// shows it on replug.
    fn set_switch(&mut self, device: &DeviceId, switch: Option<SwitchSetting>) -> Response {
        if let Some(setting) = &switch
            && let Err(e) = setting.validate()
        {
            return Response::Error(e.to_string());
        }
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let live = self.devices[idx]
            .live
            .as_mut()
            .expect("checked by live_index");
        let saved = self.store.set_switch(&live.key, switch.clone());
        live.set_switch(switch.map(Arc::new));
        self.send_scene(device);
        match saved {
            Ok(()) => Response::Ok,
            Err(message) => Response::Applied(format!("it was not saved: {message}")),
        }
    }
}

pub(super) fn unknown(id: &DeviceId) -> String {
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
                end_check(slots, devices, idx);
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
                    end_check(slots, devices, idx);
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
    if live.check.take().is_some() {
        restore_board(slots, devices, idx);
    }
}
