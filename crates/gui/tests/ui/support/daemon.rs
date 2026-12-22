//! A stand-in for the daemon: it knows the looks and the settings, renders simple frames and answers what the window
//! asks. [`Ctx`] is the window with it.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use gui::{
    MainWindow, Screen,
    app::{App, Tag},
    client::Incoming,
    sample,
};
use led_core::{
    DeviceId, EffectKind, EffectSpec, Frame, KeyId, Layer, Layout, LayoutStatus, LayoutVariant,
    Profile, ProfileId, Rgb, Settings,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, Event},
    ipc::{Request, Response},
    profile::{ActiveProfile, ProfileList},
    profile_file::ProfileFile,
    provider::{Capabilities, LayoutChoice, Lighting},
};
use slint::ComponentHandle;

use super::{Sent, StubHost, go, open_window, recorder, settle};

pub fn entry(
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

pub fn devices() -> Vec<DeviceEntry> {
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

/// Colors the daemon would render for `profile`: a stand-in for the real effects (which land with the merge),
/// good enough to see what the GUI does with a preview frame. Bottom layer first; reactive effects draw nothing
/// while no key is pressed.
pub fn render(profile: &Profile, layout: &Layout) -> Frame {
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

pub struct Fake {
    pub devices: Vec<DeviceEntry>,
    pub layout: Layout,
    pub saved: Vec<Profile>,
    pub active: ProfileId,
    pub draft: Option<Profile>,
    pub keys_down: Vec<KeyId>,
    pub settings: Settings,
    pub made: u32,
}

pub fn pid(id: &str) -> ProfileId {
    ProfileId::new(id).unwrap()
}

pub fn profile(id: &str, name: &str, layers: Vec<Layer>) -> Profile {
    Profile {
        id: pid(id),
        name: name.into(),
        layers,
        fps: None,
        brightness: 1.0,
    }
}

impl Fake {
    pub fn new(layout: Layout) -> Self {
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

    pub fn current(&self) -> &Profile {
        self.draft
            .as_ref()
            .unwrap_or_else(|| self.saved.iter().find(|p| p.id == self.active).unwrap())
    }

    pub fn saved(&self, id: &ProfileId) -> Option<&Profile> {
        self.saved.iter().find(|p| &p.id == id)
    }

    pub fn preview(&self) -> Incoming<Tag> {
        Incoming::Event(Event::Preview {
            device: DeviceId("d1".into()),
            frame: render(self.current(), &self.layout),
            keys_down: self.keys_down.clone(),
        })
    }

    pub fn active_event(&self) -> Incoming<Tag> {
        Incoming::Event(Event::ActiveProfile(ActiveProfile {
            id: self.active.clone(),
            unsaved: self.draft.is_some(),
        }))
    }

    pub fn list(&self) -> ProfileList {
        let mut profiles: Vec<_> = self.saved.iter().map(Profile::summary).collect();
        profiles.sort_by_key(|p| p.name.to_lowercase());
        ProfileList {
            profiles,
            active: ActiveProfile {
                id: self.active.clone(),
                unsaved: self.draft.is_some(),
            },
            skipped: Vec::new(),
            unread: false,
        }
    }

    pub fn new_id(&mut self) -> ProfileId {
        self.made += 1;
        pid(&format!("made-{}", self.made))
    }

    /// The daemon's answer to `request`, then the events that follow it.
    pub fn answer(&mut self, request: &Request) -> (Response, Vec<Incoming<Tag>>) {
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
                None => (Response::Error("no such look".into()), vec![]),
            },
            Request::PreviewProfile(p) => {
                if p.id != self.active {
                    return (Response::Error("not the look in use".into()), vec![]);
                }
                self.draft = Some(p.clone());
                (Response::Ok, vec![self.active_event(), self.preview()])
            }
            Request::SaveProfile(p) => {
                if self.saved(&p.id).is_none() {
                    return (Response::Error("no such look".into()), vec![]);
                }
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
            Request::DeleteUnused { id } if *id == self.active => {
                (Response::Error("on the keyboard".into()), vec![])
            }
            Request::DeleteProfile { id } | Request::DeleteUnused { id } => {
                if self.saved.len() == 1 {
                    let why = "the last look cannot be deleted";
                    return (Response::Error(why.into()), vec![]);
                }
                self.saved.retain(|p| &p.id != id);
                let mut events = vec![changed()];
                if &self.active == id {
                    self.active = self.saved[0].id.clone();
                    self.draft = None;
                    events.push(self.active_event());
                }
                (Response::Ok, events)
            }
            Request::ImportProfile { json } => {
                let id = self.new_id();
                let mut p = match ProfileFile::parse(id, json) {
                    Ok(p) => p,
                    Err(e) => return (Response::Error(e.to_string()), vec![]),
                };
                // A taken name gets " 2", " 3", ... as in the daemon.
                let base = p.name.clone();
                for n in 2.. {
                    if !self
                        .saved
                        .iter()
                        .any(|s| s.name.eq_ignore_ascii_case(&p.name))
                    {
                        break;
                    }
                    p.name = format!("{base} {n}");
                }
                self.saved.push(p.clone());
                (Response::Profile(p), vec![changed()])
            }
            Request::ExportProfile { id } => match self.saved(id) {
                Some(p) => (
                    Response::ProfileJson(ProfileFile::from_profile(p).to_json().unwrap()),
                    vec![],
                ),
                None => (Response::Error("no such look".into()), vec![]),
            },
            Request::GetSettings => (Response::Settings(self.settings.clone()), vec![]),
            Request::SetSettings(s) => {
                self.settings = s.clone();
                (Response::Ok, vec![])
            }
            _ => (Response::Ok, vec![]),
        }
    }
}

/// The window, its controller and the daemon.
pub struct Ctx {
    pub window: MainWindow,
    pub app: Rc<App>,
    pub sent: Sent,
    pub fake: Rc<RefCell<Fake>>,
    pub host: Rc<StubHost>,
}

impl Ctx {
    /// A new window; the daemon was not answered yet and there is no keyboard.
    pub fn new() -> Self {
        Self::with_host(Rc::new(StubHost::default()))
    }

    /// A new window on the machine of `host`: what an earlier one left in its data folder is there.
    pub fn with_host(host: Rc<StubHost>) -> Self {
        let window = open_window();
        let about = window.global::<gui::SettingsUi>();
        about.set_version("0.1.0".into());
        about.set_licence("MIT OR Apache-2.0".into());
        about.set_repo_url("https://example.invalid/repo".into());
        let fake = Rc::new(RefCell::new(Fake::new(sample::ansi_60(false))));
        let sent: Sent = Rc::default();
        let app = App::new(&window, recorder(&sent), host.clone());
        Self {
            window,
            app,
            sent,
            fake,
            host,
        }
    }

    /// The keyboards of [`devices`] are connected, the look "Gaming" is on the first one, and `screen` is on show.
    pub fn on(screen: Screen) -> Self {
        let c = Self::new();
        c.fake.borrow_mut().devices = devices();
        c.pump();
        go(&c.window, screen);
        c.pump();
        c
    }

    /// What the window asked the daemon and nobody answered.
    pub fn take(&self) -> Vec<(Request, Tag)> {
        std::mem::take(&mut *self.sent.borrow_mut())
    }

    /// A folder of this test alone.
    pub fn files(&self) -> PathBuf {
        self.host.dir.path().to_path_buf()
    }

    /// The pixels of the keyboard on the stage.
    pub fn picture(&self) -> Vec<u8> {
        let stage = self.window.global::<gui::Stage>();
        stage.get_picture().to_rgb8().unwrap().as_bytes().to_vec()
    }

    /// Lets timers run, then answers everything the GUI asked until it asks no more. Returns what it asked.
    pub fn pump(&self) -> Vec<Request> {
        settle();
        let mut log = Vec::new();
        loop {
            let batch = self.take();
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

    pub fn previews(log: &[Request]) -> Vec<&Profile> {
        log.iter()
            .filter_map(|r| match r {
                Request::PreviewProfile(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    /// The tray chooses another look.
    pub fn tray(&self, id: &str) {
        let request = Request::SetActiveProfile { id: pid(id) };
        let (_, events) = self.fake.borrow_mut().answer(&request);
        for event in events {
            self.app.handle(event);
        }
        self.pump();
    }

    pub fn draft(&self) -> Profile {
        self.app.draft_profile().expect("a draft is loaded")
    }

    pub fn pushed_preview(&self) {
        let event = self.fake.borrow().preview();
        self.app.handle(event);
    }
}

pub fn paint_keys(p: &Profile, layer: usize) -> usize {
    match &p.layers[layer].effect {
        EffectSpec::Paint { keys } => keys.len(),
        other => panic!("not a paint layer: {other:?}"),
    }
}

pub fn kinds(p: &Profile) -> Vec<EffectKind> {
    p.layers.iter().map(|l| l.effect.kind()).collect()
}
