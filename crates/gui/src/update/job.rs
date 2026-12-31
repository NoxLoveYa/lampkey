//! The blocking parts, run on a worker thread: the look for a new version, the download with its checks, the installer.

use std::{
    cell::Cell,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use catalog::{FetchError, Response, Transport};

use super::{
    release::{Release, ReleaseError},
    store::Store,
};
use crate::sdk::backend::{Cancel, Cancellable};

/// The installer is 23 MB in 1.2.0.
const SETUP_LIMIT: u64 = 200 * 1024 * 1024;

/// Why nothing was installed, in the words the window shows (`message`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Not shown.
    Cancelled,
    Network,
    /// This version is not on GitHub, or without a signature.
    Missing,
    Damaged,
    Disk(String),
    /// The installer ended with this code; the app that runs is the one from before.
    Installer(i32),
}

impl Failure {
    pub fn message(&self, version: &str) -> String {
        match self {
            Failure::Cancelled => String::new(),
            Failure::Network => {
                "Couldn't reach GitHub. Check your internet connection and try again.".into()
            }
            Failure::Missing => format!("Lampkey {version} can't be downloaded any more."),
            Failure::Damaged => {
                "The download was damaged or changed; nothing was installed.".into()
            }
            Failure::Disk(why) => format!("Couldn't save the download: {why}"),
            // The code of installer/src/main.rs.
            Failure::Installer(3) => {
                "Another installation is running. Try again when it is done.".into()
            }
            Failure::Installer(_) => {
                format!("Couldn't install {version}. Lampkey is as it was before.")
            }
        }
    }
}

impl From<ReleaseError> for Failure {
    fn from(error: ReleaseError) -> Self {
        log::warn!("release: {error}");
        match error {
            ReleaseError::Fetch(FetchError::NotFound) => Failure::Missing,
            ReleaseError::Fetch(FetchError::Network(_)) => Failure::Network,
            ReleaseError::Fetch(FetchError::Io(e)) => Failure::Disk(e.to_string()),
            _ => Failure::Damaged,
        }
    }
}

fn disk(error: io::Error) -> Failure {
    Failure::Disk(error.to_string())
}

/// The version of the newest release; `None` when that one has no signature, as those before the update came.
pub fn look(transport: &dyn Transport, key: &str) -> Result<Option<String>, String> {
    match Release::newest(transport, key) {
        Ok(release) => Ok(Some(release.version)),
        Err(ReleaseError::Fetch(FetchError::NotFound)) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The installer of `version`, checked: the one that is here already, else from GitHub. `progress(done, total)` runs
/// after each chunk; `total` is 0 when the server does not tell.
pub fn download(
    store: &Store,
    transport: &dyn Transport,
    key: &str,
    version: &str,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, Failure> {
    let transport = Cancellable {
        inner: transport,
        cancel: cancel.clone(),
    };
    let fetched = fetch(store, &transport, key, version, progress);
    // Whatever a cancelled request failed with.
    if cancel.load(Ordering::Relaxed) {
        return Err(Failure::Cancelled);
    }
    fetched
}

fn fetch(
    store: &Store,
    transport: &dyn Transport,
    key: &str,
    version: &str,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, Failure> {
    let release = match store.release(key, version) {
        Some(release) => release,
        None => Release::of(transport, key, version)?,
    };
    let setup = store.setup(&release);
    if is_whole(&setup, &release) {
        return Ok(setup);
    }
    fs::create_dir_all(store.dir()).map_err(disk)?;
    // One name for each download: a cancelled one may still hold its file for a moment.
    let part = tempfile_name(store.dir());
    let got = (|| {
        let mut file = fs::File::create(&part).map_err(disk)?;
        let total = Cell::new(0);
        let sized = Announced {
            inner: transport,
            total: &total,
        };
        let url = release.setup_url();
        catalog::fetch(&sized, &url, SETUP_LIMIT, &mut file, &mut |done| {
            progress(done, total.get())
        })
        .map_err(|e| Failure::from(ReleaseError::from(e)))?;
        file.sync_all().map_err(disk)?;
        drop(file);
        if !is_whole(&part, &release) {
            return Err(Failure::Damaged);
        }
        fs::rename(&part, &setup).map_err(disk)?;
        store.keep(&release).map_err(disk)
    })();
    if got.is_err() {
        let _ = fs::remove_file(&part);
    }
    got.map(|()| setup)
}

fn tempfile_name(dir: &Path) -> PathBuf {
    use std::sync::atomic::AtomicU32;
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{}-{count}.part", std::process::id()))
}

fn is_whole(file: &Path, release: &Release) -> bool {
    catalog::sha256_file(file).is_ok_and(|hash| hash == release.sha256)
}

/// Notes the size the server announces.
struct Announced<'a> {
    inner: &'a dyn Transport,
    total: &'a Cell<u64>,
}

impl Transport for Announced<'_> {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        let response = self.inner.get(url)?;
        self.total.set(response.content_length.unwrap_or(0));
        Ok(response)
    }
}

/// Runs the installer without its window and waits for its exit code. When it works, it closes the daemon and with it
/// this program, so nobody is left to read the answer: the next start finds out (`State::started`).
pub fn run_installer(setup: &Path, log: &Path) -> io::Result<i32> {
    use std::process::{Command, Stdio};

    let mut log_to = std::ffi::OsString::from("/LOG=");
    log_to.push(log);
    let status = Command::new(setup)
        .arg("/SILENT")
        .arg(log_to)
        // Its own folder: that of the app is about to change.
        .current_dir(setup.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.code().unwrap_or(-1))
}
