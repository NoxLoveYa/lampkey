//! The engine's per-device state, and how a provider's device list becomes that state.

use std::{sync::Arc, time::Instant};

use led_core::{
    DeviceId, DeviceInfo, Frame, Layout, LayoutStatus, Provider, ProviderError, Rgb,
    board_test::TestStatus,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, SdkOffer},
    devices_file::{DeviceKey, DevicesFile},
    provider::LayoutChoice,
    switches::{Correction, SwitchSetting},
};

use super::{Slot, calibration::Calibration, layout_check::Check};

pub struct Device {
    pub id: DeviceId,
    /// Factory id.
    pub provider: &'static str,
    pub name: String,
    pub usb: (u16, u16),
    pub status: DeviceStatus,
    /// Set while the vendor SDK is loaded and has listed the board; `None` for the rest.
    pub live: Option<Live>,
    /// A board seen on USB whose SDK is missing or failed to load. It has no `live`.
    pub placeholder: bool,
    /// What subscribers last heard about this device.
    pub published: Option<DeviceEntry>,
    /// The SDK a placeholder waits for, from the catalog.
    pub offer: Option<SdkOffer>,
    /// A keyboard test runs on it: only the test writes to it.
    pub testing: bool,
}

pub struct Live {
    /// Index of the provider slot that owns the device.
    pub slot: usize,
    pub info: DeviceInfo,
    pub key: DeviceKey,
    pub layout: Layout,
    pub layout_status: LayoutStatus,
    pub choices: Vec<LayoutChoice>,
    /// The frame the user last set, as sent: brightness and the switch correction already applied. `None` until
    /// then: the board keeps its own lighting.
    pub frame: Option<Frame>,
    /// `frame` is not what the board shows: its last write failed, or none was made while a check, a calibration
    /// or a lost connection held the board. The engine sends it again at the next reconcile.
    pub unsent: bool,
    pub check: Option<ActiveCheck>,
    /// The layout the last finished check ended on, so the confirming override is stored as a check result.
    pub last_check_result: Option<String>,
    /// The switch colour correction of this board, as saved in `devices.json`. Shared: the engine compares and
    /// resolves it on every wake.
    pub switch: Option<Arc<SwitchSetting>>,
    /// `switch` resolved against `layout`: rebuilt whenever either changes, applied to every scene frame.
    pub correction: Correction,
    /// The calibration test pattern, while one runs: nothing else is written to the board meanwhile.
    pub calibration: Option<Calibration>,
    /// What the keyboard test said, for a board of a provider that asks for one.
    pub test: Option<TestStatus>,
}

impl Live {
    /// Sets the switch and rebuilds the correction for the current layout.
    pub fn set_switch(&mut self, switch: Option<Arc<SwitchSetting>>) {
        self.switch = switch;
        self.rebuild_correction();
    }

    /// Resolves the switch against the current layout; call after the layout changed.
    pub fn rebuild_correction(&mut self) {
        self.correction = Correction::new(self.switch.as_deref(), &self.layout);
    }
}

pub struct ActiveCheck {
    /// The GUI connection that started it.
    pub client: u64,
    pub check: Check,
}

impl Device {
    pub fn entry(&self) -> DeviceEntry {
        DeviceEntry {
            id: self.id.clone(),
            provider: self.provider.to_owned(),
            name: self.name.clone(),
            usb: self.usb,
            status: self.status.clone(),
            layout: self.live.as_ref().map(|l| DeviceLayout {
                id: l.layout.id.clone(),
                status: l.layout_status,
                verified: l.layout.verified,
                choices: l.choices.clone(),
            }),
            caps: self.live.as_ref().map(|l| l.info.caps),
            sdk_offer: self.offer.clone().map(Box::new),
            switch: self.live.as_ref().and_then(|l| l.switch.clone()),
            test: self.live.as_ref().and_then(|l| l.test),
        }
    }

    /// Listed by its SDK and plugged in.
    pub fn connected(&self) -> bool {
        self.live.is_some() && self.status != DeviceStatus::Disconnected
    }
}

/// Dim backdrop and bright key of a layout check frame.
pub(super) const DIM: Rgb = Rgb::new(16, 16, 16);

/// All keys dim except `key`, in `layout` order.
pub fn lit_key_frame(layout: &Layout, key: led_core::KeyId) -> Frame {
    let mut frame = Frame::for_layout(layout, DIM);
    frame.set(layout, key, Rgb::WHITE);
    frame
}

pub fn black_frame(layout: &Layout) -> Frame {
    Frame::for_layout(layout, Rgb::BLACK)
}

/// The same colors on another layout: keys both have keep their color, new keys are black.
pub fn remap_frame(frame: &Frame, from: &Layout, to: &Layout) -> Frame {
    let mut out = black_frame(to);
    for key in &to.keys {
        if let Some(color) = frame.get(from, key.id) {
            out.set(to, key.id, color);
        }
    }
    out
}

/// The one place a frame goes to the board. `Ok(true)`: the board is gone and `status` says so (the engine
/// schedules the retry that notices it); `Err`: any other write error. A `still` frame is one that stays, so the
/// provider may show it exactly.
pub fn write(
    provider: &mut dyn Provider,
    id: &DeviceId,
    status: &mut DeviceStatus,
    layout: &Layout,
    frame: &[Rgb],
    still: bool,
) -> Result<bool, String> {
    let started = Instant::now();
    let written = if still {
        provider.write_still(id, layout, frame)
    } else {
        provider.write_frame(id, layout, frame)
    };
    log::debug!("{id}: frame write took {:?}", started.elapsed());
    match written {
        Ok(()) => Ok(false),
        Err(ProviderError::Disconnected) => {
            *status = DeviceStatus::Disconnected;
            Ok(true)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Sends the device's frame when there is one and the board is up, not in a layout check or a calibration, and
/// allowed to show it ([`Device::may_light`]). `Disconnected` marks the device; the frame stays and goes out again on
/// replug. A frame that did not go out stays `unsent` until one does.
pub fn send_frame(
    provider: &mut dyn Provider,
    dev: &mut Device,
    still: bool,
) -> Result<(), String> {
    let may_light = dev.may_light();
    let Device {
        id, status, live, ..
    } = dev;
    let Some(live) = live else { return Ok(()) };
    let Some(frame) = &live.frame else {
        return Ok(());
    };
    let held = !may_light || live.check.is_some() || live.calibration.is_some();
    if *status == DeviceStatus::Disconnected || held {
        live.unsent = true;
        return Ok(());
    }
    let written = write(provider, id, status, &live.layout, frame, still);
    live.unsent = !matches!(written, Ok(false));
    written.map(|_| ())
}

/// Puts the board back after a layout check or a calibration: the user's frame, or the vendor's own lighting when
/// the user never set one (for this board only).
pub fn restore_board(slots: &mut [Slot], devices: &mut [Device], idx: usize) {
    let Some(live) = devices[idx].live.as_ref() else {
        return;
    };
    let touched = live.frame.is_some();
    let Some(provider) = slots[live.slot].provider() else {
        return;
    };
    let dev = &mut devices[idx];
    if touched {
        if let Err(e) = send_frame(provider, dev, true) {
            log::warn!("cannot restore the frame: {e}");
        }
    } else {
        hand_back(provider, dev);
    }
}

/// Only this board goes back to the vendor's lighting: the others, and the provider, stay as they are.
pub fn hand_back(provider: &mut dyn Provider, dev: &mut Device) {
    match provider.restore(&dev.id) {
        Ok(()) => {}
        Err(ProviderError::Disconnected) => dev.status = DeviceStatus::Disconnected,
        Err(e) => log::warn!("{}: cannot hand the board back: {e}", dev.id),
    }
}

/// Lights the key a running check is asking about again: a rescan may have reset the board's lighting.
fn relight_check(provider: &mut dyn Provider, dev: &mut Device) -> Result<(), String> {
    let Device {
        id, status, live, ..
    } = dev;
    let Some(live) = live else { return Ok(()) };
    let Some(active) = &live.check else {
        return Ok(());
    };
    let Some(key) = active.check.shown() else {
        return Ok(());
    };
    let Some(layout) = active.check.layout_with(key).cloned() else {
        return Ok(());
    };
    let frame = lit_key_frame(&layout, key);
    if write(provider, id, status, &layout, &frame, false)? {
        live.check = None;
    }
    Ok(())
}

/// Shows the calibration pattern again: a rescan may have reset the board's lighting.
fn relight_calibration(provider: &mut dyn Provider, dev: &mut Device) -> Result<(), String> {
    let Device {
        id, status, live, ..
    } = dev;
    let Some(live) = live else { return Ok(()) };
    let Some(calibration) = &live.calibration else {
        return Ok(());
    };
    if write(
        provider,
        id,
        status,
        &live.layout,
        calibration.shown(),
        true,
    )? {
        live.calibration = None;
    }
    Ok(())
}

/// The layout in use for `info`: the remembered choice when the provider still has it, else the detected one.
fn resolve_layout(
    provider: &dyn Provider,
    info: &DeviceInfo,
    remembered: Option<&str>,
) -> Result<(Layout, LayoutStatus), String> {
    if let Some(id) = remembered {
        match provider.layout(id) {
            Some(layout) => return Ok((layout, LayoutStatus::UserOverride)),
            None => log::warn!(
                "remembered layout {id} is unknown to the provider; using the detected one"
            ),
        }
    }
    provider
        .layout(&info.layout)
        .map(|layout| (layout, info.layout_status))
        .ok_or_else(|| format!("layout {} is missing", info.layout))
}

pub fn key_of(info: &DeviceInfo) -> DeviceKey {
    DeviceKey::new(info.usb.1, info.serial.as_deref(), info.index)
}

/// Adds or updates the device `info` describes. A known device keeps its frame, remapped when the layout changed.
fn upsert(
    devices: &mut Vec<Device>,
    slot: usize,
    factory: &'static str,
    provider: &dyn Provider,
    info: DeviceInfo,
    remembered: &DevicesFile,
    tested: bool,
) {
    let key = key_of(&info);
    let test = tested.then(|| {
        remembered
            .test_of(&key)
            .map_or(TestStatus::New, |t| t.status)
    });
    let switch = remembered.switch_of(&key);
    let remembered = remembered.find(&key).map(|r| r.layout_id.as_str());
    let resolved = resolve_layout(provider, &info, remembered);
    let existing = devices.iter().position(|d| d.id == info.id);
    let old = existing.and_then(|i| devices[i].live.take());

    let (layout, layout_status) = match resolved {
        Ok(found) => found,
        Err(message) => {
            log::error!("{}: {message}", info.id);
            let dev = Device {
                id: info.id.clone(),
                provider: factory,
                name: info.name.clone(),
                usb: info.usb,
                status: DeviceStatus::Error(message),
                live: None,
                placeholder: false,
                published: existing.and_then(|i| devices[i].published.take()),
                offer: None,
                testing: false,
            };
            match existing {
                Some(i) => devices[i] = dev,
                None => devices.push(dev),
            }
            return;
        }
    };
    let (frame, unsent, check, last_check_result, calibration) = match old {
        Some(o) => {
            let same_layout = o.layout.id == layout.id;
            let frame = o.frame.map(|f| {
                if same_layout {
                    f
                } else {
                    remap_frame(&f, &o.layout, &layout)
                }
            });
            // A test pattern is drawn for one layout.
            let calibration = o.calibration.filter(|_| same_layout);
            (frame, o.unsent, o.check, o.last_check_result, calibration)
        }
        None => (None, false, None, None, None),
    };
    let switch = switch.cloned().map(Arc::new);
    let live = Live {
        slot,
        key,
        choices: provider.layout_choices(&info.id),
        correction: Correction::new(switch.as_deref(), &layout),
        switch,
        layout,
        layout_status,
        frame,
        unsent,
        check,
        last_check_result,
        calibration,
        test,
        info,
    };
    let status = DeviceStatus::from_layout(live.layout_status);
    match existing {
        Some(i) => {
            let dev = &mut devices[i];
            dev.name = live.info.name.clone();
            dev.usb = live.info.usb;
            dev.status = status;
            dev.placeholder = false;
            dev.offer = None;
            dev.live = Some(live);
        }
        None => devices.push(Device {
            id: live.info.id.clone(),
            provider: factory,
            name: live.info.name.clone(),
            usb: live.info.usb,
            status,
            live: Some(live),
            placeholder: false,
            published: None,
            offer: None,
            testing: false,
        }),
    }
}

/// Brings the device list in line with what `provider` lists now: new boards appear, boards that came back are
/// `Ready` again, boards that went are `Disconnected` (they keep their frame). Then every board of the provider
/// gets its frame again, because a rescan may have reset the lighting. Returns the first write error.
pub fn sync_provider(
    devices: &mut Vec<Device>,
    slot: usize,
    factory: &'static str,
    provider: &mut dyn Provider,
    remembered: &DevicesFile,
) -> Result<(), String> {
    let list = match provider.devices() {
        Ok(list) => list,
        Err(ProviderError::Disconnected) => Vec::new(),
        Err(e) => return Err(format!("cannot list devices: {e}")),
    };
    let listed: Vec<DeviceId> = list.iter().map(|i| i.id.clone()).collect();
    let tested = provider.test_board().is_some();
    for info in list {
        // The way of sending colours that worked in the test; a running test chooses its own.
        let passed = remembered
            .test_of(&key_of(&info))
            .filter(|t| t.status.may_light());
        let way = passed.map(|t| t.way);
        let id = info.id.clone();
        upsert(devices, slot, factory, provider, info, remembered, tested);
        let testing = devices.iter().any(|d| d.id == id && d.testing);
        if let Some(way) = way.filter(|_| !testing)
            && let Some(board) = provider.test_board()
            && let Err(e) = board.set_way(&id, way)
        {
            log::warn!("{id}: {e}");
        }
        // A board that left in the middle of its test may have our mode saved in it: give its lighting back now that
        // it is here again. Sends nothing when nothing was changed.
        if let Some(dev) = devices.iter_mut().find(|d| d.id == id)
            && !testing
            && !dev.may_light()
            && dev.connected()
        {
            hand_back(provider, dev);
        }
    }
    for dev in devices.iter_mut() {
        let Some(live) = &mut dev.live else { continue };
        if live.slot == slot && !listed.contains(&dev.id) {
            dev.status = DeviceStatus::Disconnected;
            // Nothing to restore on a board that is gone.
            live.check = None;
            live.calibration = None;
        }
    }
    let mut result = Ok(());
    for dev in devices.iter_mut().filter(|d| d.connected()) {
        let Some(live) = dev.live.as_ref().filter(|l| l.slot == slot) else {
            continue;
        };
        let sent = if live.check.is_some() {
            relight_check(provider, dev)
        } else if live.calibration.is_some() {
            relight_calibration(provider, dev)
        } else {
            send_frame(provider, dev, true)
        };
        if let Err(e) = sent {
            result = Err(e);
        }
    }
    result
}
