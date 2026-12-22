//! Shared by the tests of the switches: a recording daemon, a temp folder for Yours and a fixture list of switches.

use std::{
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};

use catalog::Transport;
use gui::{
    Fetched, Fetcher, MainWindow, Model, PickRow, SwitchSetup, Switches,
    app::{App, Tag},
    client::Incoming,
};
use led_core::{
    DeviceId,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, Event},
    ipc::Request,
    provider::{Capabilities, Lighting},
    switch_index::{Index, IndexEntry},
    switches::{Status, SwitchSetting},
};
use slint::{ComponentHandle, Model as _};

use crate::support::{Sent, StubHost, open_window, recorder, settle};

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
        let window = open_window();

        let dir = tempfile::tempdir().unwrap();
        let yours = dir.path().join("switches");
        let cache = dir.path().join("cache").join("index.json");
        let sent: Sent = Rc::default();
        let host = Rc::new(StubHost::default());
        let app = App::new(&window, recorder(&sent), host.clone());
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
