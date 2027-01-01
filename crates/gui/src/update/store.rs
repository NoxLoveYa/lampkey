//! `%LOCALAPPDATA%\lampkey\updates`: the installers of this version and the one before, each with its signed list, and
//! `state.json`, which outlives the version that wrote it. Later versions read what this one writes, and this one what
//! they write: only add fields.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::{is_newer, release::Release};

const STATE: &str = "state.json";
const REOPEN: &str = "reopen";
/// A bug report until it is sent.
const REPORT: &str = "report.json";
/// After that nobody waits for it any more.
const REPORT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The settings as they were before the last installation, for the case that a version damages them.
const SETTINGS: &str = "settings-before";
/// An installation takes seconds. A mark older than this is left over from one that never ended.
const REOPEN_FOR: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The version that ran last.
    pub version: String,
    /// The one before it: where "Go back" leads.
    pub previous: Option<String>,
    /// The version the user went back from. It is not offered as news.
    pub skipped: Option<String>,
    /// The newest release that was heard of.
    pub newest: Option<String>,
    /// The release the user has seen in Settings: no dot for it.
    pub seen: Option<String>,
    /// The version an installer was started for.
    pub installing: Option<String>,
    /// When a look for a new version was last begun, and when one last had an answer. Seconds since 1970.
    pub asked: u64,
    pub answered: u64,
}

/// What a start finds out about the installation before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Nothing,
    Updated,
    WentBack,
    /// The installer for this version did not do it.
    Failed(String),
}

impl State {
    /// `now` runs. Whoever installed it: an installer started by hand counts too.
    pub fn started(&mut self, now: &str) -> Found {
        let asked = self.installing.take();
        let before = std::mem::replace(&mut self.version, now.to_owned());
        if before == now || before.is_empty() {
            return match asked {
                Some(version) if version != now => Found::Failed(version),
                _ => Found::Nothing,
            };
        }
        if is_newer(now, &before) {
            self.previous = Some(before);
            self.skipped = None;
            Found::Updated
        } else {
            self.previous = None;
            self.skipped = Some(before);
            Found::WentBack
        }
    }
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// A value that this version can't read costs only itself. A file that is missing or damaged is a new one: there is
    /// then no way back, and nothing else is lost.
    pub fn read(&self) -> State {
        let file = fs::read(self.dir.join(STATE)).ok();
        let mut values: serde_json::Map<String, serde_json::Value> = file
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        values.retain(|name, value| {
            let alone = serde_json::json!({ name.as_str(): value });
            serde_json::from_value::<State>(alone).is_ok()
        });
        serde_json::from_value(values.into()).unwrap_or_default()
    }

    pub fn write(&self, state: &State) -> io::Result<()> {
        catalog::write_atomic(&self.dir.join(STATE), &serde_json::to_vec_pretty(state)?)
    }

    pub fn log(&self) -> PathBuf {
        self.dir.join("install.log")
    }

    pub fn setup(&self, release: &Release) -> PathBuf {
        self.dir.join(&release.setup)
    }

    /// The release whose installer is here, its signature checked again.
    pub fn release(&self, key: &str, version: &str) -> Option<Release> {
        let sums = fs::read_to_string(self.dir.join(format!("{version}.sums"))).ok()?;
        let signature = fs::read_to_string(self.dir.join(format!("{version}.minisig"))).ok()?;
        Release::signed(key, sums, signature)
            .and_then(|r| r.is(version))
            .ok()
    }

    pub fn keep(&self, release: &Release) -> io::Result<()> {
        let file = |end: &str| self.dir.join(format!("{}.{end}", release.version));
        catalog::write_atomic(&file("sums"), release.sums.as_bytes())?;
        catalog::write_atomic(&file("minisig"), release.signature.as_bytes())
    }

    /// Deletes the installers and lists of other versions than `versions`, and what a download left behind.
    pub fn sweep(&self, versions: &[&str]) {
        let kept: Vec<String> = versions
            .iter()
            .flat_map(|v| {
                [
                    format!("{v}.sums"),
                    format!("{v}.minisig"),
                    format!("lampkey-{v}-windows-x64-setup.exe"),
                ]
            })
            .collect();
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = [".sums", ".minisig", "-setup.exe", ".part"]
                .iter()
                .any(|end| name.ends_with(end));
            if ours
                && !kept.contains(&name)
                && let Err(e) = fs::remove_file(entry.path())
            {
                log::info!("{name} stays: {e}");
            }
        }
    }

    /// The new daemon is to open the window again ([`take_reopen`]).
    pub fn ask_reopen(&self) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        fs::write(self.dir.join(REOPEN), b"")
    }

    pub fn drop_reopen(&self) {
        let _ = fs::remove_file(self.dir.join(REOPEN));
    }

    pub fn keep_report(&self, json: &str) -> io::Result<()> {
        catalog::write_atomic(&self.dir.join(REPORT), json.as_bytes())
    }

    /// The report that could not be sent before.
    pub fn report(&self) -> Option<String> {
        let file = self.dir.join(REPORT);
        let written = fs::metadata(&file).and_then(|m| m.modified()).ok()?;
        if written.elapsed().is_ok_and(|age| age > REPORT_FOR) {
            self.drop_report();
        }
        fs::read_to_string(file).ok()
    }

    pub fn drop_report(&self) {
        let _ = fs::remove_file(self.dir.join(REPORT));
    }

    /// Copies the settings, looks and presets of the user, in place of the copy before.
    pub fn back_up(&self, data: &Path) -> io::Result<()> {
        let (to, new) = (self.dir.join(SETTINGS), self.dir.join("settings-new"));
        let clear = |dir: &Path| match fs::remove_dir_all(dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
        clear(&new)?;
        copy_folder(data, &new)?;
        clear(&to)?;
        fs::rename(&new, &to)
    }
}

/// Whether the window is to be opened after an installation; the mark is gone afterwards.
pub fn take_reopen(updates: &Path) -> bool {
    let mark = updates.join(REOPEN);
    let Ok(written) = fs::metadata(&mark).and_then(|m| m.modified()) else {
        return false;
    };
    let _ = fs::remove_file(&mark);
    written.elapsed().is_ok_and(|age| age < REOPEN_FOR)
}

/// Links are not followed.
fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (kind, to) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            copy_folder(&entry.path(), &to)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}
