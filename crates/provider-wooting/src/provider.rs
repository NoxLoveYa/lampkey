//! `Provider` for Wooting boards on top of the loaded SDK.

use std::{
    collections::HashMap,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use led_core::{
    DeviceId, DeviceInfo, FnInterface, KeyInterface, Layout, LayoutStatus, Provider, ProviderError,
    color::Rgb,
    provider::{Capabilities, LayoutChoice, LibraryRef, Lighting, ProviderFactory, UsbMatch},
};

use crate::{
    buffer::{self, Buffer},
    dither::Dither,
    dll,
    ffi::Sdk,
    models::{self, Model},
    resolve::{self, DeviceMeta},
};

/// Frames per second one full-board write sustains, measured on a 60HE+ (see the crate README).
const MAX_FPS: u16 = 60;

/// Set by the SDK after a failed write (it has then closed every handle), cleared by `rescan`.
/// The SDK's callback takes no user data, so this is process-wide like the SDK itself.
static DISCONNECTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_disconnected() {
    DISCONNECTED.store(true, Ordering::SeqCst);
}

struct Device {
    id: DeviceId,
    /// Index in the SDK's enumeration: what `select_device` takes. Moves when another board is plugged in, so it is
    /// never part of the id.
    index: u8,
    /// Position among the boards of the same model, in enumeration order (see [`ordinals`]).
    ordinal: u8,
    name: String,
    model: Option<&'static Model>,
    /// Detected layout id and how sure we are.
    layout: String,
    status: LayoutStatus,
    max_rows: u8,
    max_cols: u8,
}

pub struct WootingProvider {
    sdk: Sdk,
    devices: Vec<Device>,
    /// Last buffer sent per SDK device index, to skip identical writes.
    last_sent: HashMap<u8, Buffer>,
    /// Temporal dithering state per SDK device index.
    dithers: HashMap<u8, Dither>,
}

struct WootingFactory;

static FACTORY: WootingFactory = WootingFactory;

/// The factory the daemon registers.
pub const fn factory() -> &'static dyn ProviderFactory {
    &FACTORY
}

impl ProviderFactory for WootingFactory {
    fn id(&self) -> &'static str {
        "wooting-rgb"
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        USB_MATCHES
    }

    fn key_interface(&self) -> Option<KeyInterface> {
        Some(crate::keys::KEY_INTERFACE)
    }

    fn fn_interface(&self) -> Option<FnInterface> {
        Some(crate::fn_layer::FN_INTERFACE)
    }

    fn library_override(&self) -> Option<LibraryRef> {
        dll::env_override()
    }

    fn base_usb(&self, vid: u16, pid: u16) -> (u16, u16) {
        models::by_pid(pid).map_or((vid, pid), |m| (vendor_id(m.pid), m.pid))
    }

    fn load(&self, lib: Option<&LibraryRef>) -> Result<Box<dyn Provider>, ProviderError> {
        let lib = lib.ok_or(ProviderError::NotInstalled)?;
        Ok(Box::new(WootingProvider::load(&lib.path, &lib.sha256)?))
    }
}

const fn usb_match(vid: u16, pid: u16) -> UsbMatch {
    UsbMatch {
        vid,
        pid,
        pid_mask: 0xFFF0,
    }
}

/// `0x03EB` is Atmel's vendor id, shared by many devices: only the exact PIDs of the old One and Two match.
const fn legacy_match(pid: u16) -> UsbMatch {
    UsbMatch {
        vid: 0x03EB,
        pid,
        pid_mask: 0xFFFF,
    }
}

/// Every PID family of `models::all()` (mask `0xFFF0` also covers the gamepad-mode alternatives),
/// plus the old One / Two on the `0x03EB` vendor id. A test checks it against the model table.
static USB_MATCHES: &[UsbMatch] = &[
    usb_match(0x31E3, 0x1100),
    usb_match(0x31E3, 0x1200),
    usb_match(0x31E3, 0x1210),
    usb_match(0x31E3, 0x1220),
    usb_match(0x31E3, 0x1230),
    usb_match(0x31E3, 0x1300),
    usb_match(0x31E3, 0x1310),
    usb_match(0x31E3, 0x1320),
    usb_match(0x31E3, 0x1340),
    usb_match(0x31E3, 0x1400),
    usb_match(0x31E3, 0x1500),
    usb_match(0x31E3, 0x1510),
    legacy_match(0xFF01),
    legacy_match(0xFF02),
];

fn vendor_id(pid: u16) -> u16 {
    // The original Wooting One and Two (PIDs 0xFF01, 0xFF02) predate the 0x31E3 vendor id.
    if pid & 0xFF00 == 0xFF00 {
        0x03EB
    } else {
        models::VENDOR_IDS[0]
    }
}

impl WootingProvider {
    /// Checks the DLL at `path` against `expected_sha256`, loads it and hooks the disconnect callback.
    pub(crate) fn load(path: &Path, expected_sha256: &str) -> Result<Self, ProviderError> {
        // Held until the loader has the DLL mapped, so the file cannot change after the hash check.
        let checked = dll::verify(path, expected_sha256)?;
        let sdk = Sdk::open(path);
        drop(checked);
        let sdk = sdk?;
        sdk.set_disconnected_cb(on_disconnected);
        Ok(Self {
            sdk,
            devices: Vec::new(),
            last_sent: HashMap::new(),
            dithers: HashMap::new(),
        })
    }

    /// Re-reads the SDK's device list into `self.devices`; empty when no board is connected.
    fn refresh(&mut self) {
        self.devices.clear();
        if !self.sdk.kbd_connected() {
            return;
        }
        let mut found = Vec::new();
        for index in 0..self.sdk.device_count() {
            let Some(raw) = self.sdk.device_meta(index).filter(|m| m.connected) else {
                continue;
            };
            let meta = DeviceMeta {
                model: raw.model_name(),
                device_type: raw.device_type,
                layout: raw.layout,
                max_rows: raw.max_rows,
                max_cols: raw.max_columns,
            };
            log::debug!(
                "wooting device {index}: {meta:?}, led_index_max {}, v2 {}, small packets {}, multi report {}",
                raw.led_index_max,
                raw.v2_interface,
                raw.uses_small_packets,
                raw.uses_multi_report
            );
            let (layout, resolved) = resolve::resolve(&meta);
            found.push((index, meta, layout, resolved));
        }
        let ordinals = ordinals(&found.iter().map(|(_, _, _, r)| r.model).collect::<Vec<_>>());
        for ((index, meta, layout, resolved), ordinal) in found.into_iter().zip(ordinals) {
            let slug = resolved.model.map_or("unknown", |m| m.slug);
            self.devices.push(Device {
                id: DeviceId(format!("wooting:{slug}:{ordinal}")),
                index,
                ordinal,
                name: meta.model,
                model: resolved.model,
                layout,
                status: resolved.status,
                max_rows: meta.max_rows,
                max_cols: meta.max_cols,
            });
        }
    }

    fn device(&self, id: &DeviceId) -> Result<&Device, ProviderError> {
        self.devices
            .iter()
            .find(|d| &d.id == id)
            .ok_or_else(|| ProviderError::UnknownDevice(id.clone()))
    }
}

/// Position of each board among the boards of its model, in enumeration order. The SDK's own index moves whenever
/// another board is plugged in ahead of a board; the ordinal does not, unless that board is of the same model.
/// Boards the table does not know count together (the SDK gives no PID for them). The SDK reports no serial, so
/// two boards of one model can still swap places when they are replugged in another order.
fn ordinals(models: &[Option<&Model>]) -> Vec<u8> {
    let mut seen: Vec<(Option<u16>, u8)> = Vec::new();
    models
        .iter()
        .map(|model| {
            let key = model.map(|m| m.pid);
            match seen.iter_mut().find(|(k, _)| *k == key) {
                Some((_, count)) => {
                    *count += 1;
                    *count
                }
                None => {
                    seen.push((key, 0));
                    0
                }
            }
        })
        .collect()
}

impl Device {
    fn info(&self) -> DeviceInfo {
        DeviceInfo {
            id: self.id.clone(),
            name: if self.name.is_empty() {
                "Wooting keyboard".into()
            } else {
                self.name.clone()
            },
            usb: self
                .model
                .map_or((models::VENDOR_IDS[0], 0), |m| (vendor_id(m.pid), m.pid)),
            serial: None,
            index: u32::from(self.ordinal),
            layout: self.layout.clone(),
            layout_status: self.status,
            caps: Capabilities {
                lighting: Lighting::PerKey,
                max_fps: MAX_FPS,
            },
        }
    }
}

impl Provider for WootingProvider {
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError> {
        // After a failed write the SDK has dropped its handles: wait for `rescan` instead of
        // letting every poll re-enumerate USB.
        if DISCONNECTED.load(Ordering::SeqCst) {
            self.devices.clear();
            return Ok(Vec::new());
        }
        self.refresh();
        Ok(self.devices.iter().map(Device::info).collect())
    }

    fn layout(&self, id: &str) -> Option<Layout> {
        match Layout::parse_generic_id(id) {
            Some((rows, cols)) => Some(Layout::generic_grid(rows, cols)),
            None => models::load_layout(id),
        }
    }

    fn layout_choices(&self, dev: &DeviceId) -> Vec<LayoutChoice> {
        let Ok(dev) = self.device(dev) else {
            return Vec::new();
        };
        let Some(model) = dev.model else {
            let grid = Layout::generic_grid(dev.max_rows, dev.max_cols);
            return vec![LayoutChoice {
                id: grid.id,
                name: grid.name,
                variant: grid.variant,
                verified: grid.verified,
            }];
        };
        model
            .variants
            .iter()
            .map(|&variant| {
                let id = models::layout_id(model, variant);
                LayoutChoice {
                    verified: models::load_layout(&id).is_some_and(|l| l.verified),
                    name: format!("{} {}", model.name, variant.label()),
                    id,
                    variant,
                }
            })
            .collect()
    }

    fn write_frame(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        self.write(dev, layout, frame, false)
    }

    fn write_still(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        self.write(dev, layout, frame, true)
    }

    fn forget_sent(&mut self) {
        self.last_sent.clear();
    }

    /// `wooting_rgb_close` drops every handle (and restores the boards' own lighting for a moment),
    /// then the next `wooting_rgb_kbd_connected` enumerates from scratch. Closing first is needed:
    /// while any handle is open the SDK never looks for new boards.
    fn rescan(&mut self) -> Result<(), ProviderError> {
        self.last_sent.clear();
        self.dithers.clear();
        self.sdk.close();
        DISCONNECTED.store(false, Ordering::SeqCst);
        self.refresh();
        Ok(())
    }

    /// Only the selected board is reset; the other handles and the cached frames stay.
    fn restore(&mut self, dev: &DeviceId) -> Result<(), ProviderError> {
        let index = self.device(dev)?.index;
        if DISCONNECTED.load(Ordering::SeqCst) {
            return Err(ProviderError::Disconnected);
        }
        self.last_sent.remove(&index);
        self.dithers.remove(&index);
        if self.sdk.select_device(index) && self.sdk.reset_rgb() {
            Ok(())
        } else {
            DISCONNECTED.store(true, Ordering::SeqCst);
            self.last_sent.clear();
            self.dithers.clear();
            Err(ProviderError::Disconnected)
        }
    }

    fn release(&mut self) {
        self.sdk.reset();
        self.last_sent.clear();
        self.dithers.clear();
        self.devices.clear();
        DISCONNECTED.store(false, Ordering::SeqCst);
    }
}

impl WootingProvider {
    /// Writes `frame` to the board, dithered as it moves or rounded when it `still` stays. Nothing goes to the SDK
    /// when the result is what the board already shows.
    fn write(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
        still: bool,
    ) -> Result<(), ProviderError> {
        let dev = self.device(dev)?;
        let (index, rows, cols) = (dev.index, dev.max_rows, dev.max_cols);
        if frame.len() != layout.keys.len() {
            return Err(ProviderError::FrameSize {
                expected: layout.keys.len(),
                got: frame.len(),
            });
        }
        if DISCONNECTED.load(Ordering::SeqCst) {
            return Err(ProviderError::Disconnected);
        }
        let dither = self.dithers.entry(index).or_default();
        let frame = if still {
            dither.settle(frame)
        } else {
            dither.apply(Instant::now(), frame)
        };
        let buf = buffer::build(layout, frame, rows, cols);
        if self.last_sent.get(&index) == Some(&buf) {
            log::debug!("unchanged on the RGB565 grid, not written");
            return Ok(());
        }
        let sent = self.sdk.select_device(index)
            && self.sdk.array_set_full(&buf)
            && self.sdk.array_update_keyboard();
        if !sent {
            // The SDK reports every failed write as a lost device and has closed all handles.
            DISCONNECTED.store(true, Ordering::SeqCst);
            self.last_sent.clear();
            self.dithers.clear();
            return Err(ProviderError::Disconnected);
        }
        self.last_sent.insert(index, buf);
        Ok(())
    }
}

impl Drop for WootingProvider {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_reports_the_catalog_id() {
        assert_eq!(factory().id(), "wooting-rgb");
    }

    #[test]
    fn the_embedded_catalog_matches_the_same_usb_ids_as_the_factory() {
        let entry = catalog::embedded()
            .provider(factory().id())
            .expect("the catalog lists this provider");
        assert_eq!(entry.usb_matches(), factory().usb_matches());
    }

    #[test]
    fn missing_dll_is_not_installed() {
        let dir = tempfile::tempdir().unwrap();
        let err = factory().load(Some(&LibraryRef {
            path: dir.path().join("wooting-rgb-sdk64.dll"),
            sha256: "0".repeat(64),
        }));
        assert!(matches!(err, Err(ProviderError::NotInstalled)));
        // Nothing in `installed.json` at all: the same answer, which is what has the app offer the install.
        assert!(matches!(
            factory().load(None),
            Err(ProviderError::NotInstalled)
        ));
    }

    #[test]
    fn dll_with_the_wrong_hash_is_load_failed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("wooting-rgb-sdk64.dll");
        std::fs::write(&file, b"not the sdk").unwrap();
        // The install entry says the file has another hash: one flipped byte is enough to refuse it.
        let Err(err) = factory().load(Some(&LibraryRef {
            path: file,
            sha256: "d01e9bbd4d05a826e9e0054561a5f61787fa18efcd122142f7dbf79fa254bec9".into(),
        })) else {
            panic!("a file with the wrong hash must not load");
        };
        assert!(
            matches!(&err, ProviderError::LoadFailed(m) if m.contains("expected")),
            "{err}"
        );
    }

    #[test]
    fn dll_with_the_right_hash_but_no_exports_is_load_failed() {
        // Hash check passes (test hash), then the loader rejects a non-PE file.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("fake.dll");
        std::fs::write(&file, b"hello").unwrap();
        let hello = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let Err(err) = WootingProvider::load(&file, hello) else {
            panic!("garbage must not load as a DLL");
        };
        assert!(matches!(err, ProviderError::LoadFailed(_)), "{err}");
    }

    #[test]
    fn usb_matches_cover_every_model_and_its_alternatives() {
        let matches = factory().usb_matches();
        for m in models::all() {
            for pid in [m.pid, m.pid | 1, m.pid | 2] {
                let vid = vendor_id(pid);
                assert!(
                    matches.iter().any(|u| u.matches(vid, pid)),
                    "{} {pid:#06x}",
                    m.name
                );
            }
        }
        for legacy in [0xFF01, 0xFF02] {
            assert!(matches.iter().any(|u| u.matches(0x03EB, legacy)));
        }
        assert!(!matches.iter().any(|u| u.matches(0x31E3, 0x1600)));
    }

    #[test]
    fn the_shared_atmel_vendor_id_matches_only_the_two_legacy_pids() {
        let matches = factory().usb_matches();
        for other in [0xFF00, 0xFF03, 0xFF0F, 0xFFF1, 0x2FF1, 0x0000] {
            assert!(
                !matches.iter().any(|u| u.matches(0x03EB, other)),
                "{other:#06x}"
            );
        }
    }

    #[test]
    fn base_usb_is_the_id_a_ready_device_reports() {
        let f = factory();
        assert_eq!(f.base_usb(0x31E3, 0x1321), (0x31E3, 0x1320));
        assert_eq!(f.base_usb(0x31E3, 0x1320), (0x31E3, 0x1320));
        assert_eq!(f.base_usb(0x03EB, 0xFF02), (0x31E3, 0x1200));
        assert_eq!(f.base_usb(0x31E3, 0x1600), (0x31E3, 0x1600));
    }

    #[test]
    fn a_board_keeps_its_ordinal_when_another_model_is_plugged_in_ahead() {
        let a = models::by_pid(0x1320);
        let b = models::by_pid(0x1400);
        assert_eq!(ordinals(&[a]), [0]);
        // B enumerates first now: A moved from SDK index 0 to 1 but is still the first (and only) 60HE+.
        assert_eq!(ordinals(&[b, a]), [0, 0]);
        assert_eq!(ordinals(&[a, b]), [0, 0]);
        // Same model: the second board is number 1, whichever slot it is in.
        assert_eq!(ordinals(&[a, b, a]), [0, 0, 1]);
        // Unknown models share a counter, apart from the known ones.
        assert_eq!(ordinals(&[None, a, None]), [0, 0, 1]);
        assert_eq!(ordinals(&[]), Vec::<u8>::new());
    }

    #[test]
    fn vendor_id_follows_the_pid() {
        assert_eq!(vendor_id(0x1320), 0x31E3);
        assert_eq!(vendor_id(0xFF02), 0x03EB);
    }
}
