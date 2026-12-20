//! Off-screen run of the whole GUI: a Slint platform with the software renderer and no OS window, so nothing
//! is shown, focused or clicked on the desktop. Input goes in through `Window::dispatch_event`, the daemon is
//! a recording fake, and every screen is written to `crates/gui/target-shots/*.png` for a look.
//!
//! One `#[test]` only: a process can set the Slint platform once.

use std::{
    cell::{Cell, RefCell},
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use gui::{
    CheckPhase, LayerKind, MainWindow, Model, PresetsModel, Prompt, Screen, Tool,
    app::{App, Tag},
    client::Incoming,
    host::Host,
    sample,
};
use led_core::{
    DeviceId, EffectKind, EffectSpec, Frame, KeyId, Layer, Layout, LayoutStatus, LayoutVariant,
    Profile, ProfileId, Rgb, Settings,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, Event, LayoutCheckState, Topic},
    ipc::{Request, Response},
    preset::Preset,
    profile::{ActiveProfile, ProfileList},
    provider::{Capabilities, LayoutChoice, Lighting},
    settings::{LogLevel, OnExit, Theme},
};
use slint::{
    ComponentHandle, LogicalPosition, Model as _, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    SharedString,
    platform::{
        Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
#[path = "support/shots_online.rs"]
mod online;

const WIDTH: u32 = 1100;
const HEIGHT: u32 = 700;

static CLOCK_MS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static ADAPTER: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

/// `LED_BENCH=1` times the three animated screens instead of taking the shots (see `bench_run`).
fn bench_on() -> bool {
    std::env::var_os("LED_BENCH").is_some()
}

struct OffScreen;

impl Platform for OffScreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        // The real window reuses its buffer (softbuffer age 1), so only what changed is drawn.
        let adapter = MinimalSoftwareWindow::new(if bench_on() {
            RepaintBufferType::ReusedBuffer
        } else {
            RepaintBufferType::NewBuffer
        });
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

/// Lets timers and animations (all well under a second) run to their end.
fn settle() {
    for _ in 0..16 {
        CLOCK_MS.fetch_add(50, Ordering::Relaxed);
        slint::platform::update_timers_and_animations();
    }
}

fn shot(name: &str) {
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

/// Runs `sim_ms` of UI time in 1 ms steps, the way the real loop would: `each_ms` delivers what arrives at that
/// time, timers fire, and a frame is drawn when something changed. Prints the CPU time spent per simulated
/// second (the share of one core) and per drawn frame. Run it in release: `LED_BENCH=1 cargo test -p gui
/// --release --test shots -- --nocapture`.
fn bench_run(name: &str, sim_ms: u64, mut each_ms: impl FnMut(u64)) {
    use slint::platform::software_renderer::PremultipliedRgbaColor;
    use std::time::Instant;

    let adapter = adapter();
    let width = adapter.size().width as usize;
    let mut buffer = vec![
        PremultipliedRgbaColor {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 255
        };
        width * adapter.size().height as usize
    ];
    // The first draw is a full one and not part of the measure.
    adapter.window().request_redraw();
    adapter.draw_if_needed(|r| {
        r.render(&mut buffer, width);
    });
    let (mut update, mut render) = (Duration::ZERO, Duration::ZERO);
    let (mut frames, mut pixels) = (0u32, 0u64);
    for ms in 0..sim_ms {
        CLOCK_MS.fetch_add(1, Ordering::Relaxed);
        let t = Instant::now();
        each_ms(ms);
        slint::platform::update_timers_and_animations();
        update += t.elapsed();
        let t = Instant::now();
        let drew = adapter.draw_if_needed(|r| {
            let region = r.render(&mut buffer, width);
            if std::env::var("LED_BENCH").as_deref() == Ok("trace") && ms < 70 {
                for (p, s) in region.iter() {
                    eprintln!("  {ms} ms: {}x{} at {},{}", s.width, s.height, p.x, p.y);
                }
            }
            pixels += region
                .iter()
                .map(|(_, s)| u64::from(s.width) * u64::from(s.height))
                .sum::<u64>();
        });
        render += t.elapsed();
        frames += u32::from(drew);
        if drew && frames <= 6 && std::env::var("LED_BENCH").as_deref() == Ok("trace") {
            eprintln!("  draw at {ms} ms");
        }
    }
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let per = |total: f64| total / f64::from(frames.max(1));
    eprintln!(
        "BENCH {name}: {frames} frames in {sim_ms} ms; update {:.3} ms/frame, render {:.3} ms/frame, \
         {} px/frame, {:.2} % of one core",
        per(ms(update)),
        per(ms(render)),
        pixels / u64::from(frames.max(1)),
        (ms(update) + ms(render)) / sim_ms as f64 * 100.0,
    );
}

/// A moving rainbow across the layout, like the daemon's Wave frames.
fn wave_frame(layout: &Layout, phase: f32) -> Frame {
    let mut frame = Frame::for_layout(layout, Rgb::BLACK);
    for (key, slot) in layout.keys.iter().zip(frame.as_mut_slice()) {
        let h = ((key.rect[0] / layout.size[0] + phase) % 1.0) * 6.0;
        let x = ((1.0 - (h % 2.0 - 1.0).abs()) * 255.0) as u8;
        *slot = match h as u32 {
            0 => Rgb::new(255, x, 0),
            1 => Rgb::new(x, 255, 0),
            2 => Rgb::new(0, 255, x),
            3 => Rgb::new(0, x, 255),
            4 => Rgb::new(x, 0, 255),
            _ => Rgb::new(255, 0, x),
        };
    }
    frame
}

type Sent = Rc<RefCell<Vec<(Request, Tag)>>>;

fn drain(sent: &Sent) -> Vec<(Request, Tag)> {
    std::mem::take(&mut *sent.borrow_mut())
}

fn drag(window: &MainWindow, from: (f32, f32), to: (f32, f32)) {
    let at = |(x, y): (f32, f32)| LogicalPosition::new(x, y);
    let w = window.window();
    w.dispatch_event(WindowEvent::PointerMoved { position: at(from) });
    w.dispatch_event(WindowEvent::PointerPressed {
        position: at(from),
        button: PointerEventButton::Left,
    });
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        let p = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        w.dispatch_event(WindowEvent::PointerMoved { position: at(p) });
    }
    w.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button: PointerEventButton::Left,
    });
}

fn press_text(window: &MainWindow, text: &str) {
    let text = SharedString::from(text);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn entry(
    id: &str,
    name: &str,
    status: DeviceStatus,
    layout: Option<(&str, LayoutStatus, bool)>,
) -> DeviceEntry {
    let choices = |_: ()| {
        vec![
            LayoutChoice {
                id: "sample-60-ansi".into(),
                name: "ANSI".into(),
                variant: LayoutVariant::Ansi,
                verified: true,
            },
            LayoutChoice {
                id: "sample-60-iso".into(),
                name: "ISO".into(),
                variant: LayoutVariant::Iso,
                verified: false,
            },
        ]
    };
    DeviceEntry {
        id: DeviceId(id.into()),
        provider: "wooting-rgb".into(),
        name: name.into(),
        usb: (0x31E3, 0x1400),
        status,
        layout: layout.map(|(layout_id, status, verified)| DeviceLayout {
            id: layout_id.into(),
            status,
            verified,
            choices: choices(()),
        }),
        caps: Some(Capabilities {
            lighting: Lighting::PerKey,
            max_fps: 60,
        }),
        sdk_offer: None,
        switch: None,
    }
}

fn devices() -> Vec<DeviceEntry> {
    vec![
        entry(
            "d1",
            "Wooting 60HE",
            DeviceStatus::Ready,
            Some(("sample-60-ansi", LayoutStatus::Exact, true)),
        ),
        entry(
            "d2",
            "Wooting 80HE",
            DeviceStatus::LayoutGuessed,
            Some(("sample-60-iso", LayoutStatus::Guessed, false)),
        ),
        entry(
            "d3",
            "Wooting Two HE",
            DeviceStatus::UnknownModel,
            Some(("sample-60-ansi", LayoutStatus::Unknown, false)),
        ),
        entry("d4", "Wooting UwU RGB", DeviceStatus::SdkMissing, None),
        entry(
            "d5",
            "Wooting One",
            DeviceStatus::Disconnected,
            Some(("sample-60-ansi", LayoutStatus::Exact, true)),
        ),
        entry(
            "d6",
            "Wooting Two LE",
            DeviceStatus::Error("The keyboard stopped answering".into()),
            None,
        ),
    ]
}

// ---- The fake daemon ----

/// Colors the daemon would render for `profile`: a stand-in for the real effects (which land with the merge),
/// good enough to see what the GUI does with a preview frame. Bottom layer first; reactive effects draw nothing
/// while no key is pressed.
fn render(profile: &Profile, layout: &Layout) -> Frame {
    let mut frame = Frame::for_layout(layout, Rgb::BLACK);
    for layer in profile.layers.iter().rev().filter(|l| l.enabled) {
        match &layer.effect {
            EffectSpec::Static { colors, .. } | EffectSpec::Breathing { colors, .. } => {
                frame = Frame::for_layout(layout, colors[0])
            }
            EffectSpec::Paint { keys } => {
                frame.paint(layout, keys);
            }
            EffectSpec::Wave {
                colors: palette, ..
            } => {
                for (key, slot) in layout.keys.iter().zip(frame.as_mut_slice()) {
                    let t =
                        (key.rect[0] / layout.size[0]).clamp(0.0, 1.0) * (palette.len() - 1) as f32;
                    let (a, b) = (palette[t.floor() as usize], palette[t.ceil() as usize]);
                    let f = t.fract();
                    let mix =
                        |x: u8, y: u8| (f32::from(x) * (1.0 - f) + f32::from(y) * f).round() as u8;
                    *slot = Rgb::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b));
                }
            }
            _ => {}
        }
    }
    frame
}

struct Fake {
    devices: Vec<DeviceEntry>,
    layout: Layout,
    saved: Vec<Profile>,
    active: ProfileId,
    draft: Option<Profile>,
    keys_down: Vec<KeyId>,
    settings: Settings,
    made: u32,
}

fn pid(id: &str) -> ProfileId {
    ProfileId::new(id).unwrap()
}

fn profile(id: &str, name: &str, layers: Vec<Layer>) -> Profile {
    Profile {
        id: pid(id),
        name: name.into(),
        layers,
        fps: None,
        brightness: 1.0,
    }
}

impl Fake {
    fn new(layout: Layout) -> Self {
        let keys = |list: &[(KeyId, Rgb)]| EffectSpec::Paint {
            keys: list.iter().copied().collect(),
        };
        let gaming = profile(
            "gaming",
            "Gaming",
            vec![
                Layer::new(keys(&[
                    (KeyId::Backquote, Rgb::new(255, 255, 255)),
                    (KeyId::Space, Rgb::new(96, 182, 250)),
                    (KeyId::KeyA, Rgb::new(255, 90, 60)),
                    (KeyId::KeyS, Rgb::new(255, 90, 60)),
                    (KeyId::KeyD, Rgb::new(255, 90, 60)),
                ])),
                Layer::new(EffectSpec::default_for(led_core::EffectKind::Wave)),
            ],
        );
        let work = profile(
            "work",
            "Work",
            vec![Layer::new(EffectSpec::solid(Rgb::new(70, 120, 255)))],
        );
        let night = profile(
            "night",
            "Night",
            vec![
                Layer::new(EffectSpec::Breathing {
                    colors: vec![Rgb::new(120, 60, 200)],
                    speed: 0.5,
                }),
                Layer::new(EffectSpec::solid(Rgb::new(20, 10, 40))),
            ],
        );
        Self {
            devices: Vec::new(),
            layout,
            saved: vec![gaming, work, night],
            active: pid("gaming"),
            draft: None,
            keys_down: Vec::new(),
            settings: Settings::default(),
            made: 0,
        }
    }

    fn current(&self) -> &Profile {
        self.draft
            .as_ref()
            .unwrap_or_else(|| self.saved.iter().find(|p| p.id == self.active).unwrap())
    }

    fn saved(&self, id: &ProfileId) -> Option<&Profile> {
        self.saved.iter().find(|p| &p.id == id)
    }

    fn preview(&self) -> Incoming<Tag> {
        Incoming::Event(Event::Preview {
            device: DeviceId("d1".into()),
            frame: render(self.current(), &self.layout),
            keys_down: self.keys_down.clone(),
        })
    }

    fn active_event(&self) -> Incoming<Tag> {
        Incoming::Event(Event::ActiveProfile(ActiveProfile {
            id: self.active.clone(),
            unsaved: self.draft.is_some(),
        }))
    }

    fn list(&self) -> ProfileList {
        let mut profiles: Vec<_> = self.saved.iter().map(Profile::summary).collect();
        profiles.sort_by_key(|p| p.name.to_lowercase());
        ProfileList {
            profiles,
            active: ActiveProfile {
                id: self.active.clone(),
                unsaved: self.draft.is_some(),
            },
        }
    }

    fn new_id(&mut self) -> ProfileId {
        self.made += 1;
        pid(&format!("made-{}", self.made))
    }

    /// The daemon's answer to `request`, then the events that follow it.
    fn answer(&mut self, request: &Request) -> (Response, Vec<Incoming<Tag>>) {
        let changed = || Incoming::Event(Event::ProfilesChanged);
        match request {
            Request::ListDevices => (Response::Devices(self.devices.clone()), vec![]),
            Request::GetLayout { .. } => (Response::Layout(self.layout.clone()), vec![]),
            Request::GetFrame { .. } => (
                Response::Frame(render(self.current(), &self.layout)),
                vec![],
            ),
            Request::ListProfiles => (Response::Profiles(self.list()), vec![]),
            Request::GetProfile { id } => match self.saved(id) {
                Some(p) => (Response::Profile(p.clone()), vec![]),
                None => (Response::Error("no such profile".into()), vec![]),
            },
            Request::PreviewProfile(p) => {
                if p.id != self.active {
                    return (Response::Error("not the active profile".into()), vec![]);
                }
                self.draft = Some(p.clone());
                (Response::Ok, vec![self.active_event(), self.preview()])
            }
            Request::SaveProfile(p) => {
                self.saved.retain(|s| s.id != p.id);
                self.saved.push(p.clone());
                self.draft = None;
                (
                    Response::Ok,
                    vec![changed(), self.active_event(), self.preview()],
                )
            }
            Request::RevertProfile => {
                self.draft = None;
                let saved = self.saved(&self.active).unwrap().clone();
                (
                    Response::Profile(saved),
                    vec![self.active_event(), self.preview()],
                )
            }
            Request::SetActiveProfile { id } => {
                self.active = id.clone();
                self.draft = None;
                (Response::Ok, vec![self.active_event(), self.preview()])
            }
            Request::CreateProfile { name } => {
                let p = Profile::new(self.new_id(), name.clone());
                self.saved.push(p.clone());
                (Response::Profile(p), vec![changed()])
            }
            Request::DuplicateProfile { id } => {
                let mut p = self.saved(id).unwrap().clone();
                p.id = self.new_id();
                p.name = format!("{} copy", p.name);
                self.saved.push(p.clone());
                (Response::Profile(p), vec![changed()])
            }
            Request::RenameProfile { id, name } => {
                for p in self.saved.iter_mut().filter(|p| &p.id == id) {
                    p.name = name.clone();
                }
                (Response::Ok, vec![changed()])
            }
            Request::DeleteProfile { id } => {
                self.saved.retain(|p| &p.id != id);
                let mut events = vec![changed()];
                if &self.active == id {
                    self.active = self.saved[0].id.clone();
                    self.draft = None;
                    events.push(self.active_event());
                }
                (Response::Ok, events)
            }
            Request::ImportProfile { .. } => {
                let p = profile(
                    "imported",
                    "Imported",
                    vec![Layer::new(EffectSpec::solid(Rgb::new(255, 0, 128)))],
                );
                self.saved.push(p.clone());
                (Response::Profile(p), vec![changed()])
            }
            Request::ExportProfile { id } => (
                Response::ProfileJson(format!("{{\"profile\":\"{}\"}}", id.as_str())),
                vec![],
            ),
            Request::GetSettings => (Response::Settings(self.settings.clone()), vec![]),
            Request::SetSettings(s) => {
                self.settings = s.clone();
                (Response::Ok, vec![])
            }
            _ => (Response::Ok, vec![]),
        }
    }
}

struct Ctx {
    window: MainWindow,
    app: Rc<App>,
    sent: Sent,
    fake: Rc<RefCell<Fake>>,
    host: Rc<StubHost>,
}

impl Ctx {
    fn model(&self) -> Model<'_> {
        self.window.global::<Model>()
    }

    /// Lets timers run, then answers everything the GUI asked until it asks no more. Returns what it asked.
    fn pump(&self) -> Vec<Request> {
        settle();
        let mut log = Vec::new();
        loop {
            let batch = drain(&self.sent);
            if batch.is_empty() {
                break;
            }
            for (request, tag) in batch {
                let (response, events) = self.fake.borrow_mut().answer(&request);
                log.push(request);
                self.app.handle(Incoming::Reply(tag, response));
                for event in events {
                    self.app.handle(event);
                }
            }
            settle();
        }
        log
    }

    fn previews(log: &[Request]) -> Vec<&Profile> {
        log.iter()
            .filter_map(|r| match r {
                Request::PreviewProfile(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    fn draft(&self) -> Profile {
        self.app.draft_profile().expect("a draft is loaded")
    }

    fn pushed_preview(&self) {
        let event = self.fake.borrow().preview();
        self.app.handle(event);
    }
}

/// Its own presets folder under the temp folder, so a run shares nothing with another (or with the user's).
struct StubHost {
    open: RefCell<Option<PathBuf>>,
    save: RefCell<Option<PathBuf>>,
    autostart: Cell<bool>,
    opened: RefCell<Vec<PathBuf>>,
    links: RefCell<Vec<String>>,
    presets: PathBuf,
}

impl Default for StubHost {
    fn default() -> Self {
        let presets = std::env::temp_dir()
            .join(format!("led-setter-shots-{}", std::process::id()))
            .join("presets");
        let _ = std::fs::remove_dir_all(&presets);
        Self {
            open: RefCell::default(),
            save: RefCell::default(),
            autostart: Cell::default(),
            opened: RefCell::default(),
            links: RefCell::default(),
            presets,
        }
    }
}

impl Host for StubHost {
    fn pick_open(&self) -> Option<PathBuf> {
        self.open.borrow().clone()
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        self.save.borrow().clone()
    }
    fn open_folder(&self, dir: &Path) -> io::Result<()> {
        self.opened.borrow_mut().push(dir.to_path_buf());
        Ok(())
    }
    fn data_dir(&self) -> Option<PathBuf> {
        Some(PathBuf::from(r"C:\Users\you\AppData\Roaming\led-setter"))
    }
    fn presets_dir(&self) -> Option<PathBuf> {
        Some(self.presets.clone())
    }
    fn open_url(&self, url: &str) -> io::Result<()> {
        self.links.borrow_mut().push(url.to_owned());
        Ok(())
    }
    fn autostart(&self) -> Option<bool> {
        Some(self.autostart.get())
    }
    fn set_autostart(&self, on: bool) -> io::Result<()> {
        self.autostart.set(on);
        Ok(())
    }
}

fn click(window: &MainWindow, at: (f32, f32)) {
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

/// A state of the UX mockup (`mockup/shots/ux-*.png`): the same name, dark, and `-light`.
fn ux_both(name: &str, model: &Model) {
    shot(&format!("ux-{name}"));
    model.set_dark(false);
    shot(&format!("ux-{name}-light"));
    model.set_dark(true);
}

/// The same state in the small window the app supports (900 x 600), then back.
fn ux_small(name: &str) {
    let adapter = adapter();
    adapter.set_size(PhysicalSize::new(900, 600));
    shot(&format!("ux-{name}-900x600"));
    adapter.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    settle();
}

fn shot_both(name: &str, model: &Model) {
    shot(&format!("{name}-dark"));
    model.set_dark(false);
    shot(&format!("{name}-light"));
    model.set_dark(true);
}

/// The inline error has no Dismiss: it leaves by itself after a few seconds.
fn expire_error(model: &Model) {
    assert!(!model.get_error().is_empty());
    CLOCK_MS.fetch_add(7_000, Ordering::Relaxed);
    slint::platform::update_timers_and_animations();
    assert!(!model.get_error().is_empty(), "still there after 7 s");
    CLOCK_MS.fetch_add(2_000, Ordering::Relaxed);
    slint::platform::update_timers_and_animations();
    assert!(model.get_error().is_empty(), "gone after 9 s");
}

/// Control + `key`, the way a keyboard sends it.
fn ctrl(window: &MainWindow, key: &str) {
    let w = window.window();
    let control = SharedString::from(slint::platform::Key::Control);
    w.dispatch_event(WindowEvent::KeyPressed {
        text: control.as_str().into(),
    });
    w.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    w.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    w.dispatch_event(WindowEvent::KeyReleased {
        text: control.as_str().into(),
    });
    settle();
}

fn held_keys(model: &Model) -> usize {
    model.get_keys().iter().filter(|k| k.down).count()
}

fn paint_keys(p: &Profile, layer: usize) -> usize {
    match &p.layers[layer].effect {
        EffectSpec::Paint { keys } => keys.len(),
        other => panic!("not a paint layer: {other:?}"),
    }
}

fn kinds(p: &Profile) -> Vec<EffectKind> {
    p.layers.iter().map(|l| l.effect.kind()).collect()
}

fn row_warn(pm: &PresetsModel<'_>, name: &str) -> String {
    pm.get_rows()
        .iter()
        .find(|r| r.name == name)
        .map(|r| r.warn.to_string())
        .unwrap_or_default()
}

/// The presets compiled into the app, in list order: profiles, then effects.
const BUILT_IN: [&str; 33] = [
    "Aurora",
    "WASD focus",
    "Rainbow",
    "Ocean wave",
    "Synthwave",
    "Aurora wave",
    "Wildfire",
    "Glacier",
    "Forest",
    "Candy",
    "Sunset gradient",
    "Warm white",
    "Cool white",
    "Dusk",
    "Lagoon",
    "Cyber",
    "Calm blue",
    "Heartbeat",
    "Pastel breath",
    "Glowing coal",
    "Spectrum",
    "Pastel cycle",
    "Neon cycle",
    "Deep sea",
    "Ember ripple",
    "Ice ripple",
    "Toxic ripple",
    "Plasma ripple",
    "Afterglow",
    "Neon trail",
    "Embers",
    "Frost",
    "Movement keys",
];

/// A state of docs/LIGHTING.md §5, as `lv2-<name>[-900x600]-{dark,light}.png`, to look at beside
/// `mockup/shots/lighting-v2-<name>*.png`. `prep(small)` sets the state up again after each window size change.
fn lv2(name: &str, model: &Model<'_>, prep: impl Fn(bool)) {
    for small in [false, true] {
        if small {
            adapter().set_size(PhysicalSize::new(900, 600));
        }
        prep(small);
        settle();
        let size = if small { "-900x600" } else { "" };
        shot(&format!("lv2-{name}{size}-dark"));
        model.set_dark(false);
        shot(&format!("lv2-{name}{size}-light"));
        model.set_dark(true);
    }
    adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));
    settle();
}

fn pointer_at(window: &MainWindow, x: f32, y: f32) {
    window.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
    settle();
}

/// An effect preset of the inspector's menu, with a strip made from `colors`.
fn menu_preset(
    key: &str,
    name: &str,
    group: i32,
    kind: LayerKind,
    colors: &[(u8, u8, u8)],
) -> gui::LayerPresetRow {
    let color = |(r, g, b): (u8, u8, u8)| slint::Color::from_rgb_u8(r, g, b);
    let strip = colors
        .windows(2)
        .map(|w| gui::StripStop {
            a: color(w[0]),
            b: color(w[1]),
        })
        .chain((colors.len() == 1).then(|| gui::StripStop {
            a: color(colors[0]),
            b: color(colors[0]),
        }))
        .collect::<Vec<_>>();
    gui::LayerPresetRow {
        key: key.into(),
        name: name.into(),
        group,
        kind,
        strip: slint::ModelRc::new(slint::VecModel::from(strip)),
        yours: group == 0,
    }
}

/// The checks of a step that must all be listed when some fail, so one run says which findings are still open.
#[derive(Default)]
struct Checks(Vec<String>);

impl Checks {
    fn that(&mut self, ok: bool, what: impl FnOnce() -> String) {
        if !ok {
            self.0.push(what());
        }
    }

    fn done(self, step: &str) {
        assert!(self.0.is_empty(), "{step}:\n  {}", self.0.join("\n  "));
    }
}

fn press_key(window: &MainWindow, key: slint::platform::Key) {
    press_text(window, SharedString::from(key).as_str());
    settle();
}

/// Where the footer's "Save as preset…" and "All presets" buttons of the open menu are, in the 1100 x 700 window with
/// one Wave layer selected.
const MENU_SAVE_AT: (f32, f32) = (850.0, 614.0);
const MENU_ALL_AT: (f32, f32) = (1000.0, 614.0);

/// The inspector's Preset menu on the real lists (`app/layer_presets.rs`): the rows, the counts and the current row
/// from the built-in presets and a preset of Yours; the name a layer takes; the Undo toast; and where the keyboard
/// goes when the menu closes.
fn layer_menu_real(c: &Ctx, app: &App, model: &Model<'_>, pm: &PresetsModel<'_>) {
    let window = &c.window;
    let mut ck = Checks::default();
    let active = c.fake.borrow().active.clone();
    let saved_before = c.fake.borrow().saved.clone();
    model.set_screen(Screen::Lighting);
    c.pump();
    let fresh_wave = || {
        while model.get_layers().row_count() > 0 {
            model.invoke_delete_layer(0);
        }
        model.invoke_add_layer(LayerKind::Wave);
        model.invoke_select_layer(0);
        c.pump();
    };
    let counts = || pm.get_layer_group_counts().iter().collect::<Vec<i32>>();
    let name_at = |i: usize| pm.get_layer_presets().row_data(i).unwrap().name.to_string();
    let layer_name = || c.draft().layers[0].name.clone();
    let apply = |key: &str| {
        pm.invoke_apply_layer_preset(key.into());
        c.pump();
        layer_name()
    };

    // The real built-in Wave presets: 8 rows, none of them Yours, Rainbow checked (a fresh Wave is Rainbow).
    fresh_wave();
    let rows = pm.get_layer_presets().row_count();
    ck.that(rows == 8, || format!("built-in Wave rows: {rows}, not 8"));
    ck.that(counts() == [0, 0, 8], || {
        format!("group counts {:?}, not [0, 0, 8]", counts())
    });
    ck.that(
        pm.get_layer_preset_current() == 0 && name_at(0) == "Rainbow",
        || {
            format!(
                "current {} ({}), not 0 (Rainbow)",
                pm.get_layer_preset_current(),
                name_at(0)
            )
        },
    );
    // A preset of Yours with the same look lists first and is the first the layer equals.
    pm.invoke_open_save(1);
    pm.set_save_name("My rainbow".into());
    pm.invoke_save_edited();
    pm.invoke_save_commit();
    c.pump();
    ck.that(pm.get_layer_presets().row_count() == 9, || {
        format!("rows after Save: {}", pm.get_layer_presets().row_count())
    });
    ck.that(counts() == [1, 0, 8], || {
        format!("group counts after Save {:?}, not [1, 0, 8]", counts())
    });
    ck.that(
        name_at(0) == "My rainbow" && pm.get_layer_preset_current() == 0,
        || {
            format!(
                "first row {} current {}",
                name_at(0),
                pm.get_layer_preset_current()
            )
        },
    );

    // The name a layer takes from a preset: with two presets of the same look, and after a tweak of the speed.
    let first = apply("builtin/effect/rainbow");
    ck.that(first == "Rainbow", || {
        format!("unnamed layer took {first:?}")
    });
    let second = apply("builtin/effect/ocean-wave");
    ck.that(second == "Ocean wave", || {
        format!("with Yours listed first the name stayed {second:?}, not Ocean wave")
    });
    apply("builtin/effect/rainbow");
    model.invoke_set_speed(0.9);
    c.pump();
    let tweaked = apply("builtin/effect/ocean-wave");
    ck.that(tweaked == "Ocean wave", || {
        format!("after a speed tweak the name stayed {tweaked:?}, not Ocean wave")
    });
    model.invoke_rename_layer(0, "Desk glow".into());
    c.pump();
    let own = apply("builtin/effect/rainbow");
    ck.that(own == "Desk glow", || {
        format!("a name of the person became {own:?}")
    });

    // A slider builds no list.
    let built = app.layer_menu_builds();
    for v in [0.2, 0.5, 0.8] {
        model.invoke_set_speed(v);
        c.pump();
    }
    ck.that(app.layer_menu_builds() == built, || {
        format!(
            "a slider built the lists {} times",
            app.layer_menu_builds() - built
        )
    });

    // The Undo toast ends with Revert, Save and another profile's draft.
    let toast_ends = |ck: &mut Checks, how: &str, end: &dyn Fn()| {
        fresh_wave();
        apply("builtin/effect/ocean-wave");
        ck.that(
            model.get_snack_open() && model.get_snack_action() == "Undo",
            || format!("{how}: no Undo toast after a pick"),
        );
        end();
        c.pump();
        ck.that(
            !(model.get_snack_open() && model.get_snack_action() == "Undo"),
            || {
                format!(
                    "{how}: the Undo toast is still up ({:?}, open: {})",
                    model.get_snack_text(),
                    model.get_snack_open()
                )
            },
        );
        let after = c.draft();
        model.invoke_snack_action_clicked();
        c.pump();
        ck.that(c.draft() == after, || {
            format!("{how}: Undo still changed the draft")
        });
    };
    toast_ends(&mut ck, "revert", &|| model.invoke_revert_profile());
    toast_ends(&mut ck, "save", &|| model.invoke_save_profile());
    c.fake.borrow_mut().saved = saved_before.clone();
    toast_ends(&mut ck, "another profile", &|| {
        let other = if active == pid("work") {
            "gaming"
        } else {
            "work"
        };
        model.invoke_pick_profile(other.into());
        if model.get_prompt() == Prompt::SwitchProfile {
            model.invoke_prompt_secondary_clicked();
        }
    });
    model.invoke_pick_profile(active.as_str().into());
    c.pump();
    c.fake.borrow_mut().saved = saved_before;
    model.invoke_revert_profile();
    c.pump();

    // The menu closes with the layer, the gallery or the screen it was opened on.
    fresh_wave();
    model.invoke_add_layer(LayerKind::StaticColor);
    c.pump();
    for (how, change) in [
        (
            "another layer",
            &(|| model.invoke_select_layer(1)) as &dyn Fn(),
        ),
        ("the gallery", &|| model.set_gallery_open(true)),
        ("another screen", &|| model.set_screen(Screen::Settings)),
    ] {
        model.set_screen(Screen::Lighting);
        model.set_gallery_open(false);
        model.invoke_select_layer(0);
        c.pump();
        model.set_preset_menu_open(true);
        settle();
        change();
        settle();
        ck.that(!model.get_preset_menu_open(), || {
            format!("the menu stayed open over {how}")
        });
    }
    model.set_gallery_open(false);
    model.set_screen(Screen::Lighting);
    c.pump();

    // Where the keyboard goes when the menu closes. Esc, a pick and a click outside give it back to the combo (Space
    // opens the menu again); "Save as preset…" and "All presets" open something else that must keep it.
    fresh_wave();
    model.set_preset_menu_open(true);
    settle();
    press_key(window, slint::platform::Key::Escape);
    ck.that(!model.get_preset_menu_open(), || {
        "Esc did not close the menu".into()
    });
    press_text(window, " ");
    settle();
    ck.that(model.get_preset_menu_open(), || {
        "after Esc the combo did not get the keyboard back".into()
    });
    model.set_preset_menu_open(false);
    settle();
    model.set_preset_menu_open(true);
    settle();
    click(window, MENU_SAVE_AT);
    ck.that(pm.get_save_open(), || {
        "the footer's Save as preset… did not open the dialog".into()
    });
    press_text(window, "Z");
    settle();
    ck.that(pm.get_save_name().contains('Z'), || {
        format!(
            "typing did not reach the name field: {:?}",
            pm.get_save_name()
        )
    });
    press_text(window, " ");
    settle();
    ck.that(!model.get_preset_menu_open(), || {
        "Space reopened the menu behind the Save dialog".into()
    });
    pm.invoke_save_cancel();
    c.pump();
    model.set_preset_menu_open(true);
    settle();
    click(window, MENU_ALL_AT);
    c.pump();
    ck.that(model.get_screen() == Screen::Presets, || {
        "All presets did not open the Presets view".into()
    });
    press_text(window, " ");
    settle();
    ck.that(!model.get_preset_menu_open(), || {
        "Space opened the menu from the Presets view".into()
    });
    model.set_preset_menu_open(false);
    // "All presets" left the Presets view on effects: the later steps expect it unfiltered.
    pm.invoke_clear_filters();
    model.set_screen(Screen::Lighting);
    model.invoke_revert_profile();
    c.pump();

    // Rename in the menu: a name another preset has (a built-in one, any case) is refused; the own name is not.
    fresh_wave();
    let mine = pm.get_layer_presets().row_data(0).unwrap().key;
    let said = pm.invoke_rename_preset(mine.clone(), "rainbow".into());
    ck.that(said == "A preset with this name exists", || {
        format!("renaming to a built-in name said {said:?}")
    });
    let said = pm.invoke_rename_preset(mine.clone(), "MY RAINBOW".into());
    ck.that(said.is_empty() && name_at(0) == "MY RAINBOW", || {
        format!(
            "renaming to its own name in other letters said {said:?}, row is {:?}",
            name_at(0)
        )
    });
    // Delete it: the menu is back to the built-in rows, and the folder to what it was.
    pm.invoke_delete_preset(mine);
    c.pump();
    ck.that(
        pm.get_layer_presets().row_count() == 8 && counts() == [0, 0, 8],
        || {
            format!(
                "after Delete: {} rows, counts {:?}",
                pm.get_layer_presets().row_count(),
                counts()
            )
        },
    );
    model.invoke_revert_profile();
    c.pump();

    // The detail preview of the Presets view is drawn for the theme at once, not when the view next resizes.
    model.set_screen(Screen::Presets);
    // A reactive preset: its keys are unlit at rest, and unlit keys are what the theme changes.
    let reactive = pm.get_rows().iter().find(|r| r.name == "Movement keys");
    pm.invoke_select(reactive.expect("a built-in reactive preset").key);
    c.pump();
    settle();
    let pixels = || pm.get_preview().to_rgba8().map(|p| p.as_bytes().to_vec());
    let dark = model.get_dark();
    let before = pixels();
    model.invoke_theme_picked(!dark);
    let after = pixels();
    ck.that(before.is_some() && before != after, || {
        format!(
            "the detail preview kept the old theme after the theme changed (drawn: {}, title {:?})",
            before.is_some(),
            pm.get_title()
        )
    });
    model.invoke_theme_picked(dark);
    c.pump();
    model.set_screen(Screen::Lighting);
    c.pump();

    // A reactive tile of the gallery says what it listens to.
    let text = window.global::<gui::GalleryText>();
    let reactive: Vec<_> = model
        .get_add_options()
        .iter()
        .filter(|o| o.group == 2)
        .collect();
    ck.that(!reactive.is_empty(), || {
        "no reactive tile in the gallery".into()
    });
    for o in reactive {
        let said = text.invoke_tile_label(o.label.clone(), o.desc.clone(), true);
        ck.that(said.ends_with("Listens to key presses."), || {
            format!("the label of {} is {said:?}", o.label)
        });
    }
    ck.that(
        !text
            .invoke_tile_label("Wave".into(), "Colors roll by.".into(), false)
            .contains("Listens"),
        || "a tile that does not listen says so".into(),
    );
    ck.done("layer_menu_real");
}

/// The smallest window the app supports.
const SMALL_SIZE: (u32, u32) = (900, 600);

/// The inspector's content must fit its box (no scrolling) in the smallest window, in the tallest states: a reactive
/// layer with its privacy note, Paint with the inline colour picker, and 16 colours with a direction.
fn inspector_fits_small_window(c: &Ctx, model: &Model<'_>) {
    let mut ck = Checks::default();
    adapter().set_size(PhysicalSize::new(SMALL_SIZE.0, SMALL_SIZE.1));
    model.set_screen(Screen::Lighting);
    let fresh = |kind: LayerKind| {
        while model.get_layers().row_count() > 0 {
            model.invoke_delete_layer(0);
        }
        model.invoke_add_layer(kind);
        model.invoke_select_layer(0);
        c.pump();
        settle();
    };
    fresh(LayerKind::Ripple);
    ck.that(model.get_insp_reactive(), || {
        "the Ripple layer is not reactive".into()
    });
    ck.that(!model.get_insp_overflow(), || {
        "reactive layer with the privacy note: the inspector is taller than its box".into()
    });
    fresh(LayerKind::Paint);
    ck.that(model.get_insp_picker(), || {
        "Paint shows no inline picker".into()
    });
    ck.that(!model.get_insp_overflow(), || {
        "Paint with the inline picker: the inspector is taller than its box".into()
    });
    fresh(LayerKind::Wave);
    while model.get_insp_swatches().row_count() < 16 {
        model.invoke_add_color();
    }
    c.pump();
    settle();
    ck.that(model.get_insp_swatches().row_count() == 16, || {
        "no 16 colours".into()
    });
    ck.that(!model.get_insp_overflow(), || {
        "16 colours and a direction: the inspector is taller than its box".into()
    });
    model.invoke_revert_profile();
    adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));
    c.pump();
    settle();
    ck.done("inspector_fits_small_window");
}

/// Every state of the Lighting redesign (docs/LIGHTING.md §5) in both themes and both window sizes. The preset
/// lists are fake: the real ones come from `app/layer_presets.rs`.
fn lighting_v2_states(c: &Ctx, model: &Model<'_>, pm: &PresetsModel<'_>) {
    use slint::VecModel;
    let window = &c.window;
    let fake_presets = [
        menu_preset(
            "yours/night-drive",
            "Night drive",
            0,
            LayerKind::Wave,
            &[(255, 60, 120), (255, 176, 0)],
        ),
        menu_preset(
            "builtin/rainbow",
            "Rainbow",
            2,
            LayerKind::Wave,
            &[
                (255, 0, 0),
                (255, 176, 0),
                (0, 220, 80),
                (0, 120, 255),
                (160, 0, 255),
            ],
        ),
        menu_preset(
            "builtin/ocean-wave",
            "Ocean wave",
            2,
            LayerKind::Wave,
            &[(0, 60, 200), (0, 200, 220)],
        ),
        menu_preset(
            "builtin/synthwave",
            "Synthwave",
            2,
            LayerKind::Wave,
            &[(190, 40, 220), (60, 120, 255), (0, 220, 230)],
        ),
        menu_preset(
            "builtin/aurora",
            "Aurora",
            2,
            LayerKind::Wave,
            &[(0, 220, 160), (60, 120, 255)],
        ),
        menu_preset(
            "builtin/wildfire",
            "Wildfire",
            2,
            LayerKind::Wave,
            &[(255, 120, 0), (255, 30, 30)],
        ),
        menu_preset(
            "builtin/glacier",
            "Glacier",
            2,
            LayerKind::Wave,
            &[(230, 245, 255), (60, 160, 255)],
        ),
        menu_preset(
            "builtin/sunset",
            "Sunset",
            2,
            LayerKind::Wave,
            &[(255, 80, 60), (255, 200, 60)],
        ),
    ];
    let others = [
        menu_preset(
            "builtin/ember",
            "Ember",
            2,
            LayerKind::Ripple,
            &[(255, 120, 0), (255, 40, 0)],
        ),
        menu_preset(
            "builtin/neon",
            "Neon pink",
            2,
            LayerKind::StaticColor,
            &[(255, 40, 180)],
        ),
        menu_preset(
            "builtin/glow",
            "Warm glow",
            2,
            LayerKind::Breathing,
            &[(255, 180, 80)],
        ),
    ];
    pm.set_layer_presets(slint::ModelRc::new(VecModel::from(fake_presets.to_vec())));
    pm.set_other_color_presets(slint::ModelRc::new(VecModel::from(others.to_vec())));
    pm.set_gallery_count_text("3 of 16 layers".into());
    // The headers' counts are what `sync_layer_presets` writes for real rows; fake rows need their own.
    let group_counts = (0..3).map(|g| fake_presets.iter().filter(|r| r.group == g).count() as i32);
    pm.set_layer_group_counts(slint::ModelRc::new(VecModel::from(
        group_counts.collect::<Vec<_>>(),
    )));

    // Three layers: Paint over the Wave over a Static base. The Wave is the layer under edit.
    model.set_screen(Screen::Lighting);
    let build = || {
        while model.get_layers().row_count() > 0 {
            model.invoke_delete_layer(0);
        }
        for kind in [LayerKind::StaticColor, LayerKind::Wave, LayerKind::Paint] {
            model.invoke_add_layer(kind);
        }
        c.pump();
    };
    build();
    let wave = (0..model.get_layers().row_count())
        .find(|i| model.get_layers().row_data(*i).unwrap().kind == LayerKind::Wave)
        .unwrap() as i32;
    let static_row = (0..model.get_layers().row_count())
        .find(|i| model.get_layers().row_data(*i).unwrap().kind == LayerKind::StaticColor)
        .unwrap() as i32;
    model.invoke_select_layer(wave);
    while model.get_insp_swatches().row_count() > 3 {
        model.invoke_remove_color(model.get_insp_swatches().row_count() as i32 - 1);
    }
    c.pump();
    pm.set_layer_preset_current(3);
    lv2("wave3", model, |_| {});

    // The colour popover: colour 2 of 3, lined up with its swatch.
    lv2("color", model, |_| {
        model.invoke_select_color(1);
        model.set_color_pop_open(true);
    });
    model.set_color_pop_open(false);

    // The preset menu with a Yours row under the pointer and the current preset checked.
    lv2("presets", model, |small| {
        // The colour popover's steps above recomputed it from the real presets (none equals this layer).
        pm.set_layer_preset_current(3);
        model.set_preset_menu_open(true);
        pointer_at(window, 900.0, if small { 407.0 } else { 421.0 });
    });
    model.set_preset_menu_open(false);
    pointer_at(window, 20.0, 20.0);

    // Layer rows: a grip on each; the pointer on the last row (↓ is disabled there).
    lv2("rows", model, |small| {
        pointer_at(window, 776.0, if small { 242.0 } else { 251.0 });
    });
    pointer_at(window, 20.0, 20.0);

    // Dragging the middle row up: lifted, with the row above sliding down.
    lv2("drag", model, |small| {
        let (x, y) = (776.0, if small { 206.0 } else { 213.0 });
        let w = window.window();
        let at = |y: f32| LogicalPosition::new(x, y);
        w.dispatch_event(WindowEvent::PointerMoved { position: at(y) });
        w.dispatch_event(WindowEvent::PointerPressed {
            position: at(y),
            button: PointerEventButton::Left,
        });
        for i in 1..=5 {
            w.dispatch_event(WindowEvent::PointerMoved {
                position: at(y - 5.0 * i as f32),
            });
        }
        settle();
    });
    window
        .window()
        .dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::new(776.0, 190.0),
            button: PointerEventButton::Left,
        });
    pointer_at(window, 20.0, 20.0);
    c.pump();
    build();
    model.invoke_select_layer(wave);

    // A single colour: no direction and no speed. Nothing above the Static layer covers it.
    model.invoke_delete_layer(wave);
    model.invoke_select_layer(static_row - 1);
    while model.get_insp_swatches().row_count() > 1 {
        model.invoke_remove_color(model.get_insp_swatches().row_count() as i32 - 1);
    }
    c.pump();
    pm.set_layer_preset_current(-1);
    lv2("static", model, |_| {});

    // 16 colours on the Wave: no "+", two rows of swatches, and the inspector must not scroll.
    build();
    model.invoke_select_layer(wave);
    while model.get_insp_swatches().row_count() < 16 {
        model.invoke_add_color();
    }
    c.pump();
    // The assert comes after the shots, so a failing run still leaves them to look at.
    let overflowed = Cell::new(false);
    lv2("wave16", model, |_| {
        settle();
        overflowed.set(overflowed.get() || model.get_insp_overflow());
    });
    assert!(
        !overflowed.get(),
        "wave16: the inspector's content is taller than its box"
    );
    // Save a layer as a preset.
    pm.invoke_open_save(1);
    pm.set_save_layer_only(true);
    pm.set_save_name("Rainbow 16".into());
    lv2("save", model, |_| {});
    pm.invoke_save_cancel();
    pm.set_save_layer_only(false);

    // The gallery: effects, then presets (one of them Yours).
    model.set_gallery_open(true);
    pm.set_gallery_tab(0);
    lv2("gallery", model, |_| {});
    pm.set_gallery_tab(1);
    let real_rows = pm.get_gallery_rows();
    let mut rows: Vec<_> = real_rows.iter().collect();
    rows[0].yours = true;
    pm.set_gallery_rows(slint::ModelRc::new(VecModel::from(rows)));
    lv2("gallery-presets", model, |_| {});
    pm.set_gallery_rows(real_rows);
    pm.set_gallery_tab(0);
    model.set_gallery_open(false);
    model.invoke_revert_profile();
    c.pump();
}
#[test]
fn every_screen_renders_and_talks_to_the_daemon() {
    slint::platform::set_platform(Box::new(OffScreen)).expect("first platform of the process");

    let window = MainWindow::new().unwrap();
    window.set_custom_frame(true);
    window.set_version("0.1.0".into());
    window.set_license("MIT OR Apache-2.0".into());
    window.set_repo_url("https://example.invalid/repo".into());
    window.show().unwrap();
    adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));

    let ansi = sample::ansi_60(false);
    let fake = Rc::new(RefCell::new(Fake::new(ansi.clone())));
    let host = Rc::new(StubHost::default());
    let sent: Sent = Rc::default();
    let recorder = sent.clone();
    let app = App::new(
        &window,
        Rc::new(move |request, tag| recorder.borrow_mut().push((request, tag))),
        host.clone(),
    );
    let c = Ctx {
        window,
        app,
        sent,
        fake,
        host,
    };
    let model = c.model();
    let (window, app) = (&c.window, &c.app);
    let d1 = DeviceId("d1".into());
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target-shots");
    std::fs::create_dir_all(&files).unwrap();

    // ---- Startup: subscribe, ask for everything, show the empty state ----
    let log = c.pump();
    for wanted in [
        Request::Subscribe(Topic::Devices),
        Request::Subscribe(Topic::Profiles),
        Request::Subscribe(Topic::Preview),
        Request::ListDevices,
        Request::ListProfiles,
        Request::GetSettings,
        Request::GetProfile { id: pid("gaming") },
    ] {
        assert!(
            log.contains(&wanted),
            "startup asks for {wanted:?}: {log:?}"
        );
    }
    assert!(!model.get_has_keyboard());
    assert_eq!(model.get_profile_name(), "Gaming");
    shot("lighting-empty-dark");
    ux_both("no-keyboard", &model);

    // ---- A Ready keyboard: layout, colors (the daemon's frame of the active profile) ----
    c.fake.borrow_mut().devices = devices();
    app.handle(Incoming::Reply(
        Tag::ListDevices,
        Response::Devices(devices()),
    ));
    let log = c.pump();
    assert!(log.contains(&Request::GetLayout {
        device: d1.clone(),
        layout_id: None
    }));
    assert!(log.contains(&Request::GetFrame { device: d1.clone() }));
    assert!(model.get_has_keyboard());
    assert_eq!(model.get_selected_name(), "Wooting 60HE");
    assert!(!model.get_unsaved());

    // ---- Lighting with layers: Paint over Wave ----
    assert_eq!(model.get_layers().row_count(), 2);
    assert_eq!(
        model.get_layers().row_data(0).unwrap().kind,
        LayerKind::Paint
    );
    assert_eq!(
        model.get_layers().row_data(1).unwrap().kind,
        LayerKind::Wave
    );
    assert!(
        model.get_layers().row_data(0).unwrap().selected,
        "the top layer starts selected"
    );
    if bench_on() {
        // Lighting with a live Wave: a frame from the daemon every 33 ms (30 fps).
        bench_run("lighting wave preview 30 fps", 3000, |ms| {
            if ms % 33 == 0 {
                app.handle(Incoming::Event(Event::Preview {
                    device: d1.clone(),
                    frame: wave_frame(&ansi, ms as f32 / 3000.0),
                    keys_down: vec![],
                }));
            }
        });
    }
    shot_both("lighting-layers", &model);
    ux_both("lighting-paint", &model);
    ux_small("lighting");
    // A row under the pointer shows its grip and buttons.
    window.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(900.0, 213.0),
    });
    ux_both("row-hover", &model);
    window.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(20.0, 20.0),
    });

    // ---- Wave inspector: palette, direction and speed in one burst are one preview ----
    model.invoke_select_layer(1);
    assert!(
        model.get_insp_has_colors() && model.get_insp_has_speed() && model.get_insp_has_direction()
    );
    assert!(!model.get_insp_reactive());
    shot_both("inspector-wave", &model);
    model.invoke_add_color();
    model.invoke_set_direction(0);
    model.invoke_set_speed(0.75);
    assert!(model.get_unsaved(), "an edit marks the draft unsaved");
    let log = c.pump();
    let previews = Ctx::previews(&log);
    assert_eq!(
        previews.len(),
        1,
        "a burst of edits is one preview: {log:?}"
    );
    let EffectSpec::Wave {
        speed,
        direction,
        colors,
    } = &previews[0].layers[1].effect
    else {
        panic!("{previews:?}")
    };
    assert_eq!(*direction, led_core::Direction::Left);
    assert!((speed - 2.5).abs() < 0.01, "slider 0.75 is 2.5x: {speed}");
    assert_eq!(colors.len(), 7, "the add button appended a color");
    assert_eq!(colors[..6], led_core::effect::rainbow_palette()[..]);
    assert!(
        log.iter().all(|r| !matches!(r, Request::SaveProfile(_))),
        "nothing is saved by an edit"
    );
    // The daemon's answer to the preview is what the canvas shows now.
    let waved = app.frame_colors();
    assert_eq!(
        waved.get(&KeyId::KeyA).copied(),
        Some(Rgb::new(255, 90, 60)),
        "the paint layer still covers its keys"
    );

    ux_both("lighting-wave-dirty", &model);
    ux_small("lighting-wave");

    // Revert: the daemon drops its draft and the GUI starts again from the saved profile.
    model.invoke_revert_profile();
    let log = c.pump();
    assert_eq!(
        log.iter().filter(|r| **r == Request::RevertProfile).count(),
        1
    );
    assert!(!model.get_unsaved());
    assert_eq!(c.draft(), *c.fake.borrow().saved(&pid("gaming")).unwrap());
    assert_eq!(model.get_layers().row_count(), 2);

    // ---- The color list: 1, 3 and 16 colors; the picker edits the selected swatch ----
    for (kind, name, strip) in [
        (LayerKind::Wave, "wave", true),
        (LayerKind::Ripple, "ripple", false),
        (LayerKind::StaticColor, "static", true),
    ] {
        model.invoke_add_layer(kind);
        c.pump();
        let at = model.get_selected_layer() as usize;
        let colors = |c: &Ctx| c.draft().layers[at].effect.colors().unwrap().to_vec();
        assert!(model.get_insp_has_colors() && model.get_insp_picker());
        // Down to one color: the remove button stops there.
        while model.get_insp_swatches().row_count() > 1 {
            model.invoke_remove_color(model.get_insp_swatches().row_count() as i32 - 1);
            c.pump();
        }
        assert_eq!(colors(&c).len(), 1);
        assert!(!model.get_insp_can_remove_color() && model.get_insp_can_add_color());
        model.invoke_remove_color(0);
        assert_eq!(colors(&c).len(), 1, "the only color stays");
        assert_eq!(
            model.get_insp_has_direction(),
            kind == LayerKind::Wave,
            "{name}: a single static color has no direction"
        );
        assert_eq!(model.get_insp_has_strip(), kind == LayerKind::Wave);
        ux_both(&format!("colors-{name}-1"), &model);

        for _ in 0..2 {
            model.invoke_add_color();
            c.pump();
        }
        assert_eq!(colors(&c).len(), 3);
        assert_eq!(model.get_insp_swatch(), 2, "a new color is selected");
        assert_eq!(model.get_insp_has_strip(), strip, "{name}: strip");
        assert_eq!(
            model.get_insp_has_direction(),
            kind == LayerKind::Wave || kind == LayerKind::StaticColor,
            "{name}: direction"
        );
        // The picker edits the selected swatch and nothing else.
        let before = colors(&c);
        model.set_hue(200.0);
        model.set_sat(0.8);
        model.set_val(0.9);
        model.invoke_color_edited();
        c.pump();
        let after = colors(&c);
        assert_eq!(after[..2], before[..2]);
        assert_ne!(after[2], before[2]);
        model.invoke_select_color(0);
        assert_eq!(model.get_insp_swatch(), 0);
        model.set_hue(20.0);
        model.invoke_color_edited();
        c.pump();
        assert_ne!(colors(&c)[0], after[0]);
        assert_eq!(colors(&c)[1..], after[1..]);
        // Moving a color: the selection follows it.
        let moved = colors(&c);
        model.invoke_move_color(0, 2);
        c.pump();
        assert_eq!(colors(&c), [moved[1], moved[2], moved[0]]);
        assert_eq!(model.get_insp_swatch(), 2);
        if kind == LayerKind::Wave {
            // The real pointer: a click selects swatch 1, a drag from swatch 0 to the third cell moves it there.
            // Off the center: the close button of a hovered swatch sits in its top right corner.
            let cell = |i: f32| (781.0 + 32.0 * i, 418.0);
            click(window, cell(1.0));
            c.pump();
            assert_eq!(model.get_insp_swatch(), 1, "a click selects");
            let before = colors(&c);
            drag(window, cell(0.0), cell(2.0));
            c.pump();
            assert_eq!(
                colors(&c),
                [before[1], before[2], before[0]],
                "a drag moves"
            );
            window.window().dispatch_event(WindowEvent::PointerMoved {
                position: LogicalPosition::new(20.0, 20.0),
            });
        }
        ux_both(&format!("colors-{name}-3"), &model);

        while model.get_insp_swatches().row_count() < 16 {
            model.invoke_add_color();
        }
        c.pump();
        assert_eq!(colors(&c).len(), 16);
        assert!(!model.get_insp_can_add_color() && model.get_insp_can_remove_color());
        model.invoke_add_color();
        assert_eq!(colors(&c).len(), 16, "no 17th color");
        ux_both(&format!("colors-{name}-16"), &model);
        model.invoke_revert_profile();
        c.pump();
    }
    assert_eq!(model.get_layers().row_count(), 2);

    // ---- The brush paints into the draft's paint layer; one preview per tick, not per move ----
    model.invoke_select_layer(0);
    model.set_tool(Tool::Brush);
    model.set_hue(210.0);
    model.set_sat(0.9);
    model.set_val(1.0);
    model.invoke_color_edited();
    settle();
    let before_keys = paint_keys(&c.draft(), 0);
    drag(window, (330.0, 300.0), (470.0, 300.0));
    let log = c.pump();
    let previews = Ctx::previews(&log);
    assert_eq!(previews.len(), 1, "one preview per tick: {log:?}");
    assert!(
        paint_keys(&c.draft(), 0) >= before_keys + 3,
        "a drag paints the keys it crosses"
    );
    assert!(
        log.iter().all(|r| !matches!(
            r,
            Request::SetKeyColors { .. } | Request::SetStaticColor { .. }
        )),
        "painting edits the draft, not the daemon's old frame"
    );
    assert!(model.get_unsaved());
    shot("lighting-unsaved-dark");

    // A frame rendered before the daemon saw the latest edit must not undo the paint.
    let before = app.frame_colors();
    model.set_hue(30.0);
    model.invoke_color_edited();
    drag(window, (330.0, 340.0), (400.0, 340.0));
    settle();
    let queued = drain(&c.sent);
    let stale = Frame::for_layout(&ansi, Rgb::BLACK);
    app.handle(Incoming::Event(Event::Preview {
        device: d1.clone(),
        frame: stale,
        keys_down: vec![],
    }));
    assert_ne!(app.frame_colors(), before);
    assert!(
        app.frame_colors().values().any(|c| *c != Rgb::BLACK),
        "a frame from before the edit was drawn over the paint"
    );
    c.sent.borrow_mut().extend(queued);
    c.pump();

    // Select tool + color edit paints exactly the selected keys, fill all paints every key.
    model.set_tool(Tool::Select);
    drag(window, (330.0, 260.0), (440.0, 330.0));
    let selected = model.get_selection_count();
    assert!(selected >= 2, "box selection: {selected}");
    let n = paint_keys(&c.draft(), 0);
    model.set_hue(120.0);
    model.invoke_color_edited();
    let after = paint_keys(&c.draft(), 0);
    assert!(after >= n && after <= n + selected as usize);
    c.pump();
    model.invoke_fill_all();
    c.pump();
    assert_eq!(paint_keys(&c.draft(), 0), ansi.keys.len());
    model.invoke_clear_paint();
    c.pump();
    assert_eq!(paint_keys(&c.draft(), 0), 0);
    model.invoke_revert_profile();
    c.pump();
    assert!(!model.get_unsaved());

    // ---- Add layer ----
    model.set_tool(Tool::Brush);
    assert!(!model.get_gallery_shown());
    model.set_gallery_open(true);
    settle();
    assert!(model.get_gallery_shown(), "Add layer swaps in the gallery");
    shot_both("add-layer", &model);
    ux_both("add-layer", &model);
    ux_small("add-layer");
    // Only a tile with something to play is hot; a plain color keeps its still and costs no timer.
    model.invoke_gallery_hover(0, true);
    assert_eq!(
        model.get_gallery_hot(),
        -1,
        "Static color has nothing to play"
    );
    model.invoke_gallery_hover(3, true);
    assert_eq!(model.get_gallery_hot(), 3, "Wave plays while hovered");
    if bench_on() {
        bench_run("gallery tile playing", 3000, |_| {});
    }
    model.invoke_gallery_hover(3, false);
    assert_eq!(
        model.get_gallery_hot(),
        -1,
        "and stops when the pointer leaves"
    );
    model.invoke_add_layer(LayerKind::Ripple);
    settle();
    shot("ux-layer-added");
    assert!(
        !model.get_gallery_open() && !model.get_gallery_shown(),
        "a pick closes the gallery"
    );
    assert!(model.get_insp_reactive());
    assert!(model.get_react_hint());
    assert_eq!(model.get_layers().row_count(), 3);
    assert_eq!(
        model.get_layers().row_data(0).unwrap().kind,
        LayerKind::Ripple
    );
    let log = c.pump();
    assert_eq!(
        kinds(Ctx::previews(&log)[0]),
        [EffectKind::Ripple, EffectKind::Paint, EffectKind::Wave]
    );
    let ripple_color = |p: &Profile| match &p.layers[0].effect {
        EffectSpec::Ripple { colors, .. } => colors[0],
        other => panic!("{other:?}"),
    };
    let first = ripple_color(&c.draft());
    model.set_hue(280.0);
    model.invoke_color_edited();
    c.pump();
    assert_ne!(
        ripple_color(&c.draft()),
        first,
        "the picker is the Ripple's color"
    );
    shot_both("inspector-ripple", &model);

    // The layer limit is explained, not silent.
    for _ in 0..13 {
        model.invoke_add_layer(LayerKind::StaticColor);
    }
    assert_eq!(model.get_layers().row_count(), 16);
    assert!(!model.get_can_add_layer());
    model.invoke_add_layer(LayerKind::Wave);
    assert!(
        model.get_error().contains("16 layers"),
        "{}",
        model.get_error()
    );
    model.invoke_revert_profile();
    c.pump();
    assert!(
        model.get_error().is_empty(),
        "the next action that works clears the error"
    );

    // ---- Stack rules: where a layer goes, which one is hidden, drag, no layers, shortcuts ----
    model.invoke_add_layer(LayerKind::Breathing);
    assert_eq!(
        kinds(&c.draft()),
        [EffectKind::Paint, EffectKind::Breathing, EffectKind::Wave],
        "a full-key effect goes above the highest full-key layer"
    );
    model.invoke_add_layer(LayerKind::Fade);
    assert_eq!(
        kinds(&c.draft()),
        [
            EffectKind::Fade,
            EffectKind::Paint,
            EffectKind::Breathing,
            EffectKind::Wave
        ],
        "a reactive effect goes on top"
    );
    let wave_row = model.get_layers().row_data(3).unwrap();
    assert!(
        wave_row.covered && wave_row.sub == "Hidden by Breathing",
        "{wave_row:?}"
    );
    model.invoke_select_layer(3);
    assert!(model.get_insp_covered_note().contains("Breathing"));
    settle();
    ux_both("lighting-covered", &model);

    // Drag the Fade row (the grip is the row's left edge) two rows down: one move, the list follows.
    model.invoke_select_layer(0);
    settle();
    window.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(900.0, 175.0),
    });
    drag(window, (776.0, 175.0), (776.0, 175.0 + 2.0 * 38.0));
    settle();
    assert_eq!(
        kinds(&c.draft()),
        [
            EffectKind::Paint,
            EffectKind::Breathing,
            EffectKind::Fade,
            EffectKind::Wave
        ],
        "a drag moves the row to where it is dropped"
    );
    model.invoke_move_layer_to(2, 0);
    assert_eq!(c.draft().layers[0].effect.kind(), EffectKind::Fade);
    c.pump();
    model.invoke_revert_profile();
    c.pump();

    // Down to no layers: the gallery is the side panel, with no way back.
    for _ in 0..model.get_layers().row_count() {
        model.invoke_delete_layer(0);
    }
    settle();
    assert!(!model.get_has_layer() && model.get_layers().row_count() == 0);
    assert!(
        model.get_gallery_shown(),
        "no layers: the gallery is the empty state"
    );
    shot("ux-empty-profile");
    model.invoke_add_layer(LayerKind::StaticColor);
    settle();
    assert!(!model.get_gallery_shown() && model.get_has_layer());
    model.invoke_revert_profile();
    c.pump();

    // Eyedropper of the picker: one click on a key picks into the picker and the brush stays.
    model.invoke_select_layer(0);
    model.set_tool(Tool::Brush);
    model.invoke_arm_pick();
    assert!(model.get_pick_armed());
    click(window, (350.0, 305.0));
    assert!(!model.get_pick_armed(), "one pick, then it stops waiting");
    assert_eq!(model.get_tool(), Tool::Brush);
    model.invoke_arm_pick();
    model.invoke_cancel_pick();
    assert!(!model.get_pick_armed());
    c.pump();

    // Shortcuts: Ctrl+L opens the gallery, Esc closes it.
    ctrl(window, "l");
    assert!(model.get_gallery_open(), "Ctrl+L adds a layer");
    press_text(window, &SharedString::from(slint::platform::Key::Escape));
    settle();
    assert!(!model.get_gallery_open(), "Esc closes the gallery");

    // Pause: the canvas keeps its last frame.
    model.invoke_toggle_preview();
    assert!(model.get_preview_paused());
    c.fake.borrow_mut().keys_down = vec![KeyId::KeyA];
    c.pushed_preview();
    assert_eq!(held_keys(&model), 0, "a paused canvas ignores frames");
    c.fake.borrow_mut().keys_down.clear();
    model.invoke_toggle_preview();
    assert!(!model.get_preview_paused());
    c.pump();

    // Layer list: hide, move, delete.
    model.invoke_toggle_layer(1);
    model.invoke_move_layer(1, true);
    let d = c.draft();
    assert_eq!(kinds(&d), [EffectKind::Wave, EffectKind::Paint]);
    assert!(!d.layers[0].enabled, "the hidden layer moved with its flag");
    model.invoke_delete_layer(1);
    assert_eq!(c.draft().layers.len(), 1);
    c.pump();
    model.invoke_revert_profile();
    c.pump();

    // ---- Keys held: the caps sink while pressed ----
    c.fake.borrow_mut().keys_down = vec![KeyId::KeyA, KeyId::KeyS, KeyId::KeyD];
    c.pushed_preview();
    assert_eq!(held_keys(&model), 3);
    shot_both("lighting-keys-held", &model);
    c.fake.borrow_mut().keys_down.clear();
    c.pushed_preview();
    assert_eq!(held_keys(&model), 0);

    // ---- Apply live off: edits stay on the screen ----
    model.invoke_set_apply_live(false);
    model.invoke_select_layer(1);
    model.invoke_set_layer_opacity(0.5);
    let log = c.pump();
    assert!(
        Ctx::previews(&log).is_empty(),
        "nothing is sent with Apply live off: {log:?}"
    );
    assert!(model.get_unsaved());
    model.invoke_set_apply_live(true);
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).len(),
        1,
        "turning it on sends the draft: {log:?}"
    );

    // ---- Save ----
    let draft = c.draft();
    model.invoke_save_profile();
    let log = c.pump();
    assert_eq!(
        log.iter()
            .filter(|r| matches!(r, Request::SaveProfile(p) if *p == draft))
            .count(),
        1
    );
    assert!(!model.get_unsaved());
    assert!(
        Ctx::previews(&log).is_empty(),
        "a preview after Save would start a new draft"
    );
    assert_eq!(
        c.fake.borrow().saved(&pid("gaming")).unwrap().layers[1].opacity,
        0.5
    );

    // ---- Switching with unsaved changes asks first ----
    model.invoke_add_layer(LayerKind::Spectrum);
    c.pump();
    click(window, (160.0, 85.0));
    assert!(
        model.get_profile_menu_open(),
        "the switcher opens the profile menu"
    );
    shot_both("menu-profile", &model);
    model.set_profile_menu_open(false);
    model.invoke_pick_profile("work".into());
    assert_eq!(model.get_prompt(), Prompt::SwitchProfile);
    assert!(
        c.pump()
            .iter()
            .all(|r| !matches!(r, Request::SetActiveProfile { .. }))
    );
    shot_both("prompt-switch", &model);
    model.invoke_prompt_cancelled();
    assert_eq!(model.get_prompt(), Prompt::None);
    assert!(c.pump().is_empty(), "Cancel changes nothing");
    assert!(model.get_unsaved());

    // Save, then switch: the switch waits for the daemon to confirm the save.
    model.invoke_pick_profile("work".into());
    model.invoke_prompt_primary_clicked();
    let queued = drain(&c.sent);
    assert!(
        matches!(queued.as_slice(), [(Request::SaveProfile(_), _)]),
        "only the save goes out first: {queued:?}"
    );
    c.sent.borrow_mut().extend(queued);
    let log = c.pump();
    let at = |f: &dyn Fn(&Request) -> bool| log.iter().position(f).unwrap();
    assert!(
        at(&|r| matches!(r, Request::SaveProfile(_)))
            < at(&|r| matches!(r, Request::SetActiveProfile { .. }))
    );
    assert_eq!(model.get_profile_name(), "Work");
    assert!(!model.get_unsaved());
    assert_eq!(model.get_snack_text(), "“Work” is active");
    assert_eq!(
        kinds(&c.fake.borrow().saved(&pid("gaming")).unwrap().clone()),
        [EffectKind::Paint, EffectKind::Spectrum, EffectKind::Wave],
        "a full-key effect goes just above the Wave, under the Paint"
    );

    // Discard: the edits go and the switch happens at once.
    model.invoke_add_layer(LayerKind::Breathing);
    c.pump();
    model.invoke_pick_profile("gaming".into());
    model.invoke_prompt_secondary_clicked();
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("gaming") }));
    assert!(log.iter().all(|r| !matches!(r, Request::SaveProfile(_))));
    assert_eq!(model.get_profile_name(), "Gaming");
    assert!(!model.get_unsaved());
    assert_eq!(
        c.draft().layers.len(),
        3,
        "Gaming as saved, with its Spectrum layer"
    );

    // ---- Profiles screen ----
    model.invoke_manage_profiles();
    assert_eq!(model.get_screen(), Screen::Profiles);
    c.pump();
    assert_eq!(app.profile_names(), ["Gaming", "Night", "Work"]);
    assert_eq!(model.get_pd_name(), "Gaming");
    assert!(model.get_pd_active());
    assert_eq!(model.get_pd_status(), "Active on Wooting 60HE");
    assert!(
        model.get_pd_thumb_w() > 100.0 && model.get_pd_thumb_h() > 50.0,
        "the detail card tells the size its picture is shown at"
    );
    if bench_on() {
        bench_run("profiles detail playing", 3000, |_| {});
        return;
    }
    shot_both("profiles", &model);
    ux_both("profiles", &model);

    model.invoke_select_profile("night".into());
    let log = c.pump();
    assert!(log.contains(&Request::GetProfile { id: pid("night") }));
    assert_eq!(model.get_pd_name(), "Night");
    assert!(!model.get_pd_active());
    assert!(
        model.get_pd_layers().contains("Breathing"),
        "{}",
        model.get_pd_layers()
    );

    // Rename.
    model.invoke_start_rename();
    assert!(model.get_renaming());
    model.invoke_commit_rename("Bedtime".into());
    let log = c.pump();
    assert!(log.contains(&Request::RenameProfile {
        id: pid("night"),
        name: "Bedtime".into()
    }));
    assert_eq!(model.get_pd_name(), "Bedtime");
    assert!(!model.get_renaming());
    model.invoke_start_rename();
    model.invoke_commit_rename("   ".into());
    assert!(model.get_error().contains("1 to 64"));
    model.invoke_cancel_rename();
    expire_error(&model);

    // New, duplicate.
    model.invoke_new_profile();
    let log = c.pump();
    assert!(log.contains(&Request::CreateProfile {
        name: "New profile".into()
    }));
    assert!(model.get_renaming(), "a new profile asks for its name");
    assert_eq!(model.get_rename_text(), "New profile");
    model.invoke_commit_rename("Streaming".into());
    c.pump();
    model.invoke_duplicate_profile();
    let log = c.pump();
    assert!(matches!(log[0], Request::DuplicateProfile { .. }));
    assert!(app.profile_names().contains(&"Streaming copy".to_string()));

    // Export and import go through the host's file dialogs.
    let out = files.join("export-test.json");
    let _ = std::fs::remove_file(&out);
    *c.host.save.borrow_mut() = Some(out.clone());
    model.invoke_export_profile();
    c.pump();
    assert!(std::fs::read_to_string(&out).unwrap().contains("profile"));
    let input = files.join("import-test.json");
    std::fs::write(&input, "{\"a profile file\":1}").unwrap();
    *c.host.open.borrow_mut() = Some(input);
    model.invoke_import_profile();
    let log = c.pump();
    assert!(log.contains(&Request::ImportProfile {
        json: "{\"a profile file\":1}".into()
    }));
    assert_eq!(model.get_pd_name(), "Imported");
    // A cancelled dialog sends nothing.
    *c.host.open.borrow_mut() = None;
    model.invoke_import_profile();
    assert!(c.pump().is_empty());
    // A file over the daemon's limit is refused in the GUI; nothing is sent.
    let big = files.join("big-import-test.json");
    std::fs::write(&big, vec![b' '; 1_100_000]).unwrap();
    *c.host.open.borrow_mut() = Some(big);
    model.invoke_import_profile();
    assert!(c.pump().is_empty());
    assert!(
        model.get_error().contains("too large to be a profile"),
        "{}",
        model.get_error()
    );
    *c.host.open.borrow_mut() = None;
    expire_error(&model);

    // Delete asks first.
    model.invoke_delete_profile();
    assert_eq!(model.get_prompt(), Prompt::DeleteProfile);
    c.pump();
    shot_both("confirm-delete", &model);
    model.invoke_prompt_cancelled();
    assert!(c.pump().is_empty());
    model.invoke_delete_profile();
    model.invoke_prompt_primary_clicked();
    let log = c.pump();
    assert!(log.contains(&Request::DeleteProfile {
        id: pid("imported")
    }));
    assert!(!app.profile_names().contains(&"Imported".to_string()));

    // Edit lighting on another profile makes it active and opens Lighting.
    model.invoke_select_profile("work".into());
    c.pump();
    model.invoke_edit_lighting();
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile { id: pid("work") }));
    assert_eq!(model.get_screen(), Screen::Lighting);
    assert_eq!(model.get_profile_name(), "Work");

    // ---- Presets: browse, try, add, save, export and import ----
    let pm = window.global::<PresetsModel>();
    let key_of = |name: &str| -> String {
        pm.get_rows()
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no preset row named {name}"))
            .key
            .to_string()
    };
    let before = c.draft();
    assert!(!model.get_unsaved());
    model.set_screen(Screen::Presets);
    c.pump();
    assert_eq!(app.preset_row_names(), BUILT_IN);
    assert_eq!(pm.get_rows().row_data(0).unwrap().heading, "BUILT IN  33");
    pm.invoke_select(key_of("Aurora").into());
    c.pump();
    assert_eq!(pm.get_title(), "Aurora");
    assert_eq!(pm.get_add_label(), "Add to profiles");
    shot_both("presets-library", &model);
    pm.invoke_select(key_of("Ember ripple").into());
    c.pump();
    assert_eq!(pm.get_add_label(), "Add to Work");
    shot_both("presets-effect", &model);

    // The detail card (`docs/PRESETS.md` §4.1): the stage, the facts, and a caption that says which board it shows.
    pm.invoke_select(key_of("Aurora").into());
    c.pump();
    assert_eq!(pm.get_subline(), "Profile · by led-setter");
    assert_eq!(
        (pm.get_facts_label().as_str(), pm.get_facts_text().as_str()),
        ("Layers", "Wave")
    );
    assert_eq!(pm.get_caption_lead(), "On your");
    assert!(
        pm.get_moving(),
        "a wave moves: the caption pill is the play button"
    );
    shot_both("presets-detail-v2-fits", &model);
    pm.invoke_select(key_of("WASD focus").into());
    c.pump();
    assert!(!pm.get_moving(), "paint and a color are still");
    assert_eq!(pm.get_facts_text(), "Per-key paint, Static color");
    assert_eq!(
        pm.get_caption_lead(),
        "As made on",
        "keys the board lacks: it starts as made"
    );
    assert!(pm.get_note_warn() && pm.get_can_review());
    shot_both("presets-detail-v2-mapping", &model);
    pm.invoke_select(key_of("Ocean wave").into());
    c.pump();
    assert_eq!(pm.get_subline(), "Effect · by led-setter");
    assert_eq!(pm.get_facts_label(), "Effect");
    assert_eq!(pm.get_facts_text(), "Wave · 3 colors · speed 0.8×");
    shot_both("presets-detail-v2-effect", &model);
    pm.invoke_select(key_of("Ember ripple").into());
    c.pump();

    // Try on keyboard shows the preset unsaved; Stop gives the saved profile back.
    pm.invoke_try_on();
    let log = c.pump();
    let tried = Ctx::previews(&log).last().map(|p| (*p).clone()).unwrap();
    assert_eq!(tried.layers.len(), before.layers.len() + 1);
    assert_eq!(tried.layers[0].effect.kind(), EffectKind::Ripple);
    assert!(pm.get_trying());
    assert_eq!(pm.get_trying_name(), "Ember ripple");
    assert_eq!(c.draft(), before, "Try never touches the draft");
    shot("presets-try-dark");
    pm.invoke_try_stop();
    let log = c.pump();
    assert!(log.contains(&Request::RevertProfile), "{log:?}");
    assert!(!pm.get_trying());
    assert_eq!(c.draft(), before);
    assert!(!model.get_unsaved());

    // With edits in the draft, every way out of Try sends the draft back: another row, Esc-like Stop, leaving.
    model.invoke_add_layer(LayerKind::Breathing);
    c.pump();
    let edited = c.draft();
    assert_ne!(edited, before);
    pm.invoke_try_on();
    c.pump();
    pm.invoke_select(key_of("Aurora").into());
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(edited.clone()),
        "another row restores the draft with its edits"
    );
    assert!(!pm.get_trying());
    pm.invoke_try_on();
    let log = c.pump();
    assert_eq!(Ctx::previews(&log).last().unwrap().layers.len(), 1);
    model.set_screen(Screen::Lighting);
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(edited.clone()),
        "leaving the view restores the draft with its edits"
    );
    assert!(!pm.get_trying());
    assert_eq!(c.draft(), edited);
    model.invoke_revert_profile();
    c.pump();
    assert_eq!(c.draft(), before);

    // Apply live off: the keyboard never showed the edits, so ending Try gives back the saved profile, and the
    // draft keeps its edits.
    model.invoke_set_apply_live(false);
    model.invoke_add_layer(LayerKind::Breathing);
    c.pump();
    let edited = c.draft();
    assert_ne!(edited, before);
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    pm.invoke_try_stop();
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(before.clone()),
        "the saved profile comes back, not the edits the keyboard never showed"
    );
    assert_eq!(c.draft(), edited, "the edits stay in the draft");
    model.invoke_set_apply_live(true);
    model.invoke_revert_profile();
    c.pump();
    assert_eq!(c.draft(), before);

    // Apply live on, an edit, Apply live off, then Try and Stop: the keyboard showed the edit, so it gets it back.
    model.invoke_add_layer(LayerKind::Breathing);
    c.pump();
    let edited = c.draft();
    model.invoke_set_apply_live(false);
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().unwrap().layers.len(),
        edited.layers.len() + 1,
        "the trial is built on what the keyboard shows"
    );
    pm.invoke_try_stop();
    let log = c.pump();
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(edited.clone()),
        "the edits the keyboard showed come back, not the saved profile"
    );
    assert_eq!(c.draft(), edited);
    model.invoke_set_apply_live(true);
    model.invoke_revert_profile();
    c.pump();
    assert_eq!(c.draft(), before);

    // Selecting another preset ends Try, so Keep cannot add a preset that is not on the keyboard.
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    assert!(pm.get_trying());
    pm.set_search("aur".into());
    pm.invoke_filters_changed();
    let log = c.pump();
    assert!(
        !pm.get_trying(),
        "a filter that moves the selection ends Try"
    );
    assert!(log.contains(&Request::RevertProfile), "{log:?}");
    pm.invoke_try_keep();
    let log = c.pump();
    assert!(
        !log.iter()
            .any(|r| matches!(r, Request::ImportProfile { .. })),
        "{log:?}"
    );
    assert_eq!(c.draft(), before, "Keep without a Try adds nothing");
    pm.set_search("".into());
    pm.invoke_filters_changed();
    c.pump();
    // Keep on the preset that is tried adds that one.
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    assert!(pm.get_trying(), "{}", pm.get_title());
    pm.invoke_try_keep();
    let log = c.pump();
    let kept = c.draft();
    assert_eq!(
        kept.layers.len(),
        before.layers.len() + 1,
        "{log:?} {}",
        model.get_error()
    );
    assert_eq!(kept.layers[0].effect.kind(), EffectKind::Ripple);
    assert_eq!(
        Ctx::previews(&log).last().map(|p| (*p).clone()),
        Some(kept),
        "the keyboard ends on the draft with the layer"
    );
    assert!(!pm.get_trying());
    model.invoke_revert_profile();
    c.pump();
    model.set_screen(Screen::Presets);
    c.pump();

    // The daemon switches the active profile while Try is up: Try ends, and nothing is sent to restore the old one.
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_try_on();
    c.pump();
    assert!(pm.get_trying());
    {
        let mut fake = c.fake.borrow_mut();
        fake.active = pid("gaming");
        fake.draft = None;
    }
    let event = c.fake.borrow().active_event();
    c.app.handle(event);
    let log = c.pump();
    assert!(!pm.get_trying());
    assert!(!log.contains(&Request::RevertProfile), "{log:?}");
    model.invoke_pick_profile("work".into());
    c.pump();
    assert_eq!(model.get_profile_name(), "Work");
    assert_eq!(c.draft(), before);
    model.set_screen(Screen::Presets);
    c.pump();

    // A profile preset made on another layout asks where its keys go; Cancel adds nothing.
    let map = window.global::<gui::Mapping>();
    pm.invoke_select(key_of("WASD focus").into());
    assert_eq!(row_warn(&pm, "WASD focus"), "1 key to map");
    // The detail offers the window by itself, too.
    assert!(pm.get_can_review());
    pm.invoke_review();
    c.pump();
    assert!(map.get_open() && map.get_title().contains("WASD focus"));
    map.invoke_cancel();
    c.pump();
    assert!(!map.get_open());
    pm.invoke_add();
    let log = c.pump();
    assert!(
        map.get_open() && map.get_title().contains("WASD focus"),
        "{}",
        map.get_title()
    );
    map.invoke_cancel();
    let log = [log, c.pump()].concat();
    assert!(!map.get_open());
    assert!(
        !log.iter()
            .any(|r| matches!(r, Request::ImportProfile { .. })),
        "Cancel adds nothing: {log:?}"
    );

    // Add a profile preset: a new profile through ImportProfile, then "Use now".
    model.set_screen(Screen::Presets);
    c.pump();
    pm.invoke_select(key_of("Aurora").into());
    pm.invoke_add();
    let log = c.pump();
    let json = log
        .iter()
        .find_map(|r| match r {
            Request::ImportProfile { json } => Some(json.clone()),
            _ => None,
        })
        .expect("the preset goes to the daemon as a profile file");
    assert!(json.contains("Aurora"), "{json}");
    assert_eq!(model.get_snack_text(), "Added Imported to profiles");
    assert_eq!(model.get_snack_action(), "Use now");
    shot("presets-added-dark");
    model.invoke_snack_action_clicked();
    let log = c.pump();
    assert!(log.contains(&Request::SetActiveProfile {
        id: pid("imported")
    }));
    model.invoke_pick_profile("work".into());
    c.pump();
    assert_eq!(model.get_profile_name(), "Work");

    // Add an effect preset: its layer goes where `insert_index` says and is selected in Lighting.
    let before = c.draft();
    model.set_screen(Screen::Presets);
    c.pump();
    pm.invoke_select(key_of("Ember ripple").into());
    pm.invoke_add();
    c.pump();
    assert_eq!(model.get_screen(), Screen::Lighting);
    let added = c.draft();
    assert_eq!(added.layers.len(), before.layers.len() + 1);
    assert_eq!(added.layers[0].effect.kind(), EffectKind::Ripple);
    assert_eq!(&added.layers[1..], &before.layers[..]);
    assert!(model.get_unsaved());

    // Save the layer as a preset: it shows under Yours, and its file is where the host keeps them.
    pm.invoke_open_save(1);
    assert!(pm.get_save_open());
    assert_eq!(pm.get_save_what(), 1);
    pm.set_save_name("Night ember".into());
    pm.invoke_save_edited();
    pm.invoke_save_tag_add("warm".into());
    pm.invoke_save_tag_add("Warm".into());
    assert_eq!(pm.get_save_tags().row_count(), 1, "a tag is added once");
    pm.set_save_desc("Rings that cool as they spread.".into());
    pm.invoke_save_edited();
    shot("presets-save-dark");
    pm.invoke_save_commit();
    c.pump();
    assert!(!pm.get_save_open());
    assert_eq!(
        std::fs::read_dir(&c.host.presets).unwrap().count(),
        1,
        "one file in the presets folder"
    );
    model.set_screen(Screen::Presets);
    c.pump();
    assert_eq!(
        app.preset_row_names(),
        [BUILT_IN.as_slice(), &["Night ember"]].concat()
    );
    assert_eq!(pm.get_title(), "Night ember");
    assert_eq!(pm.get_chip(), "Yours");
    assert!(
        pm.get_reactive(),
        "a ripple listens to the keys: the Privacy fact shows"
    );
    assert_eq!(pm.get_subline(), "Effect");
    shot_both("presets-detail-v2-reactive", &model);

    // Export, then import the file: the layer comes back as it was saved.
    let out = files.join("preset-export.json");
    let _ = std::fs::remove_file(&out);
    *c.host.save.borrow_mut() = Some(out.clone());
    pm.invoke_export_file();
    c.pump();
    let exported = Preset::parse(&std::fs::read_to_string(&out).unwrap(), 1_000_000).unwrap();
    exported.validate_for_sharing().unwrap();
    assert_eq!(exported.name, "Night ember");
    assert_eq!(exported.meta.tags, ["warm"]);
    let before = c.draft();
    *c.host.open.borrow_mut() = Some(out);
    pm.invoke_import_file();
    c.pump();
    let imported = c.draft();
    assert_eq!(imported.layers.len(), before.layers.len() + 1);
    assert_eq!(imported.layers[0], exported.into_layer().unwrap());
    *c.host.open.borrow_mut() = None;
    // A file that is no preset is refused with its name; nothing is sent.
    let junk = files.join("preset-junk.json");
    std::fs::write(&junk, "{\"not\":\"a preset\"}").unwrap();
    *c.host.open.borrow_mut() = Some(junk);
    pm.invoke_import_file();
    assert!(c.pump().is_empty());
    assert!(
        model.get_error().contains("preset-junk.json"),
        "{}",
        model.get_error()
    );
    *c.host.open.borrow_mut() = None;
    expire_error(&model);
    // Delete asks first and removes the file.
    pm.invoke_delete_selected();
    assert_eq!(model.get_prompt(), Prompt::DeletePreset);
    model.invoke_prompt_primary_clicked();
    c.pump();
    assert_eq!(app.preset_row_names(), BUILT_IN);
    assert_eq!(std::fs::read_dir(&c.host.presets).unwrap().count(), 0);

    // The gallery's Presets tab lists effect presets and adds one straight away.
    model.invoke_revert_profile();
    c.pump();
    model.set_screen(Screen::Lighting);
    model.set_gallery_open(true);
    pm.set_gallery_tab(1);
    settle();
    assert_eq!(
        pm.get_gallery_rows().row_count(),
        31,
        "built-in effects only"
    );
    shot("presets-gallery-dark");
    let before = c.draft();
    pm.invoke_gallery_pick(key_of("Ember ripple").into());
    c.pump();
    assert_eq!(c.draft().layers.len(), before.layers.len() + 1);
    assert!(!model.get_gallery_open());
    model.invoke_revert_profile();
    c.pump();
    pm.set_gallery_tab(0);

    layer_menu_real(&c, app, &model, &pm);
    inspector_fits_small_window(&c, &model);
    lighting_v2_states(&c, &model, &pm);

    // ---- Online presets: a fake GitHub ----
    online::run(&c, &files);

    // ---- Settings ----
    model.set_screen(Screen::Settings);
    let log = c.pump();
    assert!(
        log.contains(&Request::Unsubscribe(Topic::Preview)),
        "no frames while Lighting is hidden: {log:?}"
    );
    shot_both("settings", &model);
    model.invoke_login_toggled(true);
    assert!(c.host.autostart.get());
    model.invoke_fps_picked(2);
    assert_eq!(
        model.get_setting_fps(),
        2,
        "the control shows the pick at once"
    );
    model.invoke_pause_toggled(false);
    model.invoke_exit_picked(1);
    model.invoke_log_picked(3);
    assert_eq!(
        (model.get_setting_exit(), model.get_setting_log()),
        (1, 3),
        "the other segmented controls show their pick too"
    );
    model.invoke_updates_toggled(false);
    model.invoke_brightness_edited(0.4);
    model.invoke_brightness_edited(0.6);
    let log = c.pump();
    assert_eq!(model.get_setting_brightness_text(), "60%");
    let first_fps = log.iter().find_map(|r| match r {
        Request::SetSettings(s) => Some(s.fps_cap),
        _ => None,
    });
    assert_eq!(first_fps, Some(60), "the pick goes out at once, not later");
    let s = c.fake.borrow().settings.clone();
    assert_eq!(
        (
            s.fps_cap,
            s.pause_when_locked,
            s.on_exit,
            s.log_level,
            s.check_sdk_updates
        ),
        (60, false, OnExit::Keep, LogLevel::Debug, false)
    );
    assert!(
        (s.brightness - 0.6).abs() < 0.01,
        "the slider rests, then one value goes out"
    );
    assert_eq!(
        log.iter()
            .filter(|r| matches!(r, Request::SetSettings(s) if (s.brightness - 0.6).abs() < 0.01))
            .count(),
        1
    );
    model.invoke_theme_picked(false);
    c.pump();
    assert!(!model.get_dark());
    assert_eq!(c.fake.borrow().settings.theme, Theme::Light);
    model.invoke_open_data_folder();
    assert_eq!(c.host.opened.borrow().len(), 1);
    model.invoke_reset_settings();
    assert_eq!(model.get_prompt(), Prompt::ResetSettings);
    model.invoke_prompt_primary_clicked();
    c.pump();
    assert_eq!(c.fake.borrow().settings, Settings::default());
    assert!(model.get_dark(), "the default theme is dark");
    assert_eq!(model.get_setting_fps(), 1);

    // Back on Lighting the preview resumes.
    model.set_screen(Screen::Lighting);
    let log = c.pump();
    assert!(log.contains(&Request::Subscribe(Topic::Preview)));

    // ---- Devices ----
    model.set_device_menu_open(true);
    shot("device-menu-dark");
    model.set_device_menu_open(false);
    model.set_screen(Screen::Devices);
    c.pump();
    assert_eq!(
        model.get_devices_attention(),
        3,
        "the nav badge counts Layout guessed, SDK needed and Error"
    );
    shot_both("devices", &model);
    shot("ux-devices");

    // The layout list of a device, "Auto" first.
    model.invoke_open_layout_picker("d2".into());
    shot("layout-list-dark");
    model.invoke_layout_picked("sample-60-ansi".into());
    let asked = drain(&c.sent);
    assert_eq!(
        asked[0].0,
        Request::SetLayoutOverride {
            device: DeviceId("d2".into()),
            layout_id: Some("sample-60-ansi".into())
        }
    );
    model.invoke_open_layout_picker("d2".into());
    model.invoke_layout_picked("".into());
    let asked = drain(&c.sent);
    assert_eq!(
        asked[0].0,
        Request::SetLayoutOverride {
            device: DeviceId("d2".into()),
            layout_id: None
        }
    );

    // The layout check on the guessed keyboard.
    let d2 = DeviceId("d2".into());
    model.invoke_start_check("d2".into());
    let asked = drain(&c.sent);
    assert_eq!(asked[0].0, Request::StartLayoutCheck { device: d2.clone() });
    assert_eq!(model.get_check_phase(), CheckPhase::Starting);
    let step = |n: u8, key: KeyId| LayoutCheckState::Step {
        step: n,
        of: 3,
        key,
        layout_id: "sample-60-iso".into(),
    };
    app.handle(Incoming::Reply(
        Tag::CheckStart(d2.clone()),
        Response::LayoutCheck(step(1, KeyId::IntlBackslash)),
    ));
    let asked = drain(&c.sent);
    assert_eq!(
        asked[0].0,
        Request::GetLayout {
            device: d2.clone(),
            layout_id: Some("sample-60-iso".into())
        }
    );
    app.handle(Incoming::Reply(
        Tag::CheckLayout(d2.clone(), "sample-60-iso".into()),
        Response::Layout(sample::ansi_60(true)),
    ));
    assert_eq!(app.check_lit(), Some(KeyId::IntlBackslash));
    assert_eq!(model.get_check_phase(), CheckPhase::Step);
    shot("layout-check-step");
    shot("ux-layout-check");

    // The answer comes from the window's own key events (the text fallback here; winit reports the
    // physical key on a real window).
    press_text(window, "<");
    let asked = drain(&c.sent);
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: Some(KeyId::IntlBackslash)
        }
    );
    // A second press before the reply is not a second answer.
    press_text(window, "<");
    assert!(drain(&c.sent).is_empty());
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(step(2, KeyId::KeyZ)),
    ));
    assert_eq!(model.get_check_step(), 2);
    model.invoke_check_skip();
    let asked = drain(&c.sent);
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: None
        }
    );

    let done = LayoutCheckState::Done {
        layout_id: "sample-60-iso".into(),
        name: "Sample 60% ISO".into(),
        variant: LayoutVariant::Iso,
    };
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(done),
    ));
    assert_eq!(model.get_check_phase(), CheckPhase::Done);
    shot("layout-check-done");
    model.invoke_check_confirm();
    let asked = drain(&c.sent);
    assert!(
        matches!(asked[0].0, Request::CancelLayoutCheck { .. }),
        "{asked:?}"
    );
    assert_eq!(
        asked[1].0,
        Request::SetLayoutOverride {
            device: d2.clone(),
            layout_id: Some("sample-60-iso".into())
        }
    );
    assert!(!model.get_check_open());

    // A daemon that refuses a preview: a calm inline error, nothing crashes.
    app.handle(Incoming::Reply(
        Tag::Preview,
        Response::Error("not supported yet".into()),
    ));
    assert!(model.get_error().contains("not supported yet"));
    model.set_screen(Screen::Lighting);
    shot("lighting-error");
    expire_error(&model);

    // The selected keyboard goes away: the empty state returns and Lighting moves to a usable keyboard or none.
    let mut remaining = devices();
    remaining.retain(|d| d.id.0 == "d4");
    app.handle(Incoming::Reply(
        Tag::ListDevices,
        Response::Devices(remaining),
    ));
    assert!(!model.get_has_keyboard());
    assert_eq!(model.get_selected_name(), "Wooting UwU RGB");
    assert!(
        model.get_banner_action().is_empty(),
        "a keyboard that needs an SDK has no button: {}",
        model.get_banner_message()
    );

    // A keyboard that failed: the banner says so and Retry asks the daemon for the list again.
    let mut failed = devices();
    failed.retain(|d| matches!(d.status, DeviceStatus::Error(_)));
    app.handle(Incoming::Reply(Tag::ListDevices, Response::Devices(failed)));
    c.pump();
    assert_eq!(model.get_banner_action(), "Retry");
    shot("ux-device-error");
    drain(&c.sent);
    model.invoke_banner_clicked();
    assert!(
        drain(&c.sent)
            .iter()
            .any(|(r, _)| *r == Request::ListDevices),
        "Retry asks for the device list"
    );
}
