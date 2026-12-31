//! The update of the app and the way back, on the UI thread: `crate::update` does the work on its threads, and what it
//! reports is copied into the `UpdateUi` global. The dot on the gear, the group "Lampkey" of Settings and the bug report
//! show it.

use slint::ComponentHandle;

use super::{App, area::on};
use crate::{
    Screen, UpdatePhase, UpdateUi,
    sdk::backend::Cancel,
    update::{
        Env, Msg, is_newer,
        job::Failure,
        may_go_back,
        release::RELEASES,
        report::{KINDS, Report, Sent},
        store::{Found, State},
    },
};

const DAY: u64 = 24 * 60 * 60;

pub(crate) struct UpdateCtl {
    env: Env,
    state: State,
    work: Option<Work>,
    sending: Option<Sending>,
    /// The number of the last job.
    jobs: u32,
}

/// The bug report that the user has just written, on its way to the relay.
struct Sending {
    /// The version to go back to afterwards.
    back: Option<String>,
    /// The same report as an address of GitHub, should the relay not take it.
    url: String,
}

/// An update, or a way back, that is under way.
struct Work {
    job: u32,
    to: String,
    cancel: Cancel,
    done: u64,
    total: u64,
    /// The installer runs: too late to cancel.
    installing: bool,
}

impl UpdateCtl {
    /// The release to offer, if there is one the user has not gone back from.
    fn news(&self) -> Option<&str> {
        let newest = self.state.newest.as_deref()?;
        let known = self.state.skipped.as_deref() == Some(newest);
        (!known && is_newer(newest, &self.env.version)).then_some(newest)
    }

    /// The version the user went back from, while nothing newer is out.
    fn skipped(&self) -> Option<&str> {
        let skipped = self.state.skipped.as_deref()?;
        is_newer(skipped, &self.env.version).then_some(skipped)
    }

    /// Where "Go back" leads.
    fn way_back(&self) -> Option<&str> {
        let previous = self.state.previous.as_deref()?;
        let can = self.env.installed && self.env.key.is_some();
        (can && may_go_back(previous, &self.env.oldest)).then_some(previous)
    }

    fn save(&self) {
        if let Err(e) = self.env.store.write(&self.state) {
            log::warn!("cannot write the state of the update: {e}");
        }
    }

    /// The line under the version when there is nothing new.
    fn status(&self, looks: bool) -> &'static str {
        let now = (self.env.now)();
        if self.env.key.is_none() {
            "Its new versions are on GitHub."
        } else if !looks {
            "It does not look for new versions."
        } else if now.saturating_sub(self.state.answered) < 2 * DAY {
            "Up to date."
        } else {
            "No answer from GitHub yet."
        }
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1e6)
}

impl App {
    /// Turns the update on. Without it Settings shows the version alone.
    pub fn enable_update(&self, env: Env) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let mut state = env.store.read();
        let asked_for = state.installing.is_some();
        let found = state.started(&env.version);
        let kept = [Some(env.version.as_str()), state.previous.as_deref()];
        env.store
            .sweep(&kept.into_iter().flatten().collect::<Vec<_>>());
        let version = env.version.clone();
        let ctl = UpdateCtl {
            env,
            state,
            work: None,
            sending: None,
            jobs: 0,
        };
        ctl.save();
        if let Some(report) = ctl.env.store.report() {
            ctl.env.send(report);
        }
        *self.update.borrow_mut() = Some(ctl);

        let ui = window.global::<UpdateUi<'_>>();
        on!(self, ui, on_update_clicked, |a| a.update_clicked());
        on!(self, ui, on_confirmed, |a| a.update_confirmed());
        on!(self, ui, on_cancel_clicked, |a| a.update_cancel());
        on!(self, ui, on_news_clicked, |a| a.update_news());
        on!(self, ui, on_report_clicked, |a| a.update_report());
        on!(self, ui, on_reported, |a, kind, words| a
            .update_reported(kind, &words));
        self.update_sync();

        // The window was open when the user asked for this, on Settings.
        if asked_for {
            self.go(Screen::Settings);
        }
        match found {
            Found::Updated => self.toast(&format!("Lampkey is now {version}")),
            Found::WentBack => self.toast(&format!("Back on {version}")),
            Found::Failed(to) => self.show_error(&Failure::Installer(1).message(&to)),
            Found::Nothing => {}
        }
    }

    /// Once a day, if the setting allows it.
    pub(crate) fn update_look_due(&self) {
        if !self.state.borrow().settings.check_sdk_updates {
            return;
        }
        let mut guard = self.update.borrow_mut();
        let Some(ctl) = guard.as_mut() else { return };
        let now = (ctl.env.now)();
        // A time in the future is one of a clock that was wrong.
        let due = ctl.state.asked > now || now - ctl.state.asked >= DAY;
        if due && ctl.env.key.is_some() && ctl.work.is_none() {
            ctl.state.asked = now;
            ctl.save();
            ctl.env.look();
        }
    }

    /// Settings is on show: the dot has done its work.
    pub(crate) fn update_seen(&self) {
        if let Some(ctl) = self.update.borrow_mut().as_mut()
            && ctl.state.seen != ctl.state.newest
        {
            ctl.state.seen = ctl.state.newest.clone();
            ctl.save();
        }
        self.update_sync();
    }

    /// The version "Update" or "Try 1.3.0 again" leads to, and whether this copy can install it.
    fn update_target(&self) -> Option<(String, bool)> {
        let guard = self.update.borrow();
        let ctl = guard.as_ref()?;
        let to = ctl.news().or(ctl.skipped())?.to_owned();
        Some((to, ctl.env.installed))
    }

    fn update_clicked(&self) {
        match (self.update_target(), self.window.upgrade()) {
            (Some((_, true)), Some(window)) => {
                window.global::<UpdateUi<'_>>().set_confirming(true);
            }
            (Some((to, false)), _) => self.update_open(&format!("{RELEASES}/tag/v{to}")),
            _ => {}
        }
    }

    fn update_confirmed(&self) {
        if let Some((to, true)) = self.update_target() {
            self.update_start(to);
        }
    }

    fn update_news(&self) {
        let to = (self.update.borrow().as_ref()).and_then(|c| c.news().map(str::to_owned));
        if let Some(to) = to {
            self.update_open(&format!("{RELEASES}/tag/v{to}"));
        }
    }

    fn update_open(&self, url: &str) {
        if let Err(e) = self.host.open_url(url) {
            log::error!("cannot open the browser: {e}");
            self.show_error("Couldn't open the page in your browser.");
        }
    }

    fn update_start(&self, to: String) {
        if let Some(ctl) = self.update.borrow_mut().as_mut()
            && ctl.work.is_none()
        {
            ctl.jobs += 1;
            let cancel = Cancel::default();
            ctl.env.download(ctl.jobs, to.clone(), cancel.clone());
            ctl.work = Some(Work {
                job: ctl.jobs,
                to,
                cancel,
                done: 0,
                total: 0,
                installing: false,
            });
        }
        self.update_sync();
    }

    fn update_cancel(&self) {
        if let Some(ctl) = self.update.borrow_mut().as_mut()
            && let Some(work) = ctl.work.take_if(|work| !work.installing)
        {
            work.cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.update_sync();
    }

    /// "Go back to 1.2.0" or "Report a bug": the same dialog, with or without the way back.
    fn update_report(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<UpdateUi<'_>>();
        ui.set_kind(-1);
        ui.set_words("".into());
        ui.set_keyboard(self.keyboard_words().into());
        ui.set_system(self.host.system().into());
        ui.set_asking(true);
    }

    /// The keyboard on show, with its variant.
    fn keyboard_words(&self) -> String {
        let s = self.state.borrow();
        let entry = s
            .selected
            .as_ref()
            .and_then(|id| s.devices.iter().find(|d| &d.id == id));
        match (entry, &s.layout) {
            (None, _) => "None connected".into(),
            (Some(entry), None) => entry.name.clone(),
            (Some(entry), Some(layout)) => format!("{}, {}", entry.name, layout.variant.label()),
        }
    }

    /// The report goes first: it is there whatever becomes of the way back.
    fn update_reported(&self, kind: i32, words: &str) {
        let Some(kind) = usize::try_from(kind).ok().and_then(|i| KINDS.get(i)) else {
            return;
        };
        let (version, back) = match self.update.borrow().as_ref() {
            Some(ctl) => (ctl.env.version.clone(), ctl.way_back().map(str::to_owned)),
            None => return,
        };
        let report = Report {
            kind,
            words,
            keyboard: &self.keyboard_words(),
            version: &version,
            back_to: back.as_deref(),
            system: &self.host.system(),
        };
        let url = report.url();
        if let Some(ctl) = self.update.borrow_mut().as_mut()
            && ctl.env.send.is_some()
        {
            let json = report.json();
            // Until it is sent: without a connection the next start tries again.
            if let Err(e) = ctl.env.store.keep_report(&json) {
                log::warn!("the report is not kept: {e}");
            }
            ctl.sending = Some(Sending { back, url });
            ctl.env.send(json);
        } else {
            self.update_open(&url);
            if let Some(back) = back {
                self.update_start(back);
            }
        }
        self.update_sync();
    }

    /// Only the report that was just written is spoken of, not one from an earlier day.
    fn update_sent(&self, sent: Sent) {
        let sending = {
            let mut guard = self.update.borrow_mut();
            let Some(ctl) = guard.as_mut() else { return };
            if sent != Sent::Later {
                ctl.env.store.drop_report();
            }
            ctl.sending.take()
        };
        let Some(sending) = sending else { return };
        match sent {
            Sent::Posted => self.toast("Report sent. Thank you!"),
            Sent::Later => self.show_error(
                "Couldn't send the report now. Lampkey tries again the next time you open it.",
            ),
            Sent::Refused => self.update_open(&sending.url),
        }
        if let Some(back) = sending.back {
            self.update_start(back);
        }
    }

    /// A worker reported. Runs on the UI thread.
    pub fn update_msg(&self, msg: Msg) {
        if let Msg::Sent(sent) = msg {
            self.update_sent(sent);
        }
        let mut wrong = None;
        let mut ready = None;
        if let Some(ctl) = self.update.borrow_mut().as_mut() {
            let current = |work: &Option<Work>, job| work.as_ref().is_some_and(|w| w.job == job);
            match msg {
                Msg::Looked(Ok(version)) => {
                    ctl.state.answered = (ctl.env.now)();
                    // One that is older than what was heard of is a list served again: signed, and no news.
                    if let Some(version) = version
                        && (ctl.state.newest.as_deref())
                            .is_none_or(|known| is_newer(&version, known))
                    {
                        ctl.state.newest = Some(version);
                    }
                    ctl.save();
                }
                // Offline, most likely: tomorrow asks again.
                Msg::Looked(Err(why)) => log::info!("no look for a new version: {why}"),
                Msg::Progress { job, done, total } => {
                    if let Some(work) = ctl.work.as_mut().filter(|w| w.job == job) {
                        (work.done, work.total) = (done, total);
                    }
                }
                Msg::Ready { job, setup } if current(&ctl.work, job) => match setup {
                    Ok(setup) => ready = Some((job, setup)),
                    Err(why) => wrong = ctl.work.take().map(|w| why.message(&w.to)),
                },
                Msg::Ended { job, code } if current(&ctl.work, job) => {
                    // After a success the new daemon opens the new window, and this one has closed with the old one.
                    if code != Ok(0) {
                        let why = Failure::Installer(code.unwrap_or_else(|e| {
                            log::error!("cannot start the installer: {e}");
                            -1
                        }));
                        wrong = ctl.work.take().map(|w| why.message(&w.to));
                        ctl.state.installing = None;
                        ctl.save();
                        ctl.env.store.drop_reopen();
                    }
                }
                Msg::Ready { .. } | Msg::Ended { .. } | Msg::Sent(_) => {}
            }
        }
        if let Some((job, setup)) = ready {
            self.update_install(job, setup);
        }
        if let Some(wrong) = wrong.filter(|text| !text.is_empty()) {
            self.show_error(&wrong);
        }
        if self.state.borrow().screen == Screen::Settings {
            self.update_seen();
        } else {
            self.update_sync();
        }
    }

    /// What the installer closes is kept first.
    fn update_install(&self, job: u32, setup: std::path::PathBuf) {
        self.keep_edits();
        let data = self.host.data_dir();
        let mut guard = self.update.borrow_mut();
        let Some(ctl) = guard.as_mut() else { return };
        let Some(work) = ctl.work.as_mut() else {
            return;
        };
        if !(ctl.env.settled)() {
            log::warn!("the copy of the settings may not have the last edits");
        }
        let store = &ctl.env.store;
        // Without the copy that was promised nothing is installed.
        if let Some(data) = data.filter(|dir| dir.is_dir())
            && let Err(e) = store.back_up(&data)
        {
            log::error!("no copy of the settings: {e}");
            ctl.work = None;
            drop(guard);
            self.update_sync();
            self.show_error("Couldn't copy your looks and settings, so nothing was installed.");
            return;
        }
        work.installing = true;
        ctl.state.installing = Some(work.to.clone());
        ctl.save();
        let store = &ctl.env.store;
        if let Err(e) = store.ask_reopen() {
            log::warn!("the window will not open again by itself: {e}");
        }
        ctl.env.install(job, setup);
    }

    pub(crate) fn update_sync(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let guard = self.update.borrow();
        let Some(ctl) = guard.as_ref() else { return };
        let ui = window.global::<UpdateUi<'_>>();
        let (news, skipped) = (ctl.news(), ctl.skipped());
        ui.set_direct(ctl.env.send.is_some());
        ui.set_sending(ctl.sending.is_some());
        ui.set_phase(match (&ctl.work, news, skipped) {
            _ if ctl.sending.is_some() => UpdatePhase::Working,
            (Some(_), ..) => UpdatePhase::Working,
            (None, Some(_), _) => UpdatePhase::Available,
            (None, None, Some(_)) => UpdatePhase::Skipped,
            (None, None, None) => UpdatePhase::Current,
        });
        ui.set_dot(ctl.work.is_none() && news.is_some() && ctl.state.seen != ctl.state.newest);
        ui.set_version(ctl.env.version.as_str().into());
        ui.set_newest(news.or(skipped).unwrap_or_default().into());
        ui.set_previous(ctl.way_back().unwrap_or_default().into());
        ui.set_installed(ctl.env.installed);
        ui.set_status(
            ctl.status(self.state.borrow().settings.check_sdk_updates)
                .into(),
        );
        if ctl.sending.is_some() {
            ui.set_can_cancel(false);
            ui.set_unknown(true);
            ui.set_stage("Sending the report".into());
            ui.set_amount("".into());
        } else if let Some(work) = &ctl.work {
            let whole = work.total > 0 && work.done >= work.total;
            ui.set_can_cancel(!work.installing);
            ui.set_unknown(work.installing || work.total == 0 || whole);
            ui.set_progress(work.done as f32 / work.total.max(1) as f32);
            ui.set_stage(
                if work.installing {
                    format!("Installing {}", work.to)
                } else if whole {
                    "Checking the download".into()
                } else {
                    format!("Downloading {}", work.to)
                }
                .into(),
            );
            let amount = if work.installing || whole || work.total == 0 {
                String::new()
            } else {
                format!("{} of {} MB", megabytes(work.done), megabytes(work.total))
            };
            ui.set_amount(amount.into());
        }
    }
}
