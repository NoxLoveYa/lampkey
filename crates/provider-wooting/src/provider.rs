//! `Provider` for Wooting boards on top of the loaded SDK.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use led_core::{
    DeviceId, DeviceInfo, Layout, LayoutStatus, Provider, ProviderError,
    color::Rgb,
    provider::{Capabilities, LayoutChoice, Lighting, ProviderFactory, UsbMatch},
};

use crate::{
    buffer::{self, Buffer},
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
    /// Index in the SDK's enumeration.
    index: u8,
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

    fn library_path(&self) -> Option<PathBuf> {
        dll::default_dll_path()
    }

    fn load(&self, lib: &Path) -> Result<Box<dyn Provider>, ProviderError> {
        Ok(Box::new(WootingProvider::load(
            lib,
            dll::PINNED_DLL_SHA256,
        )?))
    }
}

const fn usb_match(vid: u16, pid: u16) -> UsbMatch {
    UsbMatch {
        vid,
        pid,
        pid_mask: 0xFFF0,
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
    usb_match(0x03EB, 0xFF01),
    usb_match(0x03EB, 0xFF02),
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
    /// Checks the DLL at `path` against `pinned_sha256`, loads it and hooks the disconnect callback.
    pub(crate) fn load(path: &Path, pinned_sha256: &str) -> Result<Self, ProviderError> {
        dll::verify(path, pinned_sha256)?;
        let sdk = Sdk::open(path)?;
        sdk.set_disconnected_cb(on_disconnected);
        Ok(Self {
            sdk,
            devices: Vec::new(),
            last_sent: HashMap::new(),
        })
    }

    /// Re-reads the SDK's device list into `self.devices`; empty when no board is connected.
    fn refresh(&mut self) {
        self.devices.clear();
        if !self.sdk.kbd_connected() {
            return;
        }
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
            let slug = resolved.model.map_or("unknown", |m| m.slug);
            self.devices.push(Device {
                id: DeviceId(format!("wooting:{slug}:{index}")),
                index,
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
            index: u32::from(self.index),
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
        let buf = buffer::build(layout, frame, rows, cols);
        if self.last_sent.get(&index) == Some(&buf) {
            return Ok(());
        }
        let sent = self.sdk.select_device(index)
            && self.sdk.array_set_full(&buf)
            && self.sdk.array_update_keyboard();
        if !sent {
            // The SDK reports every failed write as a lost device and has closed all handles.
            DISCONNECTED.store(true, Ordering::SeqCst);
            self.last_sent.clear();
            return Err(ProviderError::Disconnected);
        }
        self.last_sent.insert(index, buf);
        Ok(())
    }

    /// `wooting_rgb_close` drops every handle (and restores the boards' own lighting for a moment),
    /// then the next `wooting_rgb_kbd_connected` enumerates from scratch. Closing first is needed:
    /// while any handle is open the SDK never looks for new boards.
    fn rescan(&mut self) -> Result<(), ProviderError> {
        self.last_sent.clear();
        self.sdk.close();
        DISCONNECTED.store(false, Ordering::SeqCst);
        self.refresh();
        Ok(())
    }

    fn release(&mut self) {
        self.sdk.reset();
        self.last_sent.clear();
        self.devices.clear();
        DISCONNECTED.store(false, Ordering::SeqCst);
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
    fn missing_dll_is_not_installed() {
        let dir = tempfile::tempdir().unwrap();
        let err = factory().load(&dir.path().join("wooting-rgb-sdk64.dll"));
        assert!(matches!(err, Err(ProviderError::NotInstalled)));
    }

    #[test]
    fn dll_with_the_wrong_hash_is_load_failed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("wooting-rgb-sdk64.dll");
        std::fs::write(&file, b"not the sdk").unwrap();
        let Err(err) = factory().load(&file) else {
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
    fn vendor_id_follows_the_pid() {
        assert_eq!(vendor_id(0x1320), 0x31E3);
        assert_eq!(vendor_id(0xFF02), 0x03EB);
    }
}
