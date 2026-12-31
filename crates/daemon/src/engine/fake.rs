//! A scripted provider for tests: boards that plug and unplug, and a record of every write.

use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
        mpsc::Sender,
    },
    time::{Duration, Instant},
};

use super::{EngineConfig, EngineHandle, Host, Retry};
use led_core::{
    Answered, BoardProfile, Brand, DeviceId, DeviceInfo, FnInterface, FnLayer, HidAsking, HidBoard,
    HidBus, KeyDef, KeyId, KeyInterface, KeyMap, KeySetup, Layout, LayoutStatus, LayoutVariant,
    Layouts, LightHid, Pending, Provider, ProviderError, RefusedBoard, Rgb, Settings, VendorHid,
    provider::{Capabilities, LibraryRef, Lighting, ProviderFactory, UsbMatch},
};
use platform::{
    raw_input::KeyNeeds,
    tray::{Notice, TrayModel},
};
use sha2::{Digest, Sha256};

pub const VID: u16 = 0xF00D;
pub const PID: u16 = 0x0100;

/// A second model, for tests with two kinds of board.
pub const OTHER_PID: u16 = 0x0200;

static MATCHES: [UsbMatch; 2] = [
    UsbMatch {
        vid: VID,
        pid: PID,
        pid_mask: 0xFFF0,
    },
    UsbMatch {
        vid: VID,
        pid: OTHER_PID,
        pid_mask: 0xFFF0,
    },
];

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
            })
            .collect(),
        size: [keys.len() as f32, 1.0],
    }
}

/// A three-row letter block with Tab, Caps Lock, Shift and Space: `cal_blocks` finds nine cells on it.
pub fn qwerty_layout() -> Layout {
    use KeyId::*;
    let mut keys: Vec<KeyDef> = Vec::new();
    let mut row = |y: f32, x0: f32, ids: &[KeyId]| {
        for (i, &id) in ids.iter().enumerate() {
            let matrix = (y as u8, keys.len() as u8);
            keys.push(KeyDef {
                id,
                label: id.to_string(),
                rect: [x0 + i as f32, y, 1.0, 1.0],
                matrix,
            });
        }
    };
    row(1.0, 0.0, &[Tab]);
    row(
        1.0,
        1.5,
        &[KeyQ, KeyW, KeyE, KeyR, KeyT, KeyY, KeyU, KeyI, KeyO, KeyP],
    );
    row(2.0, 0.0, &[CapsLock]);
    row(
        2.0,
        1.75,
        &[KeyA, KeyS, KeyD, KeyF, KeyG, KeyH, KeyJ, KeyK, KeyL],
    );
    row(3.0, 0.0, &[ShiftLeft]);
    row(
        3.0,
        2.25,
        &[KeyZ, KeyX, KeyC, KeyV, KeyB, KeyN, KeyM, Comma, Period],
    );
    row(4.0, 4.0, &[Space]);
    let mut layout = layout("qwerty", LayoutVariant::Ansi, &[]);
    layout.size = [12.0, 5.0];
    layout.keys = keys;
    layout
}

/// A catalog that offers the fake SDK (built for this OS) for the fake boards; `entry_sha256` is the hash of the
/// library file the engine may adopt or load.
pub fn catalog_with_fake_sdk(entry_sha256: &str) -> catalog::Catalog {
    catalog::Catalog {
        schema: catalog::SCHEMA,
        serial: 1,
        providers: vec![catalog::ProviderEntry {
            id: "fake-rgb".into(),
            name: "Fake RGB SDK".into(),
            vendor: "Fakery".into(),
            license: "MIT".into(),
            license_url: "https://example.com/license".into(),
            source_url: "https://example.com/source".into(),
            usb: vec![catalog::CatalogMatch {
                vid: VID,
                pid: PID,
                pid_mask: 0xFFF0,
            }],
            requires: None,
            artifacts: vec![catalog::Artifact {
                os: std::env::consts::OS.into(),
                arch: std::env::consts::ARCH.into(),
                version: "1.0.0".into(),
                kind: "download".into(),
                url: "https://example.com/fake-rgb.zip".into(),
                sha256: "ab".repeat(32),
                size: 1000,
                entry: "fake.dll".into(),
                entry_sha256: entry_sha256.into(),
                authenticode_subject: None,
                min_app_version: None,
            }],
        }],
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
    /// Frames per second the board takes.
    pub max_fps: u16,
    /// Listed as left alone, with this as why.
    pub refused: Option<&'static str>,
    /// What [`Provider::matrix`] says of it.
    pub matrix: Option<(u8, u8)>,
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
            max_fps: 60,
            refused: None,
            matrix: None,
        }
    }

    pub fn id(&self) -> DeviceId {
        DeviceId(format!("fake:{}", self.key))
    }
}

#[derive(Debug, Clone)]
pub struct Write {
    pub device: DeviceId,
    pub layout: String,
    pub colors: Vec<Rgb>,
    /// Came in through `write_still`.
    pub still: bool,
    pub at: Instant,
}

/// The same write, whenever it was made.
impl PartialEq for Write {
    fn eq(&self, other: &Self) -> bool {
        let parts = |w: &Self| {
            (
                w.device.clone(),
                w.layout.clone(),
                w.colors.clone(),
                w.still,
            )
        };
        parts(self) == parts(other)
    }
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
    /// The next write of a frame with no light fails in the same way.
    pub drop_dark: bool,
    /// Providers dropped: the library would be unmapped each time.
    pub dropped: u32,
    /// Times the provider was told to forget what it had sent.
    pub forgotten: u32,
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
}

/// The fake brand's layout files are the ones the test put in the state.
impl Layouts for Fake {
    fn get(&self, id: &str) -> Option<Layout> {
        self.state().layouts.iter().find(|l| l.id == id).cloned()
    }

    fn each(&self, visit: &mut dyn FnMut(&Layout)) {
        self.state().layouts.iter().for_each(visit);
    }
}

pub struct FakeProvider {
    fake: Fake,
    /// The library file, held open without share-delete like a loaded DLL: it cannot be renamed or deleted while the
    /// provider lives.
    _library: Option<File>,
}

impl Drop for FakeProvider {
    // Like the real SDK wrapper: dropping lets go of the SDK, once, whether or not elease ran before.
    fn drop(&mut self) {
        let mut state = self.fake.state();
        state.dropped += 1;
        if !state.closed {
            state.released += 1;
            state.closed = true;
        }
    }
}

impl Provider for FakeProvider {
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError> {
        let mut state = self.fake.state();
        state.closed = false;
        Ok(state
            .boards
            .iter()
            .filter(|b| b.visible && b.refused.is_none())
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
                    max_fps: b.max_fps,
                },
            })
            .collect())
    }

    fn refused(&self) -> Vec<RefusedBoard> {
        let state = self.fake.state();
        let shown = state.boards.iter().filter(|b| b.visible);
        shown
            .filter_map(|b| {
                Some(RefusedBoard {
                    id: b.id(),
                    name: format!("Fake {}", b.key),
                    usb: (VID, b.pid),
                    why: b.refused?.into(),
                })
            })
            .collect()
    }

    fn matrix(&self, dev: &DeviceId) -> Option<(u8, u8)> {
        let state = self.fake.state();
        state.boards.iter().find(|b| &b.id() == dev)?.matrix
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

    fn forget_sent(&mut self) {
        self.fake.state().forgotten += 1;
    }

    fn rescan(&mut self) -> Result<(), ProviderError> {
        let mut state = self.fake.state();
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
        let mut state = self.fake.state();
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
        let mut state = self.fake.state();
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
        let mut state = self.fake.state();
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
        if state.drop_dark && frame.iter().all(|&c| c == Rgb::default()) {
            state.drop_dark = false;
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
            at: Instant::now(),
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
    let brands: &'static [Brand] = Box::leak(Box::new([Brand {
        id: "fake",
        factory,
        layouts: Box::leak(Box::new(fake.clone())),
    }]));
    let mut config = EngineConfig {
        brands,
        hid: &NoHid,
        devices_file: None,
        profiles_dir: None,
        settings_file: None,
        providers_dir: None,
        catalog: catalog::embedded().clone(),
        retry: Retry {
            delay: Duration::from_millis(2),
            max: 20,
        },
        calibration_idle: super::CALIBRATION_IDLE,
        held_check: super::HELD_CHECK,
        sleep_unit: super::SLEEP_UNIT,
        renderer: super::test_renderer::renderer,
        host: Arc::new(NoHost),
    };
    tweak(&mut config);
    (EngineHandle::spawn(config).unwrap(), factory)
}

/// A bus with no keyboard on it: the fake brand drives its boards itself.
pub struct NoHid;

impl HidBus for NoHid {
    fn boards(&self, _: &LightHid) -> io::Result<Vec<HidBoard>> {
        Ok(Vec::new())
    }

    fn still_there(&self, _: &LightHid, _: &HidBoard) -> io::Result<bool> {
        Ok(false)
    }

    fn open(&self, _: &LightHid, _: &HidBoard) -> io::Result<HidAsking> {
        Err(io::ErrorKind::NotFound.into())
    }
}

/// A host with no tray, no keyboard hook and no logger.
pub struct NoHost;

impl Host for NoHost {}

/// A host that records what the engine asked of it.
#[derive(Default)]
pub struct RecordingHost {
    /// Each time Raw Input was registered (`true`) or removed.
    pub input: Mutex<Vec<bool>>,
    /// What was asked for last.
    pub needs: Mutex<KeyNeeds>,
    pub held_checks: Mutex<usize>,
    /// How often the engine asked to be told anew where `Fn` is held.
    pub fn_retold: AtomicUsize,
    pub fine_timer: Mutex<Vec<bool>>,
    pub tray: Mutex<Vec<TrayModel>>,
    pub settings: Mutex<Vec<Settings>>,
    pub caps: AtomicBool,
    /// How long ago the mouse moved, whenever it is asked.
    pub idle: Mutex<Option<Duration>>,
    pub idle_asked: Mutex<usize>,
    /// The `Fn` layer the boards tell, and the USB ids they were asked at.
    pub fn_layer: Mutex<FnLayer>,
    pub fn_asked: Mutex<Vec<(u16, u16)>>,
    /// What the keys do, without `Fn` and with it, and the profile the boards are on.
    pub key_map: Mutex<KeyMap>,
    pub fn_map: Mutex<KeyMap>,
    pub profile: AtomicU32,
    /// What the profile is called.
    pub profile_name: Mutex<String>,
    /// The boards give what their profile is, but no key map.
    pub no_key_map: AtomicBool,
    /// A part of what the boards are asked for fails each time.
    pub part_missed: AtomicBool,
    /// What the boards were asked for the labels: `true` for the keys, `false` for the profile.
    pub labels_asked: Mutex<Vec<bool>>,
    /// Those of the keys that asked for the rest of the profile too.
    pub full_reads: AtomicUsize,
    /// Those of them that wait for [`Self::finish_labels`].
    pub labels_waiting: Mutex<Vec<LabelQuestion>>,
    /// For each of them, in the order they were asked: whether it was called off.
    pub labels_off: Mutex<Vec<Arc<AtomicBool>>>,
    /// No question for the labels can be sent.
    pub labels_unsent: AtomicBool,
    /// The boards do not answer by themselves: each question is kept in `fn_waiting`.
    pub fn_slow: AtomicBool,
    pub fn_waiting: Mutex<Vec<Question>>,
    /// How many questions about Caps Lock still get the answer from before `caps` changed: Windows is late.
    pub caps_late: AtomicUsize,
    pub notices: Mutex<Vec<Notice>>,
}

/// A question for the labels that a test has yet to end: with the answer read as it was asked, or without one.
pub type LabelQuestion = Box<dyn FnOnce(bool) + Send>;

impl RecordingHost {
    /// The boards answer what they were asked for the labels, or let it end without an answer.
    pub fn finish_labels(&self, answers: bool) {
        let waiting = std::mem::take(&mut *self.labels_waiting.lock().unwrap());
        waiting.into_iter().for_each(|finish| finish(answers));
    }

    /// What the board tells of its keys as it is asked, without the rest of its profile.
    fn key_setup(&self) -> KeySetup {
        self.labels_asked.lock().unwrap().push(true);
        let keys = self.key_map.lock().unwrap().clone();
        let with_fn = self.fn_map.lock().unwrap().clone();
        KeySetup {
            profile: self.profile.load(Ordering::SeqCst),
            keys: (!self.no_key_map.load(Ordering::SeqCst)).then_some((keys, with_fn)),
            details: None,
            missed: self.part_missed.load(Ordering::SeqCst),
        }
    }

    fn keep_question<T: Send + 'static>(&self, value: T, answered: Answered) -> Pending<T> {
        let (answer, called_off, pending) = Pending::channel();
        self.labels_off.lock().unwrap().push(called_off);
        let finish = move |answers: bool| {
            if answers {
                // Nobody waits for one that was called off.
                let _ = answer.send(value);
            }
            drop(answer);
            answered();
        };
        self.labels_waiting.lock().unwrap().push(Box::new(finish));
        pending
    }
}

/// A question about the `Fn` layer that a test has yet to answer.
pub struct Question {
    pub answer: Sender<FnLayer>,
    pub called_off: Arc<AtomicBool>,
    pub answered: Answered,
}

impl Host for RecordingHost {
    fn input_needs(&self, needs: KeyNeeds) {
        *self.needs.lock().unwrap() = needs;
        let mut input = self.input.lock().unwrap();
        if input.last().copied().unwrap_or(false) != needs.any() {
            input.push(needs.any());
        }
    }

    fn check_held_keys(&self) {
        *self.held_checks.lock().unwrap() += 1;
    }

    fn tell_fn_anew(&self) {
        self.fn_retold.fetch_add(1, Ordering::SeqCst);
    }

    fn caps_lock(&self) -> bool {
        let late = self
            .caps_late
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        self.caps.load(Ordering::SeqCst) != late
    }

    fn idle(&self) -> Option<Duration> {
        *self.idle_asked.lock().unwrap() += 1;
        *self.idle.lock().unwrap()
    }

    fn read_fn_layer(
        &self,
        usb: (u16, u16),
        _: FnInterface,
        answered: Answered,
    ) -> Option<Pending<FnLayer>> {
        self.fn_asked.lock().unwrap().push(usb);
        let (answer, called_off, pending) = Pending::channel();
        if self.fn_slow.load(Ordering::SeqCst) {
            self.fn_waiting.lock().unwrap().push(Question {
                answer,
                called_off,
                answered,
            });
        } else {
            answer.send(self.fn_layer.lock().unwrap().clone()).unwrap();
            answered();
        }
        Some(pending)
    }

    fn read_keys(
        &self,
        _: (u16, u16),
        _: FnInterface,
        answered: Answered,
    ) -> Option<Pending<KeySetup>> {
        if self.labels_unsent.load(Ordering::SeqCst) {
            return None;
        }
        self.full_reads.fetch_add(1, Ordering::SeqCst);
        let mut setup = self.key_setup();
        setup.details = Some(BoardProfile {
            id: setup.profile,
            name: self.profile_name.lock().unwrap().clone(),
            ..BoardProfile::default()
        });
        Some(self.keep_question(setup, answered))
    }

    fn read_maps(
        &self,
        _: (u16, u16),
        _: FnInterface,
        answered: Answered,
    ) -> Option<Pending<KeySetup>> {
        if self.labels_unsent.load(Ordering::SeqCst) {
            return None;
        }
        let setup = self.key_setup();
        Some(self.keep_question(setup, answered))
    }

    fn read_profile(
        &self,
        _: (u16, u16),
        _: FnInterface,
        answered: Answered,
    ) -> Option<Pending<u32>> {
        if self.labels_unsent.load(Ordering::SeqCst) {
            return None;
        }
        self.labels_asked.lock().unwrap().push(false);
        let profile = self.profile.load(Ordering::SeqCst);
        Some(self.keep_question(profile, answered))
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

    fn notify(&self, notice: Notice) {
        self.notices.lock().unwrap().push(notice);
    }
}

pub struct FakeFactory {
    pub fake: Fake,
    pub installed: AtomicBool,
    /// Loads like the real factory: no `library_override`, the file `installed.json` names is hashed and kept open
    /// while the provider lives. Set before the first USB event.
    pub from_install: AtomicBool,
    /// A brand with no vendor library, like one driven straight over HID: it loads with none. Set before the first
    /// USB event.
    pub no_library: AtomicBool,
    /// The boards can be asked for their `Fn` layer.
    pub tells_fn: AtomicBool,
}

impl FakeFactory {
    /// A factory the engine can hold as `&'static`: it is leaked, which is fine in a test process.
    pub fn leak(fake: Fake, installed: bool) -> &'static FakeFactory {
        Box::leak(Box::new(FakeFactory {
            fake,
            installed: AtomicBool::new(installed),
            from_install: AtomicBool::new(false),
            no_library: AtomicBool::new(false),
            tells_fn: AtomicBool::new(false),
        }))
    }
}

/// What the real factory does before it loads: the file must exist, be readable and have the entry's SHA-256. The
/// handle stays open (no write or delete by others) like the mapped library does.
fn open_checked(lib: &LibraryRef) -> Result<File, ProviderError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ
    }
    let mut file = match options.open(&lib.path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ProviderError::NotInstalled);
        }
        Err(e) => return Err(ProviderError::LoadFailed(e.to_string())),
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    if digest.eq_ignore_ascii_case(&lib.sha256) {
        Ok(file)
    } else {
        Err(ProviderError::LoadFailed(format!(
            "{} has SHA-256 {digest}, expected {}",
            lib.path.display(),
            lib.sha256
        )))
    }
}

impl ProviderFactory for FakeFactory {
    fn id(&self) -> &'static str {
        "fake-rgb"
    }

    fn name(&self) -> &'static str {
        "Fake"
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        &MATCHES
    }

    fn library_override(&self) -> Option<LibraryRef> {
        if self.from_install.load(Ordering::SeqCst) || self.no_library.load(Ordering::SeqCst) {
            return None;
        }
        Some(LibraryRef {
            path: PathBuf::from("fake.dll"),
            sha256: String::new(),
        })
    }

    fn key_interface(&self) -> Option<KeyInterface> {
        Some(KeyInterface {
            usage_page: 0xFF00,
            keys_down: |_, _| None,
        })
    }

    fn fn_interface(&self) -> Option<FnInterface> {
        self.tells_fn.load(Ordering::SeqCst).then_some(FnInterface {
            hid: VendorHid {
                usage_page: 0xFF00,
                usage: 1,
                input_report: 16,
                feature_report: 8,
                boards: &[],
            },
            read: |_| Ok(FnLayer::new()),
            read_keys: |_| Ok(KeySetup::default()),
            read_maps: |_| Ok(KeySetup::default()),
            read_profile: |_| Ok(0),
        })
    }

    /// The low nibble is the gamepad-mode variant of the same model.
    fn base_usb(&self, vid: u16, pid: u16) -> (u16, u16) {
        (vid, pid & 0xFFF0)
    }

    fn load(
        &self,
        lib: Option<&LibraryRef>,
        _: &'static dyn HidBus,
    ) -> Result<Box<dyn Provider>, ProviderError> {
        if !self.installed.load(Ordering::SeqCst) {
            return Err(ProviderError::NotInstalled);
        }
        let library = if self.no_library.load(Ordering::SeqCst) {
            None
        } else {
            let lib = lib.ok_or(ProviderError::NotInstalled)?;
            if self.from_install.load(Ordering::SeqCst) {
                Some(open_checked(lib)?)
            } else {
                None
            }
        };
        Ok(Box::new(FakeProvider {
            fake: self.fake.clone(),
            _library: library,
        }))
    }
}
