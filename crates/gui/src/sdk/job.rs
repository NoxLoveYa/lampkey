//! The blocking parts of the flow: the download with its checks, and the file changes that follow a load. They run
//! on a worker thread, never the UI thread, and need no daemon: what has to ask the daemon is the state machine's.

use std::sync::atomic::Ordering;

use catalog::{FetchError, InstallError, Installation};
use led_core::device::SdkOffer;

use super::backend::{Backend, Cancel, Cancellable};

/// What the user agreed to in the consent dialog. A fresh catalog that lists something else sends them back to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub provider: String,
    pub version: String,
    pub sha256: String,
    pub download_host: String,
}

impl Wanted {
    pub fn of(offer: &SdkOffer) -> Self {
        Self {
            provider: offer.provider.clone(),
            version: offer.version.clone(),
            sha256: offer.sha256.clone(),
            download_host: offer.download_host.clone(),
        }
    }
}

/// Why a step stopped, in the words the dialog shows (`message`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The user cancelled the download. Not shown.
    Cancelled,
    /// The fresh catalog lists another build than the one the user saw: show the consent again.
    Changed(Box<SdkOffer>),
    Network {
        host: String,
    },
    Damaged,
    Disk(String),
    /// The catalog has no download for this computer (any more).
    Unlisted,
    Catalog(String),
    /// The daemon could not load the new library.
    Load(String),
    /// The daemon refused an unload.
    Daemon(String),
}

impl Failure {
    pub fn message(&self) -> String {
        match self {
            Failure::Cancelled => String::new(),
            Failure::Changed(_) => "The list of drivers changed while this window was open.".into(),
            Failure::Network { host } => {
                format!("Couldn't reach {host}. Check your internet connection and try again.")
            }
            Failure::Damaged => {
                "The download was damaged or changed; nothing was installed.".into()
            }
            Failure::Disk(why) => format!(
                "Couldn't save the files: {why}. Free some space or check the folder's permissions, then try again."
            ),
            Failure::Unlisted => "There is no driver for this computer yet.".into(),
            Failure::Catalog(why) => {
                format!("The list of drivers could not be checked ({why}); nothing was installed.")
            }
            Failure::Load(why) => format!(
                "The driver was downloaded, but led-setter could not start it: {why}. Everything was put back as it was."
            ),
            Failure::Daemon(why) => format!("The led-setter background app refused: {why}"),
        }
    }
}

/// An install error in the user's words. `host` names the server for a network failure.
fn failure_of(error: InstallError, host: &str) -> Failure {
    match error {
        InstallError::Fetch(FetchError::Network(_) | FetchError::NotFound) => {
            Failure::Network { host: host.into() }
        }
        InstallError::Fetch(FetchError::Io(e)) | InstallError::Io(e) => {
            Failure::Disk(e.to_string())
        }
        InstallError::Fetch(FetchError::TooLarge { .. })
        | InstallError::ArchiveHash { .. }
        | InstallError::EntryHash { .. }
        | InstallError::UnsafeArchive(_)
        | InstallError::MissingEntry(_)
        | InstallError::Zip(_) => Failure::Damaged,
        InstallError::Fetch(FetchError::NotHttps(_)) | InstallError::BadEntry(..) => {
            Failure::Catalog(error.to_string())
        }
        InstallError::State(e) => Failure::Disk(e.to_string()),
        InstallError::NotInstalled(id) => Failure::Disk(format!("{id} is not installed")),
    }
}

/// Fetches a fresh catalog, checks it still lists what the user agreed to, then downloads, verifies and installs it.
/// `progress(done, expected)` runs after each chunk. A fresh catalog that cannot be had (the server is down, the
/// signature or schema does not fit this build, the serial is too low) is logged and the cached or embedded list
/// stands: that list is one this build trusts, and what is installed is checked against its hashes. Cancel ends the
/// catalog request too, as it ends the download.
pub fn install(
    backend: &Backend,
    wanted: &Wanted,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Installation, Failure> {
    let stopped = || cancel.load(Ordering::Relaxed);
    if stopped() {
        return Err(Failure::Cancelled);
    }
    // A folder an earlier uninstall could not delete must not be in this install's way.
    backend.installs.sweep();
    let transport = Cancellable {
        inner: backend.transport.as_ref(),
        cancel: cancel.clone(),
    };
    let catalog = match backend.catalogs.refresh(&transport) {
        Ok(fresh) => fresh,
        Err(_) if stopped() => return Err(Failure::Cancelled),
        Err(e) => {
            log::warn!("no fresh SDK list ({e}); using the one this build already trusts");
            backend.catalogs.current()
        }
    };
    let provider = catalog
        .provider(&wanted.provider)
        .ok_or(Failure::Unlisted)?;
    let artifact = provider
        .artifact_for(
            std::env::consts::OS,
            std::env::consts::ARCH,
            led_core::APP_VERSION,
        )
        .ok_or(Failure::Unlisted)?;
    // The consent dialog named the server too: a catalog that moves the file elsewhere asks again.
    if artifact.version != wanted.version
        || !artifact.sha256.eq_ignore_ascii_case(&wanted.sha256)
        || artifact.host() != wanted.download_host
    {
        let offer = catalog::offer(&catalog, &wanted.provider).ok_or(Failure::Unlisted)?;
        return Err(Failure::Changed(Box::new(offer)));
    }
    backend
        .installs
        .install(&transport, provider, artifact, progress)
        .map_err(|e| {
            if stopped() {
                Failure::Cancelled
            } else {
                failure_of(e, artifact.host())
            }
        })
}

/// A file change the machine asks for once the daemon has answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinalOp {
    /// The new version loaded: delete the one it replaced.
    Commit,
    /// The new version did not load. With an older one behind it, that one is back in force; a first install is
    /// deleted, so a retry starts clean.
    Undo { had_previous: bool },
    /// The user removed the SDK; the daemon has unloaded it.
    Uninstall,
}

pub fn finalize(backend: &Backend, provider: &str, op: &FinalOp) -> Result<(), Failure> {
    let installs = &backend.installs;
    if *op == FinalOp::Uninstall {
        installs.sweep();
    }
    match op {
        FinalOp::Commit => installs.commit(provider),
        FinalOp::Undo { had_previous: true } => installs.rollback(provider),
        FinalOp::Undo {
            had_previous: false,
        }
        | FinalOp::Uninstall => installs.uninstall(provider),
    }
    .map_err(|e| failure_of(e, ""))
}
