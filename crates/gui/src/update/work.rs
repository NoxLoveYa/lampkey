//! What the update runs on, injected so that tests have a transport, a folder and an installer of their own.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use catalog::{Http, Transport};

use super::{
    job::{self, Failure},
    report::{self, Sent},
    store::Store,
};
use crate::{
    sdk::backend::Cancel,
    worker::{self, Spawn},
};

/// A worker's report. `job` counts up: what an older one still says is not heard.
#[derive(Debug)]
pub enum Msg {
    /// The version of the newest release.
    Looked(Result<Option<String>, String>),
    Progress {
        job: u32,
        done: u64,
        total: u64,
    },
    /// The installer is here and whole.
    Ready {
        job: u32,
        setup: Result<PathBuf, Failure>,
    },
    /// What became of the bug report.
    Sent(Sent),
    /// The installer has ended, and this program is still there.
    Ended {
        job: u32,
        code: Result<i32, String>,
    },
}

pub type Post = worker::Post<Msg>;
/// Runs the installer with a log file and gives its exit code.
pub type Run = Arc<dyn Fn(&Path, &Path) -> io::Result<i32> + Send + Sync>;

/// Sends a bug report.
pub type SendReport = Arc<dyn Fn(&str) -> Sent + Send + Sync>;

pub struct Env {
    pub store: Arc<Store>,
    pub transport: Arc<dyn Transport + Send + Sync>,
    /// The key that signs releases. Without it no new version is looked for.
    pub key: Option<String>,
    /// The version that runs.
    pub version: String,
    /// The oldest one to go back to.
    pub oldest: String,
    /// The app was installed. A portable copy only hears of a new version: the installer would make a second one.
    pub installed: bool,
    /// Waits until the daemon has taken every edit sent to it, so that the copy of the settings has them.
    pub settled: Box<dyn Fn() -> bool>,
    pub run: Run,
    /// `None`: there is no relay, and a report opens in the browser.
    pub send: Option<SendReport>,
    pub post: Post,
    pub spawn: Spawn,
    pub now: Box<dyn Fn() -> u64>,
}

impl Env {
    /// `None` when the OS tells no home folder.
    pub fn native(post: Post, settled: Box<dyn Fn() -> bool>) -> Option<Self> {
        let paths = platform::paths::Paths::discover()?;
        Some(Self {
            store: Arc::new(Store::new(paths.updates_dir())),
            transport: native_transport(),
            key: catalog::RELEASE_PUBLIC_KEY.map(str::to_owned),
            version: led_core::APP_VERSION.to_owned(),
            oldest: super::OLDEST_WAY_BACK.to_owned(),
            installed: is_installed(),
            settled,
            run: Arc::new(job::run_installer),
            send: report::RELAY
                .map(|relay| Arc::new(move |json: &str| report::send(relay, json)) as SendReport),
            post,
            spawn: worker::thread("update"),
            now: Box::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs())
            }),
        })
    }

    pub fn look(&self) {
        let Some(key) = self.key.clone() else { return };
        let transport = self.transport.clone();
        (self.spawn)(worker::job(
            self.post.clone(),
            || Msg::Looked(Err("internal error".into())),
            move || Msg::Looked(job::look(transport.as_ref(), &key)),
        ));
    }

    /// Progress goes out when the whole percent changes.
    pub fn download(&self, job: u32, version: String, cancel: Cancel) {
        let Some(key) = self.key.clone() else { return };
        let (store, transport) = (self.store.clone(), self.transport.clone());
        let post = self.post.clone();
        (self.spawn)(worker::job(
            self.post.clone(),
            move || Msg::Ready {
                job,
                setup: Err(Failure::Disk("an internal error stopped it".into())),
            },
            move || {
                let mut last = u64::MAX;
                let mut progress = |done: u64, total: u64| {
                    let percent = (done * 100).checked_div(total).unwrap_or(done >> 20);
                    if percent != last {
                        last = percent;
                        post(Msg::Progress { job, done, total });
                    }
                };
                let transport = transport.as_ref();
                let setup =
                    job::download(&store, transport, &key, &version, &cancel, &mut progress);
                Msg::Ready { job, setup }
            },
        ));
    }

    /// Without a relay nothing happens.
    pub fn send(&self, json: String) {
        if let Some(send) = self.send.clone() {
            (self.spawn)(worker::job(
                self.post.clone(),
                || Msg::Sent(Sent::Later),
                move || Msg::Sent(send(&json)),
            ));
        }
    }

    pub fn install(&self, job: u32, setup: PathBuf) {
        let (run, log) = (self.run.clone(), self.store.log());
        (self.spawn)(worker::job(
            self.post.clone(),
            move || Msg::Ended {
                job,
                code: Err("an internal error stopped it".into()),
            },
            move || Msg::Ended {
                job,
                code: run(&setup, &log).map_err(|e| e.to_string()),
            },
        ));
    }
}

/// Inno Setup leaves its uninstaller beside the app.
fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").is_file())
}

/// GitHub, or for a test build the folder it was compiled with (`LAMPKEY_RELEASES`), laid out like the releases:
/// `latest/download/SHA256SUMS`, `download/v1.3.0/SHA256SUMS`.
fn native_transport() -> Arc<dyn Transport + Send + Sync> {
    match option_env!("LAMPKEY_RELEASES") {
        Some(folder) => Arc::new(Folder(folder.into())),
        None => Arc::new(Http::for_large_files()),
    }
}

struct Folder(PathBuf);

impl Transport for Folder {
    fn get(&self, url: &str) -> Result<catalog::Response, catalog::FetchError> {
        let path = url
            .strip_prefix(super::release::RELEASES)
            .ok_or(catalog::FetchError::NotFound)?;
        let file = std::fs::File::open(self.0.join(path.trim_start_matches('/')))
            .map_err(|_| catalog::FetchError::NotFound)?;
        Ok(catalog::Response {
            content_length: file.metadata().ok().map(|m| m.len()),
            body: Box::new(Slowly(file)),
        })
    }
}

/// About 12 MB a second, so that a test build shows its progress.
struct Slowly(std::fs::File);

impl io::Read for Slowly {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        std::thread::sleep(std::time::Duration::from_millis(2));
        self.0.read(buf)
    }
}
