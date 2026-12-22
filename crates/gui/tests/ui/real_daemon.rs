//! The window against the daemon's own profile rules: its engine and IPC server, headless, on a pipe and in a folder
//! of this test alone.

use std::{
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

use crate::support::{Sent, StubHost, open_window, recorder, settle, shell};
use gui::{
    LayersUi, LooksUi, MainWindow,
    app::{App, LookState, Tag},
    client::Incoming,
    preset_list,
};
use led_core::{
    APP_VERSION, ProfileId,
    device::Event,
    ipc::{Request, Response, handshake, read_frame, write_frame},
    preset::Preset,
    profile::ProfileList,
};
use platform::ipc::{self, IpcStream};
use slint::ComponentHandle as _;

/// One connection, read and written by the test itself: nothing happens between two calls.
struct Pipe {
    stream: IpcStream,
    events: VecDeque<Event>,
}

impl Pipe {
    fn connect(label: &str) -> Self {
        let mut stream = ipc::connect_labeled(Some(label)).expect("the daemon listens");
        handshake(&mut stream, APP_VERSION).expect("hello");
        Self {
            stream,
            events: VecDeque::new(),
        }
    }

    /// The reply to `request`; the events read on the way wait in `events`.
    fn ask(&mut self, request: &Request) -> Response {
        write_frame(&mut self.stream, request).expect("write");
        loop {
            match read_frame(&mut self.stream).expect("read") {
                Response::Event(event) => self.events.push_back(event),
                reply => return reply,
            }
        }
    }

    fn list(&mut self) -> ProfileList {
        match self.ask(&Request::ListProfiles) {
            Response::Profiles(list) => list,
            other => panic!("{other:?}"),
        }
    }
}

/// A GUI process: the window, its controller and its connection.
struct Gui {
    pipe: Pipe,
    window: MainWindow,
    app: Rc<App>,
    sent: Sent,
}

impl Gui {
    fn open(label: &str, host: &Rc<StubHost>) -> Self {
        let pipe = Pipe::connect(label);
        let window = open_window();
        let sent: Sent = Rc::default();
        let app = App::new(&window, recorder(&sent), host.clone());
        Self {
            pipe,
            window,
            app,
            sent,
        }
    }

    /// The strength slider of the selected layer.
    fn strength(&self, value: f32) {
        self.window
            .global::<LayersUi<'_>>()
            .invoke_strength_edited(value);
    }

    /// Sends the oldest waiting request and hands the app its reply.
    fn step(&mut self) -> bool {
        if self.sent.borrow().is_empty() {
            return false;
        }
        let (request, tag): (Request, Tag) = self.sent.borrow_mut().remove(0);
        let reply = self.pipe.ask(&request);
        self.app.handle(Incoming::Reply(tag, reply));
        true
    }

    /// Lets the app and the daemon talk until `done`. The daemon writes a reply before the events that happened
    /// first, so each round asks once more to be given them.
    fn until(&mut self, what: &str, done: impl Fn(&App) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            settle();
            while self.step() {}
            self.pipe.ask(&Request::GetSettings);
            let quiet = self.pipe.events.is_empty();
            while let Some(event) = self.pipe.events.pop_front() {
                self.app.handle(Incoming::Event(event));
            }
            if quiet && self.sent.borrow().is_empty() && done(&self.app) {
                return;
            }
            assert!(Instant::now() < end, "never happened: {what}");
        }
    }

    /// The window closes: what `run` does, then the process and its pipe are gone.
    fn close(self) {
        self.app.flush_drafts();
    }
}

fn names(app: &App) -> Vec<String> {
    app.my_looks().into_iter().map(|l| l.name).collect()
}

fn id_of(app: &App, name: &str) -> ProfileId {
    app.my_looks()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no look {name}: {:?}", names(app)))
        .id
}

/// The head names `name` in `state`, and every look is read.
fn head_is(name: &'static str, state: LookState) -> impl Fn(&App) -> bool {
    move |app| {
        let head = app.look_head();
        head.name == name
            && head.state == state
            && head.id.is_some()
            && app.my_looks().iter().all(|l| !l.layers.is_empty())
    }
}

fn preset(id: &str) -> Preset {
    preset_list::built_in(id).unwrap_or_else(|| panic!("no built-in {id}"))
}

fn in_use(key: &str) -> LookState {
    LookState::Preset { key: key.into() }
}

/// The opacity of the top layer of the draft.
fn opacity(app: &App) -> f32 {
    app.draft_profile().expect("a draft").layers[0].opacity
}

#[test]
fn looks_against_the_real_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let label = format!("gui-test-{}", std::process::id());
    daemon::serve_headless(&label, dir.path()).expect("a headless daemon");
    let host = Rc::new(StubHost::default());
    let mut tray = Pipe::connect(&label);
    let mut gui = Gui::open(&label, &host);

    // First run: the daemon's one profile is a preset in use, not a look.
    gui.until("the first profile", head_is("Default", in_use("")));
    assert!(gui.app.look_head().first_run);
    assert!(names(&gui.app).is_empty());

    // Two new looks; the first one's leftover, the daemon's "Default", goes away.
    gui.app.new_look("Desk");
    gui.until("Desk", head_is("Desk", LookState::Saved));
    gui.app.new_look("Couch");
    gui.until("Couch", head_is("Couch", LookState::Saved));
    assert_eq!(names(&gui.app), ["Couch", "Desk"]);
    assert_eq!(tray.list().profiles.len(), 2);
    let (desk, couch) = (id_of(&gui.app, "Desk"), id_of(&gui.app, "Couch"));

    // Edit, switch away and back: the changes stay with their look and reach the daemon again.
    gui.strength(0.5);
    gui.until("the edit", head_is("Couch", LookState::Edited));
    assert!(tray.list().active.unsaved, "the keyboard shows the edit");
    gui.app.use_look(&desk);
    gui.until("Desk again", head_is("Desk", LookState::Saved));
    assert!(!tray.list().active.unsaved);
    assert!(gui.app.my_looks()[0].not_saved);
    gui.app.use_look(&couch);
    gui.until("Couch again", head_is("Couch", LookState::Edited));
    assert_eq!(opacity(&gui.app), 0.5);
    assert!(tray.list().active.unsaved);

    // The tray switches: the window follows and keeps the changes.
    assert_eq!(
        tray.ask(&Request::SetActiveProfile { id: desk.clone() }),
        Response::Ok
    );
    gui.until("the tray's choice", head_is("Desk", LookState::Saved));
    assert_eq!(
        tray.ask(&Request::SetActiveProfile { id: couch.clone() }),
        Response::Ok
    );
    gui.until("the tray's way back", head_is("Couch", LookState::Edited));
    assert!(tray.list().active.unsaved);

    // Close and reopen, with an edit still waiting for its tick.
    gui.strength(0.25);
    gui.close();
    let mut gui = Gui::open(&label, &host);
    gui.until("the changes", head_is("Couch", LookState::Edited));
    assert_eq!(opacity(&gui.app), 0.25);
    assert!(tray.list().active.unsaved);

    // Save.
    gui.app.save_profile();
    gui.until("the save", head_is("Couch", LookState::Saved));
    let saved = tray.ask(&Request::GetProfile { id: couch.clone() });
    assert!(
        matches!(&saved, Response::Profile(p) if p.layers[0].opacity == 0.25),
        "{saved:?}"
    );
    assert!(!tray.list().active.unsaved);

    // A preset, another one, then an edit: only the edited one is kept.
    gui.app
        .use_preset("builtin/profile/aurora", &preset("profile/aurora"));
    gui.until(
        "Aurora",
        head_is("Aurora", in_use("builtin/profile/aurora")),
    );
    assert_eq!(names(&gui.app), ["Couch", "Desk"]);
    assert_eq!(tray.list().profiles.len(), 3);
    gui.app
        .use_preset("builtin/profile/wasd-focus", &preset("profile/wasd-focus"));
    gui.until(
        "WASD focus",
        head_is("WASD focus", in_use("builtin/profile/wasd-focus")),
    );
    assert_eq!(tray.list().profiles.len(), 3, "Aurora's profile is gone");
    gui.strength(0.75);
    gui.until("the edit", head_is("WASD focus", LookState::Edited));
    assert_eq!(names(&gui.app), ["Couch", "Desk", "WASD focus"]);
    assert_eq!(
        shell(&gui.window).get_toast_text(),
        "WASD focus is in My looks now"
    );
    gui.app.revert_profile();
    gui.until("the undo", head_is("WASD focus", LookState::Saved));
    assert!(!tray.list().active.unsaved);

    // Delete and undo.
    let wasd = id_of(&gui.app, "WASD focus");
    gui.app.ask_delete_look(&wasd);
    gui.window.global::<LooksUi<'_>>().invoke_dialog_accepted();
    gui.until("Desk takes over", head_is("Desk", LookState::Saved));
    assert_eq!(names(&gui.app), ["Couch", "Desk"]);
    shell(&gui.window).invoke_toast_clicked();
    gui.until(
        "WASD focus is back",
        head_is("WASD focus", LookState::Saved),
    );
    assert_eq!(names(&gui.app), ["Couch", "Desk", "WASD focus"]);

    // The last look goes too, although the daemon keeps its last profile: "Warm white" takes over.
    for name in ["Couch", "Desk", "WASD focus"] {
        let id = id_of(&gui.app, name);
        gui.app.ask_delete_look(&id);
        gui.window.global::<LooksUi<'_>>().invoke_dialog_accepted();
        gui.until("the delete", move |app| !names(app).contains(&name.into()));
    }
    let warm = in_use(preset_list::WARM_WHITE);
    gui.until("Warm white", head_is("Warm white", warm.clone()));
    assert_eq!(tray.list().profiles.len(), 1);
    shell(&gui.window).invoke_toast_clicked();
    gui.until("the last delete undone", |app| names(app).len() == 1);

    // Killed after the daemon made the profile of a preset, before the GUI heard of it: one look too many, and
    // nothing lost.
    gui.until("quiet", |_| true);
    gui.app
        .use_preset("builtin/profile/aurora", &preset("profile/aurora"));
    let (request, _) = gui.sent.borrow_mut().remove(0);
    assert!(
        matches!(request, Request::ImportProfile { .. }),
        "{request:?}"
    );
    assert!(matches!(gui.pipe.ask(&request), Response::Profile(_)));
    drop(gui);
    let mut gui = Gui::open(&label, &host);
    gui.until("after the kill", |app| {
        app.look_head().id.is_some() && names(app).len() == 2
    });
    assert!(names(&gui.app).contains(&"Aurora".into()));
}
