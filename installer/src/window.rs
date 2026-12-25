//! What the window does: which page is there, and what the buttons, Esc and the close button do on it.

use std::{
    cell::{Cell, RefCell},
    io,
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

use nuk::Kit;
use slint::{
    CloseRequestResponse, ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel,
    platform::WindowEvent,
};

use crate::{
    Page, Screen, Setup, SetupSwitch, SetupWindow, Shell,
    app::{APP_VERSION, SWITCHES, Switch},
    autostart, daemon,
    engine::{self, Failure, Job, News, Step, Why},
    installed::{self, Installed},
    words::{self, Task},
};

/// What the window is opened for.
#[derive(Default)]
pub struct About {
    pub remove: bool,
    pub installed: Option<Installed>,
    /// What the app takes on the disk.
    pub bytes: u64,
    /// The switches that are on. Without it they are as they were, or as the app wants them.
    pub tasks: Option<String>,
    /// The folders of the app, those that are there.
    pub data: Vec<PathBuf>,
    pub delete_data: bool,
    /// Lampkey: nothing is to be done, and this is why: the window only says so.
    pub refused: Option<Why>,
}

/// Does a job somewhere else and tells its news, the end last.
type Work = Box<dyn Fn(Job, Sender<News>)>;

pub struct Ui {
    pub window: SetupWindow,
    pub kit: Kit,
    about: About,
    task: Task,
    work: Work,
    step: Cell<Step>,
    /// It was asked to close while it works, and says why it does not.
    closing: Cell<bool>,
    /// The bytes of the data, once they are counted.
    size: RefCell<Option<Receiver<u64>>>,
    news: RefCell<Option<Receiver<News>>>,
    /// Lampkey: the switches as they were shown first.
    shown: RefCell<Vec<bool>>,
    /// Lampkey: the data folders as they were when the job began.
    going: RefCell<Vec<PathBuf>>,
    log: RefCell<Option<PathBuf>>,
    timer: Timer,
}

impl Ui {
    pub fn new(window: SetupWindow, about: About, work: Work) -> Rc<Self> {
        let kit = nuk::attach(&window);
        let task = match &about.installed {
            _ if about.remove => Task::Remove,
            Some(there) if there.version != APP_VERSION => Task::Update,
            _ => Task::Install,
        };
        let ui = Rc::new(Self {
            window,
            kit,
            about,
            task,
            work,
            step: Cell::new(Step::Prepare),
            closing: Cell::new(false),
            size: RefCell::default(),
            news: RefCell::default(),
            shown: RefCell::default(),
            going: RefCell::default(),
            log: RefCell::default(),
            timer: Timer::default(),
        });
        ui.connect();
        ui.ask();
        ui
    }

    /// The size on the cards comes later: a large folder takes a while.
    pub fn count_data(&self, size: Receiver<u64>) {
        self.size.replace(Some(size));
    }

    fn connect(self: &Rc<Self>) {
        let on = |f: fn(&Self)| {
            let ui = Rc::downgrade(self);
            move || {
                if let Some(ui) = ui.upgrade() {
                    f(&ui);
                }
            }
        };
        let setup = self.setup();
        setup.on_main(on(Self::main));
        setup.on_other(on(Self::leave));
        setup.on_link(on(Self::show_log));
        setup.on_chosen(on_choice(self));
        self.window.global::<Shell>().on_escape(on(Self::leave));
        let ui = Rc::downgrade(self);
        self.window.window().on_close_requested(move || {
            let Some(ui) = ui.upgrade().filter(|ui| ui.page() == Page::Work) else {
                return CloseRequestResponse::HideWindow;
            };
            ui.closing.set(true);
            ui.show(words::working(ui.task, ui.step.get(), true));
            CloseRequestResponse::KeepWindowShown
        });
        let tick = Duration::from_millis(100);
        self.timer.start(TimerMode::Repeated, tick, on(Self::look));
    }

    fn setup(&self) -> Setup<'_> {
        self.window.global()
    }

    fn page(&self) -> Page {
        self.setup().get_screen().page
    }

    fn show(&self, screen: Screen) {
        if self.setup().get_screen() != screen {
            self.setup().set_screen(screen);
        }
    }

    /// Several times a second.
    fn look(&self) {
        match self.page() {
            Page::Work => {
                while let Some(news) = received(&self.news) {
                    self.told(news);
                }
            }
            Page::Ask => {
                if let Some(bytes) = received(&self.size) {
                    // Row by row: a card with the focus keeps it.
                    let cards = self.setup().get_choices();
                    for (row, card) in words::choices(Some(bytes)).into_iter().enumerate() {
                        cards.set_row_data(row, card);
                    }
                }
                // The app may be opened or closed meanwhile.
                self.refresh();
            }
            Page::Done | Page::Failed => {}
        }
    }

    fn ask(&self) {
        let (about, setup) = (&self.about, self.setup());
        setup.set_bar(words::bar(about.remove).into());
        if let Some(why) = &about.refused {
            let why = why.clone();
            self.show(words::failed(self.task, &Failure { why, log: None }));
            return;
        }
        if about.remove && !about.data.is_empty() {
            setup.set_choices(ModelRc::from(words::choices(None)));
            setup.set_choice(about.delete_data.into());
        }
        if !about.remove {
            let on = |switch: &Switch| match (&about.tasks, &about.installed) {
                (Some(tasks), _) => tasks.split(',').any(|task| task == switch.task),
                // Lampkey: its own settings turn this one on and off too.
                (None, Some(there)) if switch.task == autostart::TASK => {
                    autostart::is_on(&there.dir)
                }
                (None, Some(there)) => there.tasks.iter().any(|task| task == switch.task),
                (None, None) => switch.on,
            };
            self.shown.replace(SWITCHES.iter().map(on).collect());
            let shown = self.shown.borrow();
            let switches = SWITCHES
                .iter()
                .zip(shown.iter())
                .map(|(switch, on)| SetupSwitch {
                    text: switch.text.into(),
                    on: *on,
                });
            setup.set_switches(ModelRc::new(switches.collect::<VecModel<_>>()));
        }
        self.refresh();
    }

    fn refresh(&self) {
        let about = &self.about;
        let there = about.installed.as_ref();
        // Lampkey: a portable copy is closed too.
        let running = there.is_some_and(Installed::runs) || daemon::runs();
        self.show(if about.remove {
            words::remove(!about.data.is_empty(), self.deletes(), running)
        } else {
            words::install(there, running, about.bytes)
        });
    }

    /// The data is to go too.
    fn deletes(&self) -> bool {
        !self.about.data.is_empty() && self.setup().get_choice() == 1
    }

    fn main(&self) {
        match self.page() {
            Page::Ask => self.begin(),
            Page::Failed
                if self.about.refused.is_none()
                    && (self.log.borrow().is_some() || !self.about.remove) =>
            {
                self.begin()
            }
            Page::Done if self.task != Task::Remove => self.start_app(),
            Page::Failed | Page::Done => self.leave(),
            Page::Work => {}
        }
    }

    fn begin(&self) {
        let job = if self.about.remove {
            Job::Remove {
                delete_data: self.deletes(),
            }
        } else {
            let rows: Vec<bool> = self
                .setup()
                .get_switches()
                .iter()
                .map(|row| row.on)
                .collect();
            // Lampkey: /TASKS= writes and removes the autostart entry (setup.iss). So it is passed for what somebody
            // chose, on the command line or with the switch, and on a first installation, where what is shown has to
            // be what happens.
            let chosen = self.about.tasks.is_some()
                || self.about.installed.is_none()
                || rows != *self.shown.borrow();
            let tasks = chosen.then(|| {
                let on = SWITCHES.iter().zip(&rows).filter(|(_, on)| **on);
                let on: Vec<&str> = on.map(|(switch, _)| switch.task).collect();
                on.join(",")
            });
            Job::Install { tasks }
        };
        let (tell, news) = channel();
        self.news.replace(Some(news));
        self.going.replace(installed::data());
        self.closing.set(false);
        self.told(News::Step(Step::Prepare));
        (self.work)(job, tell);
    }

    fn told(&self, news: News) {
        let setup = self.setup();
        match news {
            News::Step(step) => {
                self.step.set(step);
                setup.set_doing(words::step(step).into());
                setup.set_unknown(step != Step::Copy);
                setup.set_progress(0.0);
                setup.set_amount("".into());
                self.show(words::working(self.task, step, self.closing.get()));
            }
            News::Progress(done) => {
                setup.set_progress(done);
                setup.set_amount(format!("{:.0} %", done * 100.0).into());
            }
            News::End(Ok(())) if self.task == Task::Remove => {
                let mut left = self.going.borrow().clone();
                left.retain(|folder| installed::there(folder));
                self.show(words::removed(&left, self.deletes()));
            }
            News::End(Ok(())) => self.show(words::installed(self.task)),
            News::End(Err(failure)) => {
                self.show(words::failed(self.task, &failure));
                self.log.replace(failure.log);
            }
        }
    }

    fn start_app(&self) {
        let started = match installed::find() {
            Some(there) => engine::start(&there),
            None => Err(io::ErrorKind::NotFound.into()),
        };
        match started {
            Ok(()) => self.leave(),
            Err(error) => self.kit.error(&words::not_started(&error)),
        }
    }

    fn show_log(&self) {
        if let Some(Err(error)) = self.log.borrow().as_deref().map(engine::show_file) {
            self.kit.error(&engine::reason(&error));
        }
    }

    /// What the close button does.
    fn leave(&self) {
        let window = self.window.window();
        let _ = window.dispatch_event_with_result(WindowEvent::CloseRequested);
    }
}

fn on_choice(ui: &Rc<Ui>) -> impl Fn(i32) + 'static {
    let ui = Rc::downgrade(ui);
    move |choice| {
        if let Some(ui) = ui.upgrade() {
            ui.setup().set_choice(choice);
            ui.refresh();
        }
    }
}

fn received<T>(from: &RefCell<Option<Receiver<T>>>) -> Option<T> {
    from.borrow().as_ref()?.try_recv().ok()
}
