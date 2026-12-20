//! A scripted provider for tests: boards that plug and unplug, and a record of every write.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use super::{EngineConfig, EngineHandle, Host, Retry};
use led_core::{
    DeviceId, DeviceInfo, KeyDef, KeyId, Layout, LayoutStatus, LayoutVariant, Provider,
    ProviderError, Rgb, Settings,
    provider::{Capabilities, LayoutChoice, Lighting, ProviderFactory, UsbMatch},
};
use platform::tray::TrayModel;

pub const VID: u16 = 0xF00D;
pub const PID: u16 = 0x0100;

static MATCHES: [UsbMatch; 1] = [UsbMatch {
    vid: VID,
    pid: 0x0100,
    pid_mask: 0xFFF0,
}];

pub fn layout(id: &str, variant: LayoutVariant, keys: &[KeyId]) -> Layout {
    Layout {
        id: id.into(),
        name: id.to_uppercase(),
        model: "Fake".into(),
        variant,
        verified: true,
        keys: keys
            .iter()
            .enumerate()
            .map(|(i, &id)| KeyDef {
                id,
                label: id.to_string(),
                rect: [i as f32, 0.0, 1.0, 1.0],
                matrix: (0, i as u8),
                extra_leds: Vec::new(),
            })
            .collect(),
        size: [keys.len() as f32, 1.0],
    }
}

/// ANSI (4 keys), ISO (5 keys: one more), JIS (6 keys).
pub fn standard_layouts() -> Vec<Layout> {
    use KeyId::*;
    vec![
        layout("ansi", LayoutVariant::Ansi, &[KeyA, KeyZ, Enter, Space]),
        layout(
            "iso",
            LayoutVariant::Iso,
            &[KeyA, KeyZ, Enter, IntlBackslash, Space],
        ),
        layout(
            "jis",
            LayoutVariant::Jis,
            &[KeyA, KeyZ, Enter, IntlYen, IntlRo, Space],
        ),
    ]
}

pub struct FakeBoard {
    pub key: &'static str,
    pub pid: u16,
    pub serial: Option<&'static str>,
    pub index: u32,
    /// Detected layout id and how sure the provider is.
    pub layout: &'static str,
    pub layout_status: LayoutStatus,
    /// Connected to USB: writes work.
    pub plugged: bool,
    /// Listed by the SDK. Follows `plugged` at the next rescan.
    pub visible: bool,
    /// Rescans that still leave a newly plugged board unlisted.
    pub lag: u32,
}

impl FakeBoard {
    pub fn new(key: &'static str, layout: &'static str, status: LayoutStatus) -> Self {
        Self {
            key,
            pid: PID,
            serial: Some(key),
            index: 0,
            layout,
            layout_status: status,
            plugged: false,
            visible: false,
            lag: 0,
        }
    }

    pub fn id(&self) -> DeviceId {
        DeviceId(format!("fake:{}", self.key))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub device: DeviceId,
    pub layout: String,
    pub colors: Vec<Rgb>,
    /// Came in through `write_still`.
    pub still: bool,
}

#[derive(Default)]
pub struct FakeState {
    pub boards: Vec<FakeBoard>,
    pub layouts: Vec<Layout>,
    pub writes: Vec<Write>,
    pub released: u32,
    /// Boards handed back one by one (`restore`).
    pub restored: Vec<DeviceId>,
    /// Set by `release`, like the real SDK closing every handle: no board is listed or writable until the next
    /// `devices()` or `rescan()`.
    pub closed: bool,
    pub rescans: u32,
    /// Makes every write fail with this SDK error.
    pub write_error: Option<String>,
    /// The next writes fail with `Disconnected` although the board is plugged in (a USB glitch).
    pub drop_writes: u32,
}

/// The test's view of the provider the engine drives.
#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<FakeState>>);

impl Fake {
    pub fn new(boards: Vec<FakeBoard>) -> Self {
        let fake = Self::default();
        {
            let mut state = fake.state();
            state.boards = boards;
            state.layouts = standard_layouts();
        }
        fake
    }

    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Plugs or unplugs a board. The SDK notices at the next rescan (or its next failed write).
    pub fn set_plugged(&self, key: &str, plugged: bool) {
        let mut state = self.state();
        let board = state.boards.iter_mut().find(|b| b.key == key).unwrap();
        board.plugged = plugged;
    }

    pub fn writes_to(&self, key: &str) -> Vec<Write> {
        let id = DeviceId(format!("fake:{key}"));
        self.state()
            .writes
            .iter()
            .filter(|w| w.device == id)
            .cloned()
            .collect()
    }

    pub fn last_write(&self, key: &str) -> Option<Write> {
        self.writes_to(key).pop()
    }

    pub fn provider(&self) -> FakeProvider {
        FakeProvider(self.clone())
    }
}

pub struct FakeProvider(Fake);

impl Provider for FakeProvider {
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError> {
        let mut state = self.0.state();
        state.closed = false;
        Ok(state
            .boards
            .iter()
            .filter(|b| b.visible)
            .map(|b| DeviceInfo {
                id: b.id(),
                name: format!("Fake {}", b.key),
                usb: (VID, b.pid),
                serial: b.serial.map(str::to_owned),
                index: b.index,
                layout: b.layout.into(),
                layout_status: b.layout_status,
                caps: Capabilities {
                    lighting: Lighting::PerKey,
                    max_fps: 60,
                },
            })
            .collect())
    }

    fn layout(&self, id: &str) -> Option<Layout> {
        self.0.state().layouts.iter().find(|l| l.id == id).cloned()
    }

    fn layout_choices(&self, _: &DeviceId) -> Vec<LayoutChoice> {
        self.0
            .state()
            .layouts
            .iter()
            .map(|l| LayoutChoice {
                id: l.id.clone(),
                name: l.name.clone(),
                variant: l.variant,
                verified: l.verified,
            })
            .collect()
    }

    fn write_frame(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        self.record(dev, layout, frame, false)
    }

    fn write_still(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        self.record(dev, layout, frame, true)
    }

    fn rescan(&mut self) -> Result<(), ProviderError> {
        let mut state = self.0.state();
        state.rescans += 1;
        state.closed = false;
        for board in &mut state.boards {
            if !board.plugged {
                board.visible = false;
            } else if board.lag > 0 {
                board.lag -= 1;
            } else {
                board.visible = true;
            }
        }
        Ok(())
    }

    fn restore(&mut self, dev: &DeviceId) -> Result<(), ProviderError> {
        let mut state = self.0.state();
        match state.boards.iter().find(|b| &b.id() == dev) {
            Some(_) if state.closed => return Err(ProviderError::UnknownDevice(dev.clone())),
            None => return Err(ProviderError::UnknownDevice(dev.clone())),
            Some(b) if !b.plugged => return Err(ProviderError::Disconnected),
            Some(_) => {}
        }
        state.restored.push(dev.clone());
        Ok(())
    }

    fn release(&mut self) {
        let mut state = self.0.state();
        state.released += 1;
        state.closed = true;
    }
}

impl FakeProvider {
    fn record(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
        still: bool,
    ) -> Result<(), ProviderError> {
        let mut state = self.0.state();
        let board = state.boards.iter().find(|b| &b.id() == dev);
        match board {
            None => return Err(ProviderError::UnknownDevice(dev.clone())),
            Some(_) if state.closed => return Err(ProviderError::UnknownDevice(dev.clone())),
            Some(b) if !b.plugged => return Err(ProviderError::Disconnected),
            Some(_) => {}
        }
        if state.drop_writes > 0 {
            state.drop_writes -= 1;
            return Err(ProviderError::Disconnected);
        }
        if let Some(message) = &state.write_error {
            return Err(ProviderError::Sdk(message.clone()));
        }
        if frame.len() != layout.keys.len() {
            return Err(ProviderError::FrameSize {
                expected: layout.keys.len(),
                got: frame.len(),
            });
        }
        state.writes.push(Write {
            device: dev.clone(),
            layout: layout.id.clone(),
            colors: frame.to_vec(),
            still,
        });
        Ok(())
    }
}

/// Starts an engine over a fake provider. `installed: false` makes the SDK load fail with `NotInstalled`.
pub fn spawn_engine(
    fake: &Fake,
    installed: bool,
    devices_file: Option<PathBuf>,
) -> (EngineHandle, &'static FakeFactory) {
    spawn_engine_with(fake, installed, |config| config.devices_file = devices_file)
}

/// Like [`spawn_engine`], with `tweak` run on the config first (profile folder, host...). The profile and settings
/// files default to none, so the profile lives in memory; the renderer is the test one.
pub fn spawn_engine_with(
    fake: &Fake,
    installed: bool,
    tweak: impl FnOnce(&mut EngineConfig),
) -> (EngineHandle, &'static FakeFactory) {
    let factory = FakeFactory::leak(fake.clone(), installed);
    let factories: &'static [&'static dyn ProviderFactory] =
        Box::leak(Box::new([factory as &'static dyn ProviderFactory]));
    let mut config = EngineConfig {
        factories,
        devices_file: None,
        profiles_dir: None,
        settings_file: None,
        retry: Retry {
            delay: Duration::from_millis(2),
            max: 20,
        },
        renderer: super::test_renderer::renderer,
        host: Arc::new(NoHost),
    };
    tweak(&mut config);
    (EngineHandle::spawn(config).unwrap(), factory)
}

/// A host with no tray, no keyboard hook and no logger.
pub struct NoHost;

impl Host for NoHost {}

/// A host that records what the engine asked of it.
#[derive(Default)]
pub struct RecordingHost {
    pub input: Mutex<Vec<bool>>,
    pub input_resets: Mutex<usize>,
    pub fine_timer: Mutex<Vec<bool>>,
    pub tray: Mutex<Vec<TrayModel>>,
    pub settings: Mutex<Vec<Settings>>,
}

impl Host for RecordingHost {
    fn input_registered(&self, on: bool) {
        self.input.lock().unwrap().push(on);
    }

    fn input_reset(&self) {
        *self.input_resets.lock().unwrap() += 1;
    }

    fn fine_timer(&self, on: bool) {
        self.fine_timer.lock().unwrap().push(on);
    }

    fn tray(&self, model: TrayModel) {
        self.tray.lock().unwrap().push(model);
    }

    fn settings(&self, settings: &Settings) {
        self.settings.lock().unwrap().push(settings.clone());
    }
}

pub struct FakeFactory {
    pub fake: Fake,
    pub installed: AtomicBool,
}

impl FakeFactory {
    /// A factory the engine can hold as `&'static`: it is leaked, which is fine in a test process.
    pub fn leak(fake: Fake, installed: bool) -> &'static FakeFactory {
        Box::leak(Box::new(FakeFactory {
            fake,
            installed: AtomicBool::new(installed),
        }))
    }
}

impl ProviderFactory for FakeFactory {
    fn id(&self) -> &'static str {
        "fake-rgb"
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        &MATCHES
    }

    fn library_path(&self) -> Option<PathBuf> {
        Some(PathBuf::from("fake.dll"))
    }

    /// The low nibble is the gamepad-mode variant of the same model.
    fn base_usb(&self, vid: u16, pid: u16) -> (u16, u16) {
        (vid, pid & 0xFFF0)
    }

    fn load(&self, _: &Path) -> Result<Box<dyn Provider>, ProviderError> {
        if self.installed.load(Ordering::SeqCst) {
            Ok(Box::new(self.fake.provider()))
        } else {
            Err(ProviderError::NotInstalled)
        }
    }
}
