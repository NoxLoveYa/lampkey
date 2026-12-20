//! Shared by the switch screen tests (`switch_shots.rs`, `calibrate_shots.rs`): the real controller and window,
//! drawn off-screen, a recording daemon, a temp folder for Yours and a fixture list of switches. No OS window opens,
//! no input reaches the desktop and no keyboard is touched.
//!
//! A process can set the Slint platform once, so each test file has one `#[test]` and builds one [`Rig`].

#![allow(dead_code)]

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use catalog::Transport;
use gui::{
    Fetched, Fetcher, MainWindow, Model, PickRow, SwitchSetup, Switches,
    app::{App, Tag},
    client::Incoming,
    host::Host,
};
use led_core::{
    DeviceId,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, Event},
    ipc::Request,
    provider::{Capabilities, Lighting},
    switch_index::{Index, IndexEntry},
    switches::{Status, SwitchSetting},
};
use slint::{
    ComponentHandle, LogicalPosition, Model as _, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    SharedString,
    platform::{
        Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

pub const WIDTH: u32 = 1100;
pub const HEIGHT: u32 = 700;

pub static CLOCK_MS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static ADAPTER: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct OffScreen;

impl Platform for OffScreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        ADAPTER.with(|a| *a.borrow_mut() = Some(adapter.clone()));
        Ok(adapter)
    }

    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(CLOCK_MS.load(Ordering::Relaxed))
    }
}

fn adapter() -> Rc<MinimalSoftwareWindow> {
    ADAPTER.with(|a| a.borrow().clone().expect("a window was created"))
}

/// Runs the timers and animations 800 ms ahead.
pub fn settle() {
    for _ in 0..16 {
        CLOCK_MS.fetch_add(50, Ordering::Relaxed);
        slint::platform::update_timers_and_animations();
    }
}

pub fn shot(name: &str) {
    settle();
    let adapter = adapter();
    adapter.window().request_redraw();
    let size = adapter.size();
    let (width, height) = (size.width, size.height);
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
    let drew = adapter.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), width as usize);
    });
    assert!(drew, "{name}: nothing was drawn");
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target-shots");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(buffer.as_bytes()).unwrap();
}

/// `name-dark.png` and `name-light.png`.
pub fn shot_both(name: &str, model: &Model) {
    shot(&format!("{name}-dark"));
    model.set_dark(false);
    shot(&format!("{name}-light"));
    model.set_dark(true);
}

pub fn click(window: &MainWindow, at: (f32, f32)) {
    let position = LogicalPosition::new(at.0, at.1);
    let w = window.window();
    w.dispatch_event(WindowEvent::PointerMoved { position });
    w.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    w.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    settle();
}

pub fn press_text(window: &MainWindow, text: &str) {
    let text = SharedString::from(text);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

/// A key with Alt held, as the window gets it.
pub fn press_alt(window: &MainWindow, text: &str) {
    let alt = SharedString::from(slint::platform::Key::Alt);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: alt.clone() });
    press_text(window, text);
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text: alt });
}

pub fn key(k: slint::platform::Key) -> SharedString {
    SharedString::from(k)
}

/// A host that never opens a dialog: "Import…" gets the file the test set, "Export…" the path it set.
#[derive(Default)]
pub struct StubHost {
    pub pick: RefCell<Option<PathBuf>>,
    pub picks: Cell<usize>,
    pub save_to: RefCell<Option<PathBuf>>,
    /// The file names the save dialog was asked to suggest.
    pub suggested: RefCell<Vec<String>>,
    /// The OS setting "no animations", as the host tells it.
    pub reduced_motion: Cell<bool>,
}

impl Host for StubHost {
    fn pick_open(&self) -> Option<PathBuf> {
        self.picks.set(self.picks.get() + 1);
        self.pick.borrow_mut().take()
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        self.suggested.borrow_mut().push(name.to_owned());
        self.save_to.borrow_mut().take()
    }
    fn open_folder(&self, _: &std::path::Path) -> std::io::Result<()> {
        Ok(())
    }
    fn data_dir(&self) -> Option<PathBuf> {
        None
    }
    fn presets_dir(&self) -> Option<PathBuf> {
        None
    }
    fn open_url(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn autostart(&self) -> Option<bool> {
        None
    }
    fn set_autostart(&self, _: bool) -> std::io::Result<()> {
        Ok(())
    }
    fn reduced_motion(&self) -> bool {
        self.reduced_motion.get()
    }
    /// The test clock, so the slider pace is the same on every machine.
    fn monotonic_ms(&self) -> u64 {
        CLOCK_MS.load(Ordering::Relaxed)
    }
}

pub type Sent = Rc<RefCell<Vec<(Request, Tag)>>>;

pub const LIST_URL: &str = "https://example.test/index.json";

/// The list the app "ships": two Gateron switches without a measurement, one Wooting switch with one.
pub fn builtin_index() -> Index {
    let entry = |id: &str, name: &str, maker: &str, gains, status, n| IndexEntry {
        id: id.into(),
        name: name.into(),
        maker: maker.into(),
        housing: String::new(),
        wootility: None,
        gains,
        status,
        n,
    };
    Index::new(
        "2026-12-20T10:12:00Z".into(),
        "a".repeat(40),
        vec![
            entry(
                "gateron/magnetic-jade",
                "Magnetic Jade",
                "Gateron",
                None,
                Status::Unmeasured,
                0,
            ),
            entry(
                "gateron/magnetic-jade-pro",
                "Magnetic Jade Pro",
                "Gateron",
                None,
                Status::Unmeasured,
                0,
            ),
            entry(
                "wooting/lekker-l60",
                "Lekker L60",
                "Wooting",
                Some([1.0, 0.94, 0.9]),
                Status::Unverified,
                1,
            ),
        ],
    )
}

pub struct Rig {
    pub window: MainWindow,
    pub app: Rc<App>,
    pub sent: Sent,
    pub host: Rc<StubHost>,
    pub yours: PathBuf,
    pub cache: PathBuf,
    pub dir: tempfile::TempDir,
    /// What the fetch worker posted; [`Rig::deliver`] hands it to the app like the UI thread would.
    pub posted: Arc<Mutex<Vec<Fetched>>>,
    /// `Switches.available` of the window before `enable_switches` ran.
    pub available_before: bool,
}

pub fn device(
    id: &str,
    name: &str,
    status: DeviceStatus,
    switch: Option<SwitchSetting>,
) -> DeviceEntry {
    DeviceEntry {
        id: DeviceId(id.into()),
        provider: "wooting-rgb".into(),
        name: name.into(),
        usb: (0x31E3, 0x1312),
        status,
        layout: Some(DeviceLayout {
            id: "sample-60-ansi".into(),
            status: led_core::LayoutStatus::Exact,
            verified: true,
            choices: Vec::new(),
        }),
        caps: Some(Capabilities {
            lighting: Lighting::PerKey,
            max_fps: 60,
        }),
        sdk_offer: None,
        switch: switch.map(Arc::new),
    }
}

impl Rig {
    /// `online`: what the list download talks to; `None` for a GUI without the network.
    pub fn new(online: Option<Arc<dyn Transport + Send + Sync>>) -> Self {
        slint::platform::set_platform(Box::new(OffScreen)).expect("first platform of the process");
        let window = MainWindow::new().unwrap();
        window.set_custom_frame(true);
        window.show().unwrap();
        adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));

        let dir = tempfile::tempdir().unwrap();
        let yours = dir.path().join("switches");
        let cache = dir.path().join("cache").join("index.json");
        let sent: Sent = Rc::default();
        let recorder = sent.clone();
        let host = Rc::new(StubHost::default());
        let app = App::new(
            &window,
            Rc::new(move |request, tag| recorder.borrow_mut().push((request, tag))),
            host.clone(),
        );
        let posted: Arc<Mutex<Vec<Fetched>>> = Arc::default();
        let queue = posted.clone();
        let available_before = window.global::<Switches>().get_available();
        app.enable_switches(SwitchSetup {
            yours: yours.clone(),
            cache: cache.clone(),
            builtin: builtin_index(),
            online: online.map(|transport| Fetcher {
                transport,
                url: LIST_URL.into(),
                // On the spot: the worker's answer waits in `posted` until the test hands it over.
                spawn: Box::new(|work| work()),
                post: Arc::new(move |fetched| queue.lock().unwrap().push(fetched)),
            }),
        });
        sent.borrow_mut().clear();
        Self {
            window,
            app,
            sent,
            host,
            yours,
            cache,
            dir,
            posted,
            available_before,
        }
    }

    /// The answers the worker posted, handed to the app (as `invoke_from_event_loop` would).
    pub fn deliver(&self) -> usize {
        let answers = std::mem::take(&mut *self.posted.lock().unwrap());
        let n = answers.len();
        for answer in answers {
            self.app.switch_list_fetched(answer);
        }
        settle();
        n
    }

    pub fn model(&self) -> Model<'_> {
        self.window.global::<Model>()
    }

    pub fn sw(&self) -> Switches<'_> {
        self.window.global::<Switches>()
    }

    pub fn set_device(&self, entry: DeviceEntry) {
        self.app
            .handle(Incoming::Event(Event::DeviceChanged(entry)));
        settle();
    }

    /// Everything the screens asked of the daemon since the last call that is not Lighting's own reads (layout,
    /// colours of the keyboard it draws).
    pub fn take_all(&self) -> Vec<(Request, Tag)> {
        std::mem::take(&mut *self.sent.borrow_mut())
            .into_iter()
            .filter(|(_, tag)| {
                matches!(
                    tag,
                    Tag::SetSwitch(_)
                        | Tag::SwitchLayout(_)
                        | Tag::CalLayout(_)
                        | Tag::CalShow(_)
                        | Tag::CalEnd(_)
                )
            })
            .collect()
    }

    /// What the switch screens asked of the daemon; Lighting's own reads (layout, colours) are not theirs.
    pub fn take(&self) -> Vec<(Request, Tag)> {
        self.take_all()
            .into_iter()
            .filter(|(_, tag)| matches!(tag, Tag::SetSwitch(_) | Tag::SwitchLayout(_)))
            .collect()
    }

    /// The one `SetSwitch` that was sent, with its tag; replies `Ok`.
    pub fn sent_switch(&self, device: &str) -> Option<SwitchSetting> {
        let mut sent = self.take();
        assert_eq!(sent.len(), 1, "exactly one request: {sent:?}");
        let (request, tag) = sent.remove(0);
        let Request::SetSwitch { device: d, switch } = request else {
            panic!("not a SetSwitch: {request:?}");
        };
        assert_eq!(d.0, device);
        assert_eq!(tag, Tag::SetSwitch(d));
        self.app
            .handle(Incoming::Reply(tag, led_core::ipc::Response::Ok));
        switch
    }

    pub fn titles(&self) -> Vec<String> {
        self.sw()
            .get_rows()
            .iter()
            .map(|r| r.title.to_string())
            .collect()
    }

    pub fn row_of(&self, id: &str) -> PickRow {
        self.sw()
            .get_rows()
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("no row {id}: {:?}", self.titles()))
    }
}

/// Where the switch select of the first keyboard is in the 1100 x 700 window (custom frame, Devices screen).
pub const SELECT_AT: (f32, f32) = (792.0, 270.0);
