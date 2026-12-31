//! The provider interface: one implementation per vendor SDK, owned by the daemon's engine thread.

use std::{io, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    brand::KnownOddity,
    color::Rgb,
    fn_layer::FnInterface,
    hid::HidBus,
    input::KeyInterface,
    layout::{Layout, LayoutVariant},
};

/// Opaque device handle chosen by the provider, e.g. `wooting:60he-plus:0` (provider, model slug, ordinal among
/// boards of that model).
/// Unique among live devices and sent over IPC; not a storage key (see `DeviceKey`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// How a catalog entry matches USB devices: `vid` exact, `pid & pid_mask == match.pid & pid_mask`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbMatch {
    pub vid: u16,
    pub pid: u16,
    pub pid_mask: u16,
}

impl UsbMatch {
    pub fn matches(&self, vid: u16, pid: u16) -> bool {
        vid == self.vid && pid & self.pid_mask == self.pid & self.pid_mask
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lighting {
    PerKey,
    Zones(u8),
    Single,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub lighting: Lighting,
    pub max_fps: u16,
}

/// How sure the provider is about a device's layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LayoutStatus {
    /// Known model, layout reported by the device.
    Exact,
    /// Known model, layout not reported: the model's most common variant.
    Guessed,
    /// Unknown model: a generic grid built from the matrix size.
    Unknown,
    /// The user picked it (layout check or Devices card). Set by the daemon, never by a provider.
    UserOverride,
}

/// A layout the user can pick for a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutChoice {
    pub id: String,
    pub name: String,
    pub variant: LayoutVariant,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    /// `(vendor id, product id)`.
    pub usb: (u16, u16),
    /// SDK device serial when the SDK reports one.
    pub serial: Option<String>,
    /// Position among this provider's boards of the same model: the fallback storage key without a serial. Another
    /// model joining does not move it; a second board of the same model may swap places with the first on replug.
    pub index: u32,
    /// Id of the layout the provider detected: a file of its brand or a `generic-RxC` grid ([`crate::Brand::layout`]).
    pub layout: String,
    pub layout_status: LayoutStatus,
    pub caps: Capabilities,
}

/// A board that is there and is left alone: nothing is ever written to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedBoard {
    pub id: DeviceId,
    pub name: String,
    /// `(vendor id, product id)`, as [`DeviceInfo::usb`].
    pub usb: (u16, u16),
    /// What Lampkey does not know of it, to be ended with ", so it leaves it alone."
    pub why: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("the vendor SDK is not installed")]
    NotInstalled,
    #[error("cannot load the vendor SDK: {0}")]
    LoadFailed(String),
    /// A write failed because the device was unplugged.
    #[error("the device is disconnected")]
    Disconnected,
    #[error("no such device: {0}")]
    UnknownDevice(DeviceId),
    #[error("the frame has {got} colours but the layout has {expected} keys")]
    FrameSize { expected: usize, got: usize },
    #[error("the vendor SDK reported: {0}")]
    Sdk(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A built-in provider crate registers one factory. The catalog maps USB ids to `id()`.
pub trait ProviderFactory: Sync {
    /// Catalog id, e.g. `wooting-rgb`.
    fn id(&self) -> &'static str;
    /// The brand as a person says it, e.g. `Wooting`: what the model names of its layout files begin with.
    fn name(&self) -> &'static str;
    /// The brand's own program, by its name, where the profiles its keyboards keep are set: the window names it with
    /// what a profile has saved. `None`: it says "on the keyboard" and "the keyboard's own software".
    fn software(&self) -> Option<&'static str> {
        None
    }
    /// `(rows, columns)` of the light matrix of a model, by the name its layout files give; `None` when not known.
    /// The contract test of `crates/brands` and `cargo xtask layouts` check the cells of the files against it, and the
    /// test fails for a model with a file and no answer here. A brand without a vendor library answers as its
    /// [`crate::Model::matrix`] does.
    fn matrix_size(&self, _model: &str) -> Option<(u8, u8)> {
        None
    }
    /// What `cargo xtask layouts` finds odd in this brand's files and is right as it is.
    fn known_oddities(&self) -> &'static [KnownOddity] {
        &[]
    }
    /// USB ids of the boards this provider drives. The daemon starts the provider when one is plugged in.
    /// Later the catalog supplies these; until then every factory lists its own.
    fn usb_matches(&self) -> &'static [UsbMatch];
    /// The interface of these boards ([`Self::usb_matches`]) that reports the keys down, if they have one.
    fn key_interface(&self) -> Option<KeyInterface> {
        None
    }
    /// How these boards are asked what their `Fn` layer holds, if they can be.
    fn fn_interface(&self) -> Option<FnInterface> {
        None
    }
    /// A vendor library chosen outside the install state (a development env variable, a test double). The daemon
    /// uses it when there is one; otherwise it loads what `installed.json` lists for `id()`.
    fn library_override(&self) -> Option<LibraryRef> {
        None
    }
    /// The `(vid, pid)` a listed board of this family reports in `DeviceInfo::usb`, for a raw USB id that matched
    /// (e.g. the base PID of a model whose gamepad mode uses `pid | 1`). Lets a placeholder show the same id as
    /// the ready device.
    fn base_usb(&self, vid: u16, pid: u16) -> (u16, u16) {
        (vid, pid)
    }
    /// Starts the provider: the daemon asks when a board of [`Self::usb_matches`] is plugged in, and after the app
    /// installed or removed a library. `lib` is [`Self::library_override`], else what `installed.json` lists, else
    /// `None`. A brand with a vendor library checks the file against `lib.sha256` before it loads it, and answers
    /// `None` with [`ProviderError::NotInstalled`], which has the app offer the install. A brand without one ignores
    /// `lib`, has no catalog entry, and reaches its boards through `hid` (usually as a [`crate::HidProvider`]).
    fn load(
        &self,
        lib: Option<&LibraryRef>,
        hid: &'static dyn HidBus,
    ) -> Result<Box<dyn Provider>, ProviderError>;
}

/// An installed vendor library and the SHA-256 it must have. The daemon takes both from `installed.json`, so the
/// hash is the one that was verified at install time and the provider crate holds no hash of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryRef {
    /// Absolute path.
    pub path: PathBuf,
    /// Lower-case hex, 64 digits.
    pub sha256: String,
}

/// All calls come from the engine thread; vendor SDKs are global and not thread-safe.
pub trait Provider: Send {
    /// Enumerates devices with their detected layout (never `LayoutStatus::UserOverride`).
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError>;

    /// The boards that are there and are left alone, as of the last [`Self::devices`]; none of them is listed there.
    fn refused(&self) -> Vec<RefusedBoard> {
        Vec::new()
    }

    /// `(rows, columns)` of the light matrix of a listed board: the plain grid it gets when no layout file has the id
    /// its [`DeviceInfo`] names. `None`: such a board cannot be shown.
    fn matrix(&self, _dev: &DeviceId) -> Option<(u8, u8)> {
        None
    }

    /// Writes one frame (one color per key of `layout`). `Err(Disconnected)` on unplug.
    fn write_frame(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError>;

    /// Writes a frame that will not change soon: the provider may show it exactly, with no tricks meant for motion
    /// (the Wooting provider rounds to the nearest level instead of dithering). Same errors as `write_frame`, which
    /// is what it does by default.
    fn write_still(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        self.write_frame(dev, layout, frame)
    }

    /// Called when the PC woke from a system sleep, and only then: a board may have lost its light without saying so.
    /// Forgets what the boards were last sent, so the next write goes out although it is the same. A provider that
    /// skips nothing has nothing to do.
    fn forget_sent(&mut self) {}

    /// Call after a hotplug event; `devices()` then reflects the new state.
    fn rescan(&mut self) -> Result<(), ProviderError>;

    /// Gives one board back to the vendor's own lighting and leaves the others, and the provider, as they are.
    fn restore(&mut self, dev: &DeviceId) -> Result<(), ProviderError>;

    /// Restores the vendor's own lighting on every board and lets go of the SDK. Final: call it on quit. Afterwards
    /// no device is listed until the next `devices()` or `rescan()`.
    fn release(&mut self);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KeyId;

    /// Compile-time: both traits stay object safe, and `Box<dyn Provider>` can move to the engine thread.
    #[allow(dead_code)]
    fn object_safe(_: &dyn Provider, _: Box<dyn Provider>, _: &dyn ProviderFactory) {
        fn is_send<T: Send>() {}
        is_send::<Box<dyn Provider>>();
    }

    struct Mock {
        written: Vec<Vec<Rgb>>,
        unplugged: bool,
    }

    impl Provider for Mock {
        fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError> {
            Ok(vec![])
        }
        fn write_frame(
            &mut self,
            _: &DeviceId,
            layout: &Layout,
            frame: &[Rgb],
        ) -> Result<(), ProviderError> {
            if self.unplugged {
                return Err(ProviderError::Disconnected);
            }
            if frame.len() != layout.keys.len() {
                return Err(ProviderError::FrameSize {
                    expected: layout.keys.len(),
                    got: frame.len(),
                });
            }
            self.written.push(frame.to_vec());
            Ok(())
        }
        fn rescan(&mut self) -> Result<(), ProviderError> {
            self.unplugged = false;
            Ok(())
        }
        fn restore(&mut self, _: &DeviceId) -> Result<(), ProviderError> {
            Ok(())
        }
        fn release(&mut self) {}
    }

    #[test]
    fn mock_provider_works_through_a_trait_object() {
        let mut p: Box<dyn Provider> = Box::new(Mock {
            written: vec![],
            unplugged: false,
        });
        let layout = Layout::generic_grid(2, 2);
        let dev = DeviceId("mock:0".into());
        let mut frame = crate::Frame::for_layout(&layout, Rgb::BLACK);
        frame.set(&layout, KeyId::Grid(1), Rgb::WHITE);
        p.write_frame(&dev, &layout, &frame).unwrap();
        assert!(matches!(
            p.write_frame(&dev, &layout, &frame[..3]),
            Err(ProviderError::FrameSize {
                expected: 4,
                got: 3
            })
        ));
        // The default `write_still` is `write_frame`: same checks, same errors.
        p.write_still(&dev, &layout, &frame).unwrap();
        assert!(matches!(
            p.write_still(&dev, &layout, &frame[..3]),
            Err(ProviderError::FrameSize {
                expected: 4,
                got: 3
            })
        ));
    }

    #[test]
    fn usb_match_applies_the_mask() {
        let m = UsbMatch {
            vid: 0x31E3,
            pid: 0x1400,
            pid_mask: 0xFFF0,
        };
        assert!(m.matches(0x31E3, 0x1400));
        assert!(m.matches(0x31E3, 0x140F));
        assert!(!m.matches(0x31E3, 0x1410));
        assert!(!m.matches(0x03EB, 0x1400));
    }

    #[test]
    fn device_info_json_roundtrip() {
        let info = DeviceInfo {
            id: DeviceId("wooting:1".into()),
            name: "Wooting 80HE".into(),
            usb: (0x31E3, 0x1400),
            serial: Some("ABC".into()),
            index: 0,
            layout: "wooting-80he-iso".into(),
            layout_status: LayoutStatus::Guessed,
            caps: Capabilities {
                lighting: Lighting::PerKey,
                max_fps: 60,
            },
        };
        let json = serde_json::to_string(&info).unwrap();
        assert_eq!(serde_json::from_str::<DeviceInfo>(&json).unwrap(), info);
        assert!(json.contains("\"wooting:1\""), "DeviceId is a bare string");
    }
}
