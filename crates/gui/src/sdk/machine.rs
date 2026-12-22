//! The install, update and remove flow as a pure state machine: no thread, no file, no pipe. Each input (a click, a
//! progress report, a daemon reply) moves it and returns the [`Action`]s the controller must carry out; the reply to
//! each action comes back as the next input. One flow at a time, shown in one dialog.
//!
//! ```text
//! install/update: Consent -> Downloading -> Loading -> Finishing -> Idle
//!                              |  (fresh catalog differs)  \-> load failed: Finishing -> Failed (undone)
//!                              \-> Consent (new offer)  |  Failed  |  Idle (cancelled)
//! remove:         ConfirmRemove -> Removing(Unloading -> Deleting) -> Idle   |  Failed (SDK put back)
//! ```

use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicBool, atomic::Ordering},
};

use catalog::Installation;
use led_core::{device::SdkOffer, ipc::Request};

use super::{
    backend::Cancel,
    job::{Failure, FinalOp, Wanted},
    library::Library,
};

pub type JobId = u64;

/// Which daemon request a reply belongs to (carried in `Tag::Sdk`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    /// `ReloadProvider` for the version just installed.
    Load,
    /// `ReloadProvider` that puts the older version back after a failure. Nobody waits for it.
    Restore,
    /// `UnloadProvider` before the files go.
    Unload,
    /// `ReloadProvider` after a removal, so the keyboards show that they need a driver. Nobody waits for it.
    Refresh,
}

/// Something for the controller to do.
#[derive(Debug, Clone)]
pub enum Action {
    /// On a worker thread: [`job::install`](super::job::install).
    Download {
        job: JobId,
        wanted: Wanted,
        cancel: Cancel,
    },
    /// On a worker thread: [`job::finalize`](super::job::finalize).
    Finalize {
        job: JobId,
        provider: String,
        op: FinalOp,
    },
    Daemon {
        job: JobId,
        step: Step,
        request: Request,
    },
    /// A short confirmation at the bottom of the window.
    Snack(String),
}

/// The title of a failed install, or of a failed update.
fn not_installed(from: Option<&String>) -> String {
    match from {
        Some(_) => "The update didn't install".into(),
        None => "The driver didn't install".into(),
    }
}

#[derive(Debug, Clone)]
pub enum Retry {
    Install {
        offer: SdkOffer,
        from: Option<String>,
    },
    Remove {
        provider: String,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The new version loaded.
    Kept,
    /// It did not: the daemon's words, and whether an older version is to be put back.
    Undone { why: String, had_previous: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveStage {
    Unloading,
    Deleting,
}

#[derive(Debug, Clone)]
pub enum Flow {
    Idle,
    Consent {
        offer: SdkOffer,
        /// The installed version an update replaces.
        from: Option<String>,
        note: Option<String>,
    },
    Downloading {
        job: JobId,
        offer: SdkOffer,
        from: Option<String>,
        done: u64,
        total: u64,
        cancel: Cancel,
    },
    Loading {
        job: JobId,
        offer: SdkOffer,
        from: Option<String>,
        had_previous: bool,
    },
    Finishing {
        job: JobId,
        offer: SdkOffer,
        from: Option<String>,
        outcome: Outcome,
    },
    Failed {
        title: String,
        message: String,
        retry: Retry,
    },
    ConfirmRemove {
        provider: String,
        name: String,
    },
    Removing {
        job: JobId,
        provider: String,
        name: String,
        stage: RemoveStage,
    },
}

/// What `open_install` found.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    Consent,
    /// Installed at the newest version the catalog lists: nothing to offer.
    UpToDate,
    /// Another dialog or job is on: the request is dropped.
    Busy,
    /// The user cancelled a download of this SDK and its worker has not reported yet: it may still be writing files
    /// of this provider, so no new job starts until it has.
    Stopping,
}

#[derive(Debug)]
pub struct Machine {
    flow: Flow,
    next_job: JobId,
    /// The last failure per provider, for its row, and whether an update failed; cleared when a new job starts.
    errors: BTreeMap<String, (String, bool)>,
    /// Worker jobs (a download or a file change) that have not reported yet, with the provider they touch. Cancel
    /// returns the dialog to idle at once, but the worker is still running until its result arrives.
    inflight: BTreeMap<JobId, String>,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            flow: Flow::Idle,
            next_job: 1,
            errors: BTreeMap::new(),
            inflight: BTreeMap::new(),
        }
    }
}

impl Machine {
    /// A worker job of `provider` is still running: see [`Opened::Stopping`].
    pub fn stopping(&self, provider: &str) -> bool {
        self.inflight.values().any(|p| p == provider)
    }

    pub fn flow(&self) -> &Flow {
        &self.flow
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.flow, Flow::Idle)
    }

    /// The failure shown on `provider`'s row, if its last job failed.
    pub fn error_of(&self, provider: &str) -> Option<&str> {
        self.errors.get(provider).map(|(why, _)| why.as_str())
    }

    /// The last failure was of an update: the version before it is still there.
    pub fn update_failed(&self, provider: &str) -> bool {
        self.errors.get(provider).is_some_and(|&(_, update)| update)
    }

    /// The provider a running or open flow is about.
    pub fn provider(&self) -> Option<&str> {
        match &self.flow {
            Flow::Idle => None,
            Flow::Consent { offer, .. }
            | Flow::Downloading { offer, .. }
            | Flow::Loading { offer, .. }
            | Flow::Finishing { offer, .. } => Some(&offer.provider),
            Flow::Failed { retry, .. } => Some(match retry {
                Retry::Install { offer, .. } => &offer.provider,
                Retry::Remove { provider, .. } => provider,
            }),
            Flow::ConfirmRemove { provider, .. } | Flow::Removing { provider, .. } => {
                Some(provider)
            }
        }
    }

    /// Opens the consent dialog of `provider`: an install, or an update when an older version is there.
    pub fn open_install(&mut self, library: &Library, provider: &str) -> Result<Opened, Failure> {
        if !self.is_idle() {
            return Ok(Opened::Busy);
        }
        if self.stopping(provider) {
            return Ok(Opened::Stopping);
        }
        let offer = library.offer(provider).ok_or(Failure::Unlisted)?;
        let from = library.installed.get(provider).cloned();
        if from.is_some() && library.update_for(provider).is_none() {
            return Ok(Opened::UpToDate);
        }
        self.flow = Flow::Consent {
            offer,
            from,
            note: None,
        };
        Ok(Opened::Consent)
    }

    /// Opens the "Remove?" dialog. False when `provider` is not installed, something else is on or a cancelled job
    /// of it is still stopping.
    pub fn open_remove(&mut self, library: &Library, provider: &str) -> bool {
        let name = library.catalog.provider(provider).map(|p| p.name.clone());
        match name {
            Some(name)
                if self.is_idle()
                    && !self.stopping(provider)
                    && library.installed.contains_key(provider) =>
            {
                self.flow = Flow::ConfirmRemove {
                    provider: provider.to_owned(),
                    name,
                };
                true
            }
            _ => false,
        }
    }

    /// The primary button: Install, Update, Remove or Retry.
    pub fn confirm(&mut self) -> Vec<Action> {
        if self.provider().is_some_and(|p| self.stopping(p)) {
            return Vec::new();
        }
        match std::mem::replace(&mut self.flow, Flow::Idle) {
            Flow::Consent { offer, from, .. }
            | Flow::Failed {
                retry: Retry::Install { offer, from },
                ..
            } => self.start_download(offer, from),
            Flow::ConfirmRemove { provider, name }
            | Flow::Failed {
                retry: Retry::Remove { provider, name },
                ..
            } => self.start_remove(provider, name),
            other => {
                self.flow = other;
                Vec::new()
            }
        }
    }

    /// Cancel, Escape or the scrim. Only a dialog that asks, a failure, or a running download can be left: once the
    /// files are in place the flow has to finish so the daemon and the disk agree.
    pub fn cancel(&mut self) {
        match &self.flow {
            Flow::Consent { .. } | Flow::Failed { .. } | Flow::ConfirmRemove { .. } => {
                self.flow = Flow::Idle;
            }
            Flow::Downloading { cancel, .. } => {
                cancel.store(true, Ordering::Relaxed);
                self.flow = Flow::Idle;
            }
            _ => {}
        }
    }

    fn start_download(&mut self, offer: SdkOffer, from: Option<String>) -> Vec<Action> {
        let job = self.new_job(&offer.provider);
        let cancel: Cancel = Arc::new(AtomicBool::new(false));
        let wanted = Wanted::of(&offer);
        self.inflight.insert(job, offer.provider.clone());
        self.flow = Flow::Downloading {
            job,
            total: offer.size,
            offer,
            from,
            done: 0,
            cancel: cancel.clone(),
        };
        vec![Action::Download {
            job,
            wanted,
            cancel,
        }]
    }

    fn start_remove(&mut self, provider: String, name: String) -> Vec<Action> {
        let job = self.new_job(&provider);
        let request = Request::UnloadProvider {
            id: provider.clone(),
        };
        self.flow = Flow::Removing {
            job,
            provider,
            name,
            stage: RemoveStage::Unloading,
        };
        vec![Action::Daemon {
            job,
            step: Step::Unload,
            request,
        }]
    }

    /// A file change on a worker, which counts as running until its result arrives.
    fn finalize_action(&mut self, job: JobId, provider: String, op: FinalOp) -> Action {
        self.inflight.insert(job, provider.clone());
        Action::Finalize { job, provider, op }
    }

    fn new_job(&mut self, provider: &str) -> JobId {
        self.errors.remove(provider);
        let job = self.next_job;
        self.next_job += 1;
        job
    }

    fn fail(&mut self, provider: &str, title: String, message: String, retry: Retry) {
        let update = matches!(retry, Retry::Install { from: Some(_), .. });
        self.errors
            .insert(provider.to_owned(), (message.clone(), update));
        self.flow = Flow::Failed {
            title,
            message,
            retry,
        };
    }

    /// A progress report of the download. Reports of a job that is over are ignored.
    pub fn progress(&mut self, job: JobId, done_now: u64, total_now: u64) {
        if let Flow::Downloading {
            job: current,
            done,
            total,
            ..
        } = &mut self.flow
            && *current == job
        {
            *done = done_now;
            *total = total_now;
        }
    }

    /// The worker's answer to [`Action::Download`]. A late `Ok` for a job the user cancelled has put files on disk
    /// that nobody asked for: they are undone.
    pub fn downloaded(
        &mut self,
        job: JobId,
        provider: &str,
        result: Result<Installation, Failure>,
    ) -> Vec<Action> {
        self.inflight.remove(&job);
        let Flow::Downloading {
            job: current,
            offer,
            from,
            ..
        } = &self.flow
        else {
            return self.undo_stale(job, provider, result);
        };
        if *current != job {
            return self.undo_stale(job, provider, result);
        }
        let (offer, from) = (offer.clone(), from.clone());
        match result {
            Ok(installation) => {
                let request = Request::ReloadProvider {
                    id: offer.provider.clone(),
                };
                self.flow = Flow::Loading {
                    job,
                    offer,
                    from,
                    had_previous: installation.replaced.is_some(),
                };
                vec![Action::Daemon {
                    job,
                    step: Step::Load,
                    request,
                }]
            }
            Err(Failure::Cancelled) => {
                self.flow = Flow::Idle;
                Vec::new()
            }
            Err(Failure::Changed(fresh)) => {
                // The button of an update says so.
                let button = if from.is_some() { "Update" } else { "Install" };
                self.flow = Flow::Consent {
                    offer: *fresh,
                    from,
                    note: Some(format!(
                        "The list of drivers changed while you were looking. Check the new version, then choose {button}."
                    )),
                };
                Vec::new()
            }
            Err(failure) => {
                let title = not_installed(from.as_ref());
                self.fail(
                    &offer.provider.clone(),
                    title,
                    failure.message(),
                    Retry::Install { offer, from },
                );
                Vec::new()
            }
        }
    }

    /// The result of a job nobody waits for (cancelled). It is undone while the provider still counts as busy, so a
    /// newer job never meets its files.
    fn undo_stale(
        &mut self,
        job: JobId,
        provider: &str,
        result: Result<Installation, Failure>,
    ) -> Vec<Action> {
        match result {
            Ok(installation) => {
                let op = FinalOp::Undo {
                    had_previous: installation.replaced.is_some(),
                };
                vec![self.finalize_action(job, provider.to_owned(), op)]
            }
            Err(_) => Vec::new(),
        }
    }

    /// The daemon's answer to an [`Action::Daemon`].
    pub fn daemon_replied(
        &mut self,
        job: JobId,
        step: Step,
        result: Result<(), String>,
    ) -> Vec<Action> {
        match (&self.flow, step) {
            (
                Flow::Loading {
                    job: current,
                    offer,
                    from,
                    had_previous,
                },
                Step::Load,
            ) if *current == job => {
                let (offer, from, had_previous) = (offer.clone(), from.clone(), *had_previous);
                let (outcome, op) = match result {
                    Ok(()) => (Outcome::Kept, FinalOp::Commit),
                    Err(why) => (
                        Outcome::Undone { why, had_previous },
                        FinalOp::Undo { had_previous },
                    ),
                };
                let provider = offer.provider.clone();
                self.flow = Flow::Finishing {
                    job,
                    offer,
                    from,
                    outcome,
                };
                vec![self.finalize_action(job, provider, op)]
            }
            (
                Flow::Removing {
                    job: current,
                    provider,
                    name,
                    stage: RemoveStage::Unloading,
                },
                Step::Unload,
            ) if *current == job => match result {
                Ok(()) => {
                    let provider = provider.clone();
                    self.flow = Flow::Removing {
                        job,
                        provider: provider.clone(),
                        name: name.clone(),
                        stage: RemoveStage::Deleting,
                    };
                    vec![self.finalize_action(job, provider, FinalOp::Uninstall)]
                }
                Err(why) => {
                    let (provider, name) = (provider.clone(), name.clone());
                    self.fail(
                        &provider.clone(),
                        "The driver is still installed".into(),
                        Failure::Daemon(why).message(),
                        Retry::Remove { provider, name },
                    );
                    Vec::new()
                }
            },
            (_, Step::Restore | Step::Refresh) => {
                if let Err(why) = result {
                    log::info!("daemon: {why}");
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The worker's answer to [`Action::Finalize`].
    pub fn finalized(&mut self, job: JobId, result: Result<(), Failure>) -> Vec<Action> {
        self.inflight.remove(&job);
        match &self.flow {
            Flow::Finishing {
                job: current,
                offer,
                from,
                outcome,
            } if *current == job => {
                let (offer, from, outcome) = (offer.clone(), from.clone(), outcome.clone());
                match outcome {
                    Outcome::Kept => {
                        if let Err(e) = result {
                            // The new version works; the old folder stays until the next update removes it.
                            log::warn!("cannot delete the previous SDK version: {}", e.message());
                        }
                        self.flow = Flow::Idle;
                        let text = match from {
                            Some(_) => format!("{} updated to {}", offer.name, offer.version),
                            None => format!("{} {} installed", offer.name, offer.version),
                        };
                        vec![Action::Snack(text)]
                    }
                    Outcome::Undone { why, had_previous } => {
                        if let Err(e) = result {
                            log::warn!("cannot undo the install: {}", e.message());
                        }
                        let request = Request::ReloadProvider {
                            id: offer.provider.clone(),
                        };
                        let title = not_installed(from.as_ref());
                        let message = Failure::Load(why).message();
                        let provider = offer.provider.clone();
                        self.fail(&provider, title, message, Retry::Install { offer, from });
                        if had_previous {
                            vec![Action::Daemon {
                                job,
                                step: Step::Restore,
                                request,
                            }]
                        } else {
                            Vec::new()
                        }
                    }
                }
            }
            Flow::Removing {
                job: current,
                provider,
                name,
                stage: RemoveStage::Deleting,
            } if *current == job => {
                let (provider, name) = (provider.clone(), name.clone());
                let reload = Request::ReloadProvider {
                    id: provider.clone(),
                };
                match result {
                    Ok(()) => {
                        self.flow = Flow::Idle;
                        vec![
                            Action::Daemon {
                                job,
                                step: Step::Refresh,
                                request: reload,
                            },
                            Action::Snack(format!("{name} removed")),
                        ]
                    }
                    Err(failure) => {
                        self.fail(
                            &provider.clone(),
                            "The driver is still installed".into(),
                            failure.message(),
                            Retry::Remove { provider, name },
                        );
                        // The SDK was unloaded: load it again so the keyboards keep working.
                        vec![Action::Daemon {
                            job,
                            step: Step::Restore,
                            request: reload,
                        }]
                    }
                }
            }
            _ => Vec::new(),
        }
    }
}
