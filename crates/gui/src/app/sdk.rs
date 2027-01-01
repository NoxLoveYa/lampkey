//! The vendor SDK flow on the UI thread: Slint callbacks go into the install state machine (`crate::sdk`), the
//! actions it returns are carried out (a worker job, a request to the daemon, a snack), and what it shows is copied
//! into the `Sdk` global. Nothing here blocks: the download and the file changes run on worker threads and come back
//! as [`Msg`]s through [`App::sdk_msg`]; the daemon's replies come back through `Tag::Sdk`.
//!
//! Wiring for a daemon "open the install dialog" event: call [`App::open_install`] with the provider id from
//! `App::handle`. `lampkey --gui --install <id>` calls it once at start.

use std::{rc::Rc, time::Duration};

use led_core::DeviceId;
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};

use super::{App, Tag};
use crate::{
    MenuRow, Sdk, SdkFact, SdkPhase, devices,
    sdk::{
        Env, Msg,
        library::Library,
        machine::{Action, Flow, JobId, Machine, Opened, Outcome, Step},
        view::{self, Phase, Row},
    },
};

/// How often an open window asks whether the daily check is due. The 24 hour throttle itself is in `sdk::throttle`.
const CHECK_EVERY: Duration = Duration::from_secs(3600);

pub(crate) struct SdkCtl {
    env: Env,
    machine: Machine,
    library: Library,
    /// "Later" on the update banner: hidden until the window is opened again.
    later: bool,
    /// "Update" of the banner: once an update ends well, the next one is asked for.
    update_next: bool,
    facts: Rc<VecModel<SdkFact>>,
    timer: Timer,
}

fn phase(phase: Phase) -> SdkPhase {
    match phase {
        Phase::None => SdkPhase::None,
        Phase::Consent => SdkPhase::Consent,
        Phase::Working => SdkPhase::Working,
        Phase::Failed => SdkPhase::Failed,
        Phase::ConfirmRemove => SdkPhase::ConfirmRemove,
    }
}

/// What the menu of the other drivers offers.
pub(crate) enum Offered {
    Install(Row),
    Update(Row),
    Remove(Row),
}

impl Offered {
    pub(super) fn row(&self) -> MenuRow {
        let (verb, row) = match self {
            Offered::Install(row) => ("Install", row),
            Offered::Update(row) => ("Update", row),
            Offered::Remove(row) => ("Remove", row),
        };
        MenuRow {
            text: format!("{verb} {}", row.name).into(),
            sub: row.line.as_str().into(),
            ..MenuRow::default()
        }
    }
}

impl App {
    /// Turns the driver flow on. Without it (no data folder) the setup knows no driver and every request to install
    /// says so.
    pub fn enable_sdk(&self, env: Env) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        // Leftovers of an earlier run (a library that was in use, a crash) go before the first list is read.
        env.backend.installs.sweep();
        let library = Library::read(&env.backend);
        let ctl = SdkCtl {
            env,
            machine: Machine::default(),
            library,
            later: false,
            update_next: false,
            facts: Rc::new(VecModel::default()),
            timer: Timer::default(),
        };
        let sdk = window.global::<Sdk>();
        sdk.set_facts(ModelRc::from(ctl.facts.clone()));
        let weak = self.me.clone();
        ctl.timer.start(TimerMode::Repeated, CHECK_EVERY, {
            let weak = weak.clone();
            move || {
                if let Some(app) = weak.upgrade() {
                    app.sdk_check_due();
                    app.update_look_due();
                }
            }
        });
        macro_rules! on {
            ($register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = weak.clone();
                sdk.$register(move |$($arg),*| {
                    if let Some($a) = weak.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_primary_clicked, |a| a.sdk_primary());
        on!(on_cancel_clicked, |a| a.sdk_cancel());
        on!(on_open_url, |a, url| a.sdk_open_url(&url));
        on!(on_update_all, |a| a.sdk_update_next());
        on!(on_later, |a| a.sdk_later());
        *self.sdk.borrow_mut() = Some(ctl);
        self.sdk_sync();
    }

    /// Opens the consent dialog of `provider` (an update when an older version is installed).
    pub fn open_install(&self, provider: &str) {
        let opened = {
            let mut guard = self.sdk.borrow_mut();
            let Some(ctl) = guard.as_mut() else {
                drop(guard);
                self.show_error(
                    "Can't install a driver: Lampkey could not find its data folder on this computer.",
                );
                return;
            };
            ctl.library = Library::read(&ctl.env.backend);
            ctl.update_next = false;
            let opened = ctl.machine.open_install(&ctl.library, provider);
            (opened, ctl.library.offer(provider).map(|o| o.name))
        };
        match opened {
            (Ok(Opened::Consent), _) => self.sdk_sync(),
            (Ok(Opened::UpToDate), name) => {
                let name = name.unwrap_or_else(|| provider.to_owned());
                self.toast(&format!("{name} is up to date"));
            }
            // The dialog of this driver is on screen already; another one needs words.
            (Ok(Opened::Busy), _) => {
                let other = self
                    .sdk
                    .borrow()
                    .as_ref()
                    .is_some_and(|c| c.machine.provider() != Some(provider));
                if other {
                    self.toast("Another driver is busy. Try again when it is done.");
                }
            }
            (Ok(Opened::Stopping), _) => {
                self.toast("Still stopping the last download. Try again in a moment.");
            }
            (Err(failure), _) => self.show_error(&failure.message()),
        }
    }

    /// "Install driver" of a keyboard: the one its offer names.
    pub(crate) fn install_for_device(&self, device: &DeviceId) {
        let provider = self
            .entry(device)
            .and_then(|e| devices::install_offer(&e).map(|o| o.provider.clone()));
        if let Some(provider) = provider {
            self.open_install(&provider);
        }
    }

    fn sdk_primary(&self) {
        let actions = self
            .sdk
            .borrow_mut()
            .as_mut()
            .map(|c| c.machine.confirm())
            .unwrap_or_default();
        self.sdk_run(actions);
        self.sdk_sync();
    }

    fn sdk_cancel(&self) {
        if let Some(ctl) = self.sdk.borrow_mut().as_mut() {
            ctl.machine.cancel();
        }
        self.sdk_sync();
    }

    pub(super) fn sdk_open_remove(&self, provider: &str) {
        let stopping = self.sdk.borrow_mut().as_mut().is_some_and(|ctl| {
            ctl.library = Library::read(&ctl.env.backend);
            let stopping = ctl.machine.stopping(provider);
            if !stopping {
                ctl.machine.open_remove(&ctl.library, provider);
            }
            stopping
        });
        if stopping {
            self.toast("Still stopping the last download. Try again in a moment.");
        }
        self.sdk_sync();
    }

    /// The drivers this computer can have, as the setup shows them.
    pub(super) fn driver_rows(&self) -> Vec<Row> {
        let guard = self.sdk.borrow();
        guard
            .as_ref()
            .map(|ctl| view::rows(&ctl.library, &ctl.machine))
            .unwrap_or_default()
    }

    /// What can be done with the drivers besides `own`.
    pub(super) fn other_drivers(&self, own: Option<&str>) -> Vec<Offered> {
        let mut out = Vec::new();
        for row in self.driver_rows() {
            if own == Some(row.id.as_str()) {
                continue;
            }
            if row.can_install {
                out.push(Offered::Install(row));
                continue;
            }
            if row.can_update {
                out.push(Offered::Update(row.clone()));
            }
            if row.can_remove {
                out.push(Offered::Remove(row));
            }
        }
        out
    }

    pub(super) fn sdk_offered(&self, offered: &Offered) {
        match offered {
            Offered::Install(row) | Offered::Update(row) => self.open_install(&row.id),
            Offered::Remove(row) => self.sdk_open_remove(&row.id),
        }
    }

    /// Links of the dialog open in the browser; only the web, whatever the catalog says.
    fn sdk_open_url(&self, url: &str) {
        if !url.starts_with("https://") {
            return;
        }
        if let Err(e) = platform::url::open(url) {
            log::error!("cannot open {url}: {e}");
            self.show_error("Couldn't open the link in your browser.");
        }
    }

    /// "Update" of the banner: asks for the first of the updates, and after it for the next.
    fn sdk_update_next(&self) {
        let first = self.sdk.borrow().as_ref().and_then(|c| {
            c.library
                .updates()
                .into_iter()
                .next()
                .map(|update| update.provider)
        });
        if let Some(provider) = first {
            self.open_install(&provider);
            if let Some(ctl) = self.sdk.borrow_mut().as_mut() {
                ctl.update_next = true;
            }
        }
    }

    fn sdk_later(&self) {
        if let Some(ctl) = self.sdk.borrow_mut().as_mut() {
            ctl.later = true;
        }
        self.sdk_sync();
    }

    /// The daemon answered a request of the flow.
    pub(crate) fn sdk_daemon_replied(&self, job: JobId, step: Step, result: Result<(), String>) {
        let actions = self
            .sdk
            .borrow_mut()
            .as_mut()
            .map(|c| c.machine.daemon_replied(job, step, result))
            .unwrap_or_default();
        self.sdk_run(actions);
        self.sdk_sync();
    }

    /// A worker reported. Runs on the UI thread (the poster hops there with `invoke_from_event_loop`).
    pub fn sdk_msg(&self, msg: Msg) {
        let mut next = false;
        let actions = {
            let mut guard = self.sdk.borrow_mut();
            let Some(ctl) = guard.as_mut() else { return };
            match msg {
                Msg::Progress { job, done, total } => {
                    ctl.machine.progress(job, done, total);
                    Vec::new()
                }
                Msg::Downloaded {
                    job,
                    provider,
                    result,
                } => {
                    ctl.library.reread(&ctl.env.backend);
                    ctl.machine.downloaded(job, &provider, result)
                }
                Msg::Finalized { job, result } => {
                    let updating = matches!(
                        ctl.machine.flow(),
                        Flow::Finishing {
                            from: Some(_),
                            outcome: Outcome::Kept,
                            ..
                        }
                    );
                    let actions = ctl.machine.finalized(job, result);
                    next = updating && ctl.update_next && ctl.machine.is_idle();
                    // The files changed and the check may have stored a newer catalog.
                    ctl.library = Library::read(&ctl.env.backend);
                    actions
                }
                Msg::Checked { result } => {
                    match result {
                        Ok(catalog) => {
                            ctl.library.catalog = catalog;
                            ctl.library.reread(&ctl.env.backend);
                        }
                        // Offline or the server is down: nothing to tell, the next day asks again.
                        Err(why) => log::info!("SDK update check failed: {why}"),
                    }
                    Vec::new()
                }
            }
        };
        self.sdk_run(actions);
        self.sdk_sync();
        if next {
            self.sdk_update_next();
        }
    }

    /// The daemon loaded or unloaded an SDK: the installed versions may differ from what the list shows.
    pub(crate) fn sdk_provider_changed(&self) {
        if let Some(ctl) = self.sdk.borrow_mut().as_mut() {
            ctl.library.reread(&ctl.env.backend);
        }
        self.sdk_sync();
    }

    /// Settings arrived (or the hourly tick ran): ask the catalog server once a day, if the setting allows it.
    pub(crate) fn sdk_check_due(&self) {
        if !self.state.borrow().settings.check_sdk_updates {
            return;
        }
        let guard = self.sdk.borrow();
        let Some(ctl) = guard.as_ref() else { return };
        if ctl.machine.is_idle() && ctl.env.check_due() {
            ctl.env.mark_checked();
            ctl.env.check();
        }
    }

    fn sdk_run(&self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Download {
                    job,
                    wanted,
                    cancel,
                } => {
                    if let Some(ctl) = self.sdk.borrow().as_ref() {
                        ctl.env.download(job, wanted, cancel);
                    }
                }
                Action::Finalize { job, provider, op } => {
                    if let Some(ctl) = self.sdk.borrow().as_ref() {
                        ctl.env.finalize(job, provider, op);
                    }
                }
                Action::Daemon { job, step, request } => {
                    self.send(request, Tag::Sdk(job, step));
                }
                Action::Snack(text) => self.toast(&text),
            }
        }
    }

    /// Copies what the flow shows into the `Sdk` global and the setup. The dialog keeps its last words while it fades
    /// out.
    fn sdk_sync(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let guard = self.sdk.borrow();
        let Some(ctl) = guard.as_ref() else { return };
        let sdk = window.global::<Sdk>();
        let dialog = view::dialog(&ctl.machine, &ctl.library, ctl.env.backend.installs.dir());
        if dialog.phase != Phase::None {
            sdk.set_title(dialog.title.into());
            sdk.set_body(dialog.body.into());
            sdk.set_note(dialog.note.into());
            sdk.set_primary(dialog.primary.into());
            sdk.set_cancel_text(dialog.cancel_text.into());
            sdk.set_can_cancel(dialog.can_cancel);
            sdk.set_progress(dialog.progress);
            sdk.set_stage(dialog.stage.into());
            sdk.set_error(dialog.error.into());
            ctl.facts.set_vec(
                dialog
                    .facts
                    .into_iter()
                    .map(|f| SdkFact {
                        label: f.label.into(),
                        value: f.value.into(),
                        link_text: f.link_text.into(),
                        link_url: f.link_url.into(),
                        mono: f.mono,
                    })
                    .collect::<Vec<_>>(),
            );
        }
        sdk.set_phase(phase(dialog.phase));
        let banner = if ctl.later {
            String::new()
        } else {
            view::update_banner(&ctl.library, &ctl.machine)
        };
        let banner = slint::SharedString::from(banner);
        sdk.set_update_text(banner.clone());
        self.notices.update(&window, banner);
        drop(guard);
        self.sync_setup();
    }
}
