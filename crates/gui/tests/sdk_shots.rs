//! The vendor SDK flow through the whole GUI, off-screen: the real controller, window and install jobs, with a
//! fake network, a fake daemon and a temp folder for the SDKs. No OS window opens, nothing reads or writes the
//! user's `providers` folder, and no input is sent to the desktop. Screens go to `crates/gui/target-shots/sdk-*.png`.
//!
//! One `#[test]` only: a process can set the Slint platform once (`shots.rs` has its own).

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    io::{Cursor, Read, Write},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use catalog::{
    Artifact, Catalog, CatalogError, FetchError, Installs, ProviderEntry, Response as NetResponse,
    Transport,
};
use gui::{
    MainWindow, Model, Screen, Sdk, SdkPhase, SdkStatus,
    app::{App, Tag},
    client::Incoming,
    host::Host,
    sdk::{Backend, Env, Msg, backend::Catalogs},
};
use led_core::{
    DeviceId, Settings,
    device::{DeviceEntry, DeviceStatus, Event, SdkOffer},
    ipc::{Request, Response},
};
use sha2::{Digest, Sha256};
use slint::{
    ComponentHandle, Model as _, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    platform::{
        Platform, PlatformError, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const WIDTH: u32 = 1100;
const HEIGHT: u32 = 700;
const OS: &str = std::env::consts::OS;
const ARCH: &str = std::env::consts::ARCH;

static CLOCK_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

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

/// `name-dark.png` and `name-light.png`.
fn shot_both(name: &str, model: &Model) {
    shot(&format!("{name}-dark"));
    model.set_dark(false);
    shot(&format!("{name}-light"));
    model.set_dark(true);
}

struct StubHost;

impl Host for StubHost {
    fn pick_open(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        None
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
}

// ---- The fake world: a catalog with three SDKs, archives to download, a network that can be cut ----

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn dll(id: &str, version: &str) -> Vec<u8> {
    format!("pretend {id} library {version}").into_bytes()
}

fn zip_of(dll: &[u8]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("vendor.dll", opts).unwrap();
    w.write_all(dll).unwrap();
    w.start_file("padding.bin", opts).unwrap();
    w.write_all(&vec![7u8; 180_000]).unwrap();
    w.finish().unwrap().into_inner()
}

fn url_of(id: &str, version: &str) -> String {
    format!("https://dl.example.test/{id}-{version}.zip")
}

/// A catalog entry and the archive its download serves.
fn provider(
    id: &str,
    name: &str,
    vendor: &str,
    license: &str,
    version: &str,
) -> (ProviderEntry, Vec<u8>) {
    let library = dll(id, version);
    let zip = zip_of(&library);
    let entry = ProviderEntry {
        id: id.into(),
        name: name.into(),
        vendor: vendor.into(),
        license: license.into(),
        license_url: format!("https://example.test/{id}/license"),
        source_url: format!("https://example.test/{id}/source"),
        usb: vec![],
        requires: None,
        artifacts: vec![Artifact {
            os: OS.into(),
            arch: ARCH.into(),
            version: version.into(),
            kind: "download".into(),
            url: url_of(id, version),
            sha256: hex(&Sha256::digest(&zip)),
            size: zip.len() as u64,
            entry: "vendor.dll".into(),
            entry_sha256: hex(&Sha256::digest(&library)),
            authenticode_subject: None,
            min_app_version: None,
        }],
    };
    (entry, zip)
}

#[derive(Default)]
struct FakeNet {
    routes: Mutex<HashMap<String, Vec<u8>>>,
}

impl Transport for FakeNet {
    fn get(&self, url: &str) -> Result<NetResponse, FetchError> {
        let body = self
            .routes
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| FetchError::Network(format!("no route to {url}")))?;
        Ok(NetResponse {
            content_length: Some(body.len() as u64),
            body: Box::new(Cursor::new(body)) as Box<dyn Read + Send>,
        })
    }
}

/// The signed list: `current` is the cache; `refresh` counts the requests (the 24 h throttle is checked with it)
/// and answers with the same list, or as if offline.
struct FakeCatalogs {
    catalog: Catalog,
    refreshes: Arc<AtomicUsize>,
    online: Mutex<bool>,
}

impl Catalogs for FakeCatalogs {
    fn current(&self) -> Catalog {
        self.catalog.clone()
    }

    fn refresh(&self, _: &dyn Transport) -> Result<Catalog, CatalogError> {
        self.refreshes.fetch_add(1, Ordering::Relaxed);
        if *self.online.lock().unwrap() {
            Ok(self.catalog.clone())
        } else {
            Err(FetchError::Network("offline".into()).into())
        }
    }
}

type Sent = Rc<RefCell<Vec<(Request, Tag)>>>;
type Jobs = Rc<RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

struct Rig {
    window: MainWindow,
    app: Rc<App>,
    sent: Sent,
    jobs: Jobs,
    inbox: Arc<Mutex<VecDeque<Msg>>>,
    net: Arc<FakeNet>,
    refreshes: Arc<AtomicUsize>,
    now: Rc<Cell<u64>>,
    root: PathBuf,
    /// What the daemon is asked on the SDK's behalf, in order.
    asked: RefCell<Vec<Request>>,
    /// The daemon's reply to `ReloadProvider`: `Ok` unless set.
    refuse_reload: RefCell<Option<String>>,
    _dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        slint::platform::set_platform(Box::new(OffScreen)).expect("first platform of the process");
        let window = MainWindow::new().unwrap();
        window.set_custom_frame(true);
        window.show().unwrap();
        adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("providers");
        let net = Arc::new(FakeNet::default());
        // Wooting: nothing installed. Razer: installed and current. Corsair: 4.0.0 installed, 4.1.0 listed.
        let listed = [
            provider(
                "wooting-rgb",
                "Wooting RGB SDK",
                "Wooting",
                "MPL-2.0",
                "1.8.0",
            ),
            provider(
                "razer-chroma",
                "Razer Chroma SDK",
                "Razer",
                "Proprietary",
                "3.1.0",
            ),
            provider(
                "corsair-icue",
                "Corsair iCUE SDK",
                "Corsair",
                "Proprietary",
                "4.1.0",
            ),
        ];
        let old_corsair = provider(
            "corsair-icue",
            "Corsair iCUE SDK",
            "Corsair",
            "Proprietary",
            "4.0.0",
        );
        let installs = Installs::new(&root);
        for (entry, zip) in [&listed[1], &old_corsair] {
            let artifact = &entry.artifacts[0];
            net.routes
                .lock()
                .unwrap()
                .insert(artifact.url.clone(), zip.clone());
            installs
                .install(&*net, entry, artifact, &mut |_, _| {})
                .unwrap();
        }
        let mut catalog = Catalog {
            schema: catalog::SCHEMA,
            serial: 1,
            providers: vec![],
        };
        for (entry, zip) in listed {
            net.routes
                .lock()
                .unwrap()
                .insert(entry.artifacts[0].url.clone(), zip);
            catalog.providers.push(entry);
        }
        let refreshes = Arc::new(AtomicUsize::new(0));
        let backend = Backend {
            installs,
            catalogs: Arc::new(FakeCatalogs {
                catalog,
                refreshes: refreshes.clone(),
                online: Mutex::new(true),
            }),
            transport: net.clone(),
            stamp_dir: dir.path().join("catalog"),
        };
        let inbox: Arc<Mutex<VecDeque<Msg>>> = Arc::default();
        let queue = inbox.clone();
        let jobs: Jobs = Rc::default();
        let deferred = jobs.clone();
        let now = Rc::new(Cell::new(1_000_000u64));
        let clock = now.clone();
        let env = Env::new(
            backend,
            Arc::new(move |msg| queue.lock().unwrap().push_back(msg)),
            // Jobs wait here until the test lets them run, so a shot can show the dialog mid-download.
            Box::new(move |job| deferred.borrow_mut().push_back(job)),
            Box::new(move || clock.get()),
        );

        let sent: Sent = Rc::default();
        let recorder = sent.clone();
        let app = App::new(
            &window,
            Rc::new(move |request, tag| recorder.borrow_mut().push((request, tag))),
            Rc::new(StubHost),
        );
        app.enable_sdk(env);
        Self {
            window,
            app,
            sent,
            jobs,
            inbox,
            net,
            refreshes,
            now,
            root,
            asked: RefCell::default(),
            refuse_reload: RefCell::default(),
            _dir: dir,
        }
    }

    fn model(&self) -> Model<'_> {
        self.window.global::<Model>()
    }

    fn sdk(&self) -> Sdk<'_> {
        self.window.global::<Sdk>()
    }

    /// Runs the waiting jobs, delivers what they report, and answers the daemon, until nothing is left.
    fn pump(&self) {
        loop {
            settle();
            let mut moved = false;
            loop {
                let job = self.jobs.borrow_mut().pop_front();
                let Some(job) = job else { break };
                job();
                moved = true;
            }
            loop {
                let msg = self.inbox.lock().unwrap().pop_front();
                let Some(msg) = msg else { break };
                self.app.sdk_msg(msg);
                moved = true;
            }
            let batch = std::mem::take(&mut *self.sent.borrow_mut());
            for (request, tag) in batch {
                moved = true;
                if let Tag::Sdk(..) = tag {
                    let reply = match (&request, self.refuse_reload.borrow().clone()) {
                        (Request::ReloadProvider { .. }, Some(why)) => Response::Error(why),
                        _ => Response::Ok,
                    };
                    self.asked.borrow_mut().push(request);
                    self.app.handle(Incoming::Reply(tag, reply));
                }
            }
            if !moved {
                break;
            }
        }
    }

    fn rows(&self) -> Vec<(String, SdkStatus, String)> {
        self.sdk()
            .get_rows()
            .iter()
            .map(|r| (r.id.to_string(), r.status, r.chip.to_string()))
            .collect()
    }

    fn versions(&self, id: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join(id))
            .map(|rd| {
                rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn device(&self, id: &str, status: DeviceStatus, offer: Option<SdkOffer>) {
        let entry = DeviceEntry {
            id: DeviceId(id.into()),
            provider: "wooting-rgb".into(),
            name: "Wooting 80HE".into(),
            usb: (0x31E3, 0x1400),
            status,
            layout: None,
            caps: None,
            sdk_offer: offer.map(Box::new),
            switch: None,
        };
        self.app
            .handle(Incoming::Event(Event::DeviceChanged(entry)));
    }
}

fn status_of(rig: &Rig, id: &str) -> SdkStatus {
    rig.rows().into_iter().find(|r| r.0 == id).unwrap().1
}

fn reload(id: &str) -> Request {
    Request::ReloadProvider { id: id.into() }
}

fn unload(id: &str) -> Request {
    Request::UnloadProvider { id: id.into() }
}

#[test]
fn the_sdk_flow_through_the_window() {
    let rig = Rig::new();
    let model = rig.model();
    let sdk = rig.sdk();
    let wooting = led_core::device::SdkOffer {
        provider: "wooting-rgb".into(),
        name: "Wooting RGB SDK".into(),
        vendor: "Wooting".into(),
        version: "1.8.0".into(),
        license: "MPL-2.0".into(),
        license_url: "https://example.test/wooting-rgb/license".into(),
        download_host: "dl.example.test".into(),
        size: 180_000,
        sha256: "00".into(),
        requires: None,
    };
    rig.device("d1", DeviceStatus::SdkMissing, Some(wooting));

    // ---- The Devices screen: a keyboard that needs its SDK, and the three states of the list ----
    model.set_screen(Screen::Devices);
    settle();
    let row = |id: &str, status, chip: &str| (id.to_owned(), status, chip.to_owned());
    assert_eq!(
        rig.rows(),
        [
            row("wooting-rgb", SdkStatus::NotInstalled, "Not installed"),
            row("razer-chroma", SdkStatus::Installed, "Installed v3.1.0"),
            row("corsair-icue", SdkStatus::Update, "Update available v4.1.0"),
        ]
    );
    assert_eq!(
        model.get_devices().row_data(0).unwrap().install_label,
        "Install Wooting support"
    );
    assert_eq!(
        sdk.get_update_text(),
        "Corsair iCUE SDK 4.1.0 is available. You have 4.0.0."
    );
    shot_both("sdk-devices", &model);

    // ---- The strip over the stage offers the same install ----
    model.set_screen(Screen::Lighting);
    settle();
    assert_eq!(model.get_banner_action(), "Install support");
    shot_both("sdk-banner", &model);
    model.set_screen(Screen::Devices);

    // ---- Consent: from the row's button, then Cancel, then from the banner ----
    sdk.invoke_install_device("d1".into());
    assert_eq!(sdk.get_phase(), SdkPhase::Consent);
    assert_eq!(sdk.get_title(), "Install Wooting support?");
    let facts: Vec<(String, String)> = sdk
        .get_facts()
        .iter()
        .map(|f| (f.label.to_string(), f.value.to_string()))
        .collect();
    assert!(
        facts
            .iter()
            .any(|f| f.0 == "Download" && f.1.ends_with("KB from dl.example.test")),
        "{facts:?}"
    );
    assert!(
        facts
            .iter()
            .any(|f| f.0 == "Installs to" && f.1.contains("wooting-rgb")),
        "{facts:?}"
    );
    shot_both("sdk-consent", &model);
    sdk.invoke_cancel_clicked();
    settle();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert!(
        rig.jobs.borrow().is_empty() && rig.asked.borrow().is_empty(),
        "Cancel starts nothing"
    );
    model.set_screen(Screen::Lighting);
    model.invoke_banner_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::Consent);
    model.set_screen(Screen::Devices);

    // ---- Download: the bar fills while the worker runs ----
    sdk.invoke_primary_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::Working);
    assert_eq!(rig.jobs.borrow().len(), 1, "one worker, started at once");
    let total: u64 = 180_000 + 22 + 100;
    rig.app.sdk_msg(Msg::Progress {
        job: 1,
        done: (total * 45).div_ceil(100),
        total,
    });
    assert!(
        (sdk.get_progress() - 0.45).abs() < 0.01,
        "{}",
        sdk.get_progress()
    );
    assert!(
        sdk.get_stage().starts_with("Downloading… "),
        "{}",
        sdk.get_stage()
    );
    assert_eq!(rig.rows()[0].2, "Installing 45 %");
    shot_both("sdk-progress", &model);

    // ---- The network is down: plain words and Retry ----
    let url = url_of("wooting-rgb", "1.8.0");
    let zip = rig.net.routes.lock().unwrap().remove(&url).unwrap();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::Failed);
    assert_eq!(
        sdk.get_error(),
        "Couldn't reach dl.example.test. Check your internet connection and try again."
    );
    assert_eq!(status_of(&rig, "wooting-rgb"), SdkStatus::Error);
    assert!(
        rig.asked.borrow().is_empty(),
        "the daemon is not asked about a download that failed"
    );
    shot_both("sdk-error-network", &model);

    // ---- Retry with the network back: installed, loaded, confirmed ----
    rig.net.routes.lock().unwrap().insert(url, zip);
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert_eq!(*rig.asked.borrow(), [reload("wooting-rgb")]);
    assert_eq!(model.get_snack_text(), "Wooting RGB SDK 1.8.0 installed");
    assert_eq!(status_of(&rig, "wooting-rgb"), SdkStatus::Installed);
    assert_eq!(rig.versions("wooting-rgb"), ["1.8.0"]);
    rig.asked.borrow_mut().clear();

    // ---- Update: installed beside the old one, loaded, and only then the old one is deleted ----
    sdk.invoke_update("corsair-icue".into());
    assert_eq!(sdk.get_title(), "Update Corsair iCUE SDK?");
    shot_both("sdk-update-consent", &model);
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(*rig.asked.borrow(), [reload("corsair-icue")]);
    assert_eq!(rig.versions("corsair-icue"), ["4.1.0"]);
    assert_eq!(status_of(&rig, "corsair-icue"), SdkStatus::Installed);
    assert_eq!(sdk.get_update_text(), "", "nothing left to update");
    rig.asked.borrow_mut().clear();

    // ---- A load that fails puts things back: Razer is removed, then installed with a daemon that refuses ----
    sdk.invoke_remove("razer-chroma".into());
    assert_eq!(sdk.get_phase(), SdkPhase::ConfirmRemove);
    assert_eq!(sdk.get_title(), "Remove Razer Chroma SDK?");
    shot_both("sdk-remove", &model);
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert_eq!(
        *rig.asked.borrow(),
        [unload("razer-chroma"), reload("razer-chroma")]
    );
    assert_eq!(status_of(&rig, "razer-chroma"), SdkStatus::NotInstalled);
    assert!(rig.versions("razer-chroma").is_empty());
    rig.asked.borrow_mut().clear();

    *rig.refuse_reload.borrow_mut() = Some("Windows blocked the library".into());
    sdk.invoke_install("razer-chroma".into());
    sdk.invoke_primary_clicked();
    rig.pump();
    assert_eq!(sdk.get_phase(), SdkPhase::Failed);
    assert!(
        sdk.get_error().contains("Windows blocked the library"),
        "{}",
        sdk.get_error()
    );
    assert_eq!(status_of(&rig, "razer-chroma"), SdkStatus::Error);
    assert!(
        rig.versions("razer-chroma").is_empty(),
        "a failed first install leaves nothing behind"
    );
    shot_both("sdk-error-load", &model);
    sdk.invoke_cancel_clicked();
    *rig.refuse_reload.borrow_mut() = None;
    rig.asked.borrow_mut().clear();

    // ---- Cancel during the download: no daemon request, no files ----
    sdk.invoke_install("razer-chroma".into());
    sdk.invoke_primary_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::Working);
    sdk.invoke_cancel_clicked();
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    rig.pump();
    assert!(rig.asked.borrow().is_empty());
    assert!(rig.versions("razer-chroma").is_empty());

    // ---- `--install <id>` of what is installed and current: a snack, no dialog ----
    rig.app.open_install("wooting-rgb");
    assert_eq!(sdk.get_phase(), SdkPhase::None);
    assert_eq!(model.get_snack_text(), "Wooting RGB SDK is up to date");

    // ---- The tray's "install support" prompt reaches an open window as an event ----
    rig.app.handle(Incoming::Event(Event::OpenInstall {
        provider: "razer-chroma".into(),
    }));
    assert_eq!(sdk.get_phase(), SdkPhase::Consent);
    assert_eq!(sdk.get_title(), "Install Razer support?");
    sdk.invoke_cancel_clicked();

    // ---- The daily check: once per 24 h, only while the setting is on ----
    rig.refreshes.store(0, Ordering::Relaxed);
    let settings = |on: bool| Settings {
        check_sdk_updates: on,
        ..Settings::default()
    };
    let load = |on: bool| {
        rig.app.handle(Incoming::Reply(
            Tag::GetSettings,
            Response::Settings(settings(on)),
        ));
        rig.pump();
        rig.refreshes.load(Ordering::Relaxed)
    };
    assert_eq!(load(false), 0, "the setting is off");
    assert_eq!(load(true), 1, "first check");
    assert_eq!(load(true), 1, "the same day: no second request");
    rig.now.set(rig.now.get() + 86_400 - 1);
    assert_eq!(load(true), 1, "one second short of a day");
    rig.now.set(rig.now.get() + 1);
    assert_eq!(load(true), 2, "a day later");
    // The open window asks again on its own: the hourly tick runs the same throttle.
    rig.now.set(rig.now.get() + 86_400);
    CLOCK_MS.fetch_add(3_600_000, Ordering::Relaxed);
    slint::platform::update_timers_and_animations();
    rig.pump();
    assert_eq!(
        rig.refreshes.load(Ordering::Relaxed),
        3,
        "the hourly tick found it due"
    );
}
