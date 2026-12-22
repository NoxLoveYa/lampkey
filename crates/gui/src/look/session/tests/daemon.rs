//! A daemon in memory, with the rules of `daemon/src/engine/profiles.rs`, and a rig that carries requests and events
//! between it and a [`Session`] one step at a time, so a test can delay, reorder and refuse.

use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

use led_core::{
    EffectSpec, Layer, Profile, ProfileId, Rgb,
    device::Event,
    ipc::{Request, Response},
    profile::{ActiveProfile, ProfileList},
    profile_file::ProfileFile,
};
use tempfile::TempDir;

use super::super::{Notice, Out, Session, Tag};

pub struct Daemon {
    pub profiles: BTreeMap<ProfileId, Profile>,
    pub active: ProfileId,
    /// The draft of the connection.
    pub preview: Option<Profile>,
    pub refuse: Option<fn(&Request) -> bool>,
    /// Sent and not handled yet.
    pub queue: VecDeque<(Request, Tag)>,
    pub events: Vec<Event>,
    next: u32,
}

impl Daemon {
    /// One profile per name, each its own colour; the first is active.
    fn new(names: &[&str]) -> Self {
        let mut daemon = Daemon {
            profiles: BTreeMap::new(),
            active: ProfileId::new("none").unwrap(),
            preview: None,
            refuse: None,
            queue: VecDeque::new(),
            events: Vec::new(),
            next: 0,
        };
        for (i, name) in names.iter().enumerate() {
            let id = daemon.fresh();
            let mut profile = Profile::new(id.clone(), *name);
            // "Default" alone is as the daemon makes it on first start.
            let color = match *name {
                "Default" => Rgb::new(0x60, 0xb6, 0xfa),
                _ => Rgb::new(i as u8, 2, 3),
            };
            profile.layers = vec![Layer::new(EffectSpec::solid(color))];
            daemon.profiles.insert(id.clone(), profile);
            if i == 0 {
                daemon.active = id;
            }
        }
        daemon
    }

    fn fresh(&mut self) -> ProfileId {
        self.next += 1;
        ProfileId::new(format!("p{}", self.next)).unwrap()
    }

    pub fn id(&self, name: &str) -> ProfileId {
        let found = self.profiles.values().find(|p| p.name == name);
        found.unwrap_or_else(|| panic!("no {name}")).id.clone()
    }

    pub fn get(&self, name: &str) -> &Profile {
        &self.profiles[&self.id(name)]
    }

    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.profiles.values().map(|p| p.name.as_str()).collect();
        names.sort();
        names
    }

    /// What lights the keyboard.
    pub fn keyboard(&self) -> &Profile {
        self.preview
            .as_ref()
            .unwrap_or_else(|| &self.profiles[&self.active])
    }

    // ---- What the tray or a second window does ----

    pub fn activate(&mut self, id: &ProfileId) {
        self.active = id.clone();
        self.preview = None;
        self.events.push(Event::ActiveProfile(ActiveProfile {
            id: id.clone(),
            unsaved: false,
        }));
    }

    pub fn save(&mut self, profile: Profile) {
        self.profiles.insert(profile.id.clone(), profile);
        self.events.push(Event::ProfilesChanged);
    }

    pub fn delete(&mut self, id: &ProfileId) {
        self.profiles.remove(id);
        if &self.active == id {
            let first = self.ordered()[0].id.clone();
            self.activate(&first);
        }
        self.events.push(Event::ProfilesChanged);
    }

    fn ordered(&self) -> Vec<&Profile> {
        let mut list: Vec<&Profile> = self.profiles.values().collect();
        list.sort_by_key(|p| (p.name.to_lowercase(), p.id.clone()));
        list
    }

    fn handle(&mut self, request: Request) -> Response {
        if self.refuse.is_some_and(|refuse| refuse(&request)) {
            return Response::Error("refused".into());
        }
        let missing = || Response::Error("no such profile".into());
        match request {
            Request::Subscribe(_) => Response::Ok,
            Request::ListProfiles => Response::Profiles(ProfileList {
                profiles: self.ordered().into_iter().map(Profile::summary).collect(),
                active: ActiveProfile {
                    id: self.active.clone(),
                    unsaved: self.preview.is_some(),
                },
            }),
            Request::GetProfile { id } => match self.profiles.get(&id) {
                Some(p) => Response::Profile(p.clone()),
                None => missing(),
            },
            Request::ImportProfile { json } => {
                let id = self.fresh();
                let mut profile = ProfileFile::parse(id, &json).unwrap();
                let base = profile.name.clone();
                let mut n = 2;
                while self
                    .profiles
                    .values()
                    .any(|p| p.name.eq_ignore_ascii_case(&profile.name))
                {
                    profile.name = format!("{base} {n}");
                    n += 1;
                }
                self.save(profile.clone());
                Response::Profile(profile)
            }
            Request::SetActiveProfile { id } => {
                if !self.profiles.contains_key(&id) {
                    return missing();
                }
                self.activate(&id);
                Response::Ok
            }
            Request::PreviewProfile(p) => {
                if p.id != self.active {
                    return Response::Error("not the active profile".into());
                }
                self.preview = Some(p);
                Response::Ok
            }
            Request::RevertProfile => {
                self.preview = None;
                Response::Profile(self.profiles[&self.active].clone())
            }
            Request::SaveProfile(p) => {
                if !self.profiles.contains_key(&p.id) {
                    return missing();
                }
                if self.preview.as_ref().is_some_and(|d| d.id == p.id) {
                    self.preview = None;
                }
                self.save(p);
                Response::Ok
            }
            Request::DeleteProfile { id } => {
                if !self.profiles.contains_key(&id) || self.profiles.len() == 1 {
                    return missing();
                }
                self.delete(&id);
                Response::Ok
            }
            Request::RenameProfile { id, name } => {
                let Some(mut p) = self.profiles.get(&id).cloned() else {
                    return missing();
                };
                p.name = name;
                self.save(p);
                Response::Ok
            }
            other => panic!("the session does not send {other:?}"),
        }
    }
}

/// When the events of a request reach the session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Events {
    BeforeReply,
    AfterReply,
    /// Not until [`Rig::release`].
    Held,
}

pub struct Rig {
    pub dir: TempDir,
    pub session: Session,
    pub daemon: Daemon,
    pub order: Events,
    pub notices: Vec<Notice>,
    pub now: Instant,
}

impl Rig {
    pub fn new(names: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut rig = Rig {
            session: Session::new(dir.path()),
            dir,
            daemon: Daemon::new(names),
            order: Events::AfterReply,
            notices: Vec::new(),
            now: Instant::now(),
        };
        rig.connect();
        rig
    }

    pub fn run(&mut self, out: Vec<Out>) {
        for out in out {
            match out {
                Out::Send(request, tag) => self.daemon.queue.push_back((request, tag)),
                Out::Notice(notice) => self.notices.push(notice),
                Out::Changed => {}
            }
        }
    }

    /// The daemon handles one request and the reply arrives. False when none waits.
    pub fn step(&mut self) -> bool {
        let Some((request, tag)) = self.daemon.queue.pop_front() else {
            return false;
        };
        let response = self.daemon.handle(request);
        if self.order == Events::BeforeReply {
            self.release();
        }
        let out = self.session.reply(tag, response);
        self.run(out);
        if self.order == Events::AfterReply {
            self.release();
        }
        true
    }

    pub fn release(&mut self) {
        for event in std::mem::take(&mut self.daemon.events) {
            let out = self.session.event(&event);
            self.run(out);
        }
    }

    pub fn settle(&mut self) {
        for _ in 0..1000 {
            if !self.step() {
                if self.order != Events::Held && !self.daemon.events.is_empty() {
                    self.release();
                    continue;
                }
                return;
            }
        }
        panic!("the session never comes to rest");
    }

    pub fn connect(&mut self) {
        let out = self.session.connected();
        self.run(out);
        self.settle();
    }

    /// The pipe breaks: requests on the way are lost and the daemon drops the draft of the connection.
    pub fn disconnect(&mut self) {
        let out = self.session.disconnected();
        self.run(out);
        self.daemon.queue.clear();
        self.daemon.events.clear();
        self.daemon.preview = None;
    }

    /// The daemon handles what was sent, but no reply reaches the session.
    pub fn lose_replies(&mut self) {
        while let Some((request, _)) = self.daemon.queue.pop_front() {
            self.daemon.handle(request);
        }
    }

    /// The process ends without a word, then starts again.
    pub fn crash_and_restart(&mut self) {
        self.daemon.queue.clear();
        self.daemon.events.clear();
        self.daemon.preview = None;
        self.session = Session::new(self.dir.path());
        self.connect();
    }

    pub fn restart(&mut self) {
        let out = self.session.close();
        self.run(out);
        self.crash_and_restart();
    }

    // ---- The user ----

    pub fn use_look(&mut self, name: &str) {
        let id = self.daemon.id(name);
        let out = self.session.use_look(&id);
        self.run(out);
    }

    pub fn use_preset(&mut self, key: &str) {
        let preset = crate::preset_list::built_in(key).unwrap();
        let out = self.session.use_preset(key, &preset);
        self.run(out);
    }

    pub fn dim(&mut self, brightness: f32) {
        let mut profile = self.session.shown().expect("something is shown").clone();
        profile.brightness = brightness;
        let out = self.session.edit(profile, self.now);
        self.run(out);
    }

    pub fn do_(&mut self, action: impl FnOnce(&mut Session) -> Vec<Out>) {
        let out = action(&mut self.session);
        self.run(out);
    }

    pub fn wait(&mut self) {
        self.now += Duration::from_millis(500);
        let out = self.session.tick(self.now);
        self.run(out);
    }

    pub fn looks(&self) -> Vec<&str> {
        self.session
            .looks()
            .iter()
            .map(|p| p.name.as_str())
            .collect()
    }

    pub fn draft_file(&self, id: &ProfileId) -> bool {
        self.dir.path().join(format!("drafts/{id}.json")).exists()
    }
}
