//! `providers\installed.json`: which vendor libraries are installed, and the hash each must have when loaded.
//! The daemon reads it on every load; the GUI's install flow writes it (atomic write: temp file, then rename).

use std::{
    fs, io,
    path::Path,
    sync::{Mutex, PoisonError},
};

use led_core::provider::LibraryRef;
use serde::{Deserialize, Serialize};

use crate::{
    Catalog, INSTALLED_SCHEMA, StateError,
    files::{sha256_file, write_atomic},
    model::{is_plain_name, is_safe_relative, is_sha256_hex},
};

pub const FILE_NAME: &str = "installed.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledFile {
    pub schema: u32,
    pub providers: Vec<InstalledProvider>,
}

impl Default for InstalledFile {
    fn default() -> Self {
        Self {
            schema: INSTALLED_SCHEMA,
            providers: Vec::new(),
        }
    }
}

/// One installed SDK. `path` is relative to the providers dir (`<id>/<version>/<entry>`), so the data dir can move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledProvider {
    pub id: String,
    pub version: String,
    pub path: String,
    /// SHA-256 of the file at `path`, lower-case hex.
    pub sha256: String,
    /// The version this one replaced, still on disk until `commit` (or back in force after `rollback`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<InstalledVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledVersion {
    pub version: String,
    pub path: String,
    pub sha256: String,
}

impl InstalledFile {
    /// Reads only the schema first: a newer file whose other fields changed shape is `UnknownSchema`, not a parse error.
    pub fn from_json(json: &str) -> Result<Self, StateError> {
        #[derive(Deserialize)]
        struct Head {
            schema: u32,
        }
        let head: Head = serde_json::from_str(json)?;
        if head.schema != INSTALLED_SCHEMA {
            return Err(StateError::UnknownSchema(head.schema));
        }
        Ok(serde_json::from_str(json)?)
    }

    pub fn find(&self, id: &str) -> Option<&InstalledProvider> {
        self.providers.iter().find(|p| p.id == id)
    }
}

impl InstalledProvider {
    /// The ids, versions, paths and hashes come from a user-writable file: none may point outside the providers dir.
    pub(crate) fn is_sane(&self) -> bool {
        is_plain_name(&self.id, 64)
            && is_plain_name(&self.version, 32)
            && is_safe_relative(&self.path)
            && is_sha256_hex(&self.sha256)
            && self.previous.as_ref().is_none_or(|p| {
                is_plain_name(&p.version, 32)
                    && is_safe_relative(&p.path)
                    && is_sha256_hex(&p.sha256)
            })
    }
}

/// The providers dir (`Paths::providers_dir()`) with its install state.
#[derive(Debug, Clone)]
pub struct Installs {
    pub(crate) dir: std::path::PathBuf,
}

impl Installs {
    pub fn new(providers_dir: impl Into<std::path::PathBuf>) -> Self {
        Self {
            dir: providers_dir.into(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where `<id>`'s files live: `<providers>/<id>`.
    pub(crate) fn provider_dir(&self, id: &str) -> std::path::PathBuf {
        self.dir.join(id)
    }

    fn file(&self) -> std::path::PathBuf {
        self.dir.join(FILE_NAME)
    }

    /// The state on disk; missing is empty. A newer schema is an error, never an empty state.
    pub fn read(&self) -> Result<InstalledFile, StateError> {
        match fs::read_to_string(self.file()) {
            Ok(json) => InstalledFile::from_json(&json),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(InstalledFile::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Runs `work` while no other thread of this process changes the install state or sweeps: a job's file moves and
    /// its `installed.json` write form one step to the others.
    pub(crate) fn locked<T>(&self, work: impl FnOnce() -> T) -> T {
        static WRITER: Mutex<()> = Mutex::new(());
        let _guard = WRITER.lock().unwrap_or_else(PoisonError::into_inner);
        work()
    }

    /// Reads, lets `change` edit and writes back. A newer schema stops here and the file stays as it is; a corrupt
    /// file is moved to `installed.json.bad` and replaced (the worst case is one SDK to install again).
    pub(crate) fn update<T>(
        &self,
        change: impl FnOnce(&mut InstalledFile) -> Result<T, crate::InstallError>,
    ) -> Result<T, crate::InstallError> {
        self.locked(|| self.update_unlocked(change))
    }

    fn update_unlocked<T>(
        &self,
        change: impl FnOnce(&mut InstalledFile) -> Result<T, crate::InstallError>,
    ) -> Result<T, crate::InstallError> {
        let mut state = match self.read() {
            Ok(state) => state,
            Err(StateError::Json(e)) => {
                log::warn!("installed.json is corrupt ({e}), moving it to installed.json.bad");
                let _ = fs::rename(self.file(), self.dir.join("installed.json.bad"));
                InstalledFile::default()
            }
            Err(e) => return Err(e.into()),
        };
        let out = change(&mut state)?;
        let json = serde_json::to_string_pretty(&state).map_err(StateError::from)?;
        write_atomic(&self.file(), json.as_bytes()).map_err(StateError::from)?;
        Ok(out)
    }

    /// What the daemon loads for `id`: the file and the hash it must have. `None` when `id` is not installed, the
    /// state cannot be read, or the entry points outside the providers dir.
    pub fn library(&self, id: &str) -> Option<LibraryRef> {
        let state = self.read().inspect_err(|e| log::warn!("{e}")).ok()?;
        let entry = state.find(id)?;
        if !entry.is_sane() {
            log::warn!("installed.json entry for {id} is not valid, ignoring it");
            return None;
        }
        Some(LibraryRef {
            path: self.dir.join(&entry.path),
            sha256: entry.sha256.to_ascii_lowercase(),
        })
    }

    /// [`library`](Self::library), after adopting an SDK installed before `installed.json` existed.
    pub fn resolve(&self, id: &str) -> Option<LibraryRef> {
        self.resolve_with(id, crate::embedded())
    }

    pub(crate) fn resolve_with(&self, id: &str, catalog: &Catalog) -> Option<LibraryRef> {
        self.library(id).or_else(|| {
            self.adopt_legacy(catalog);
            self.library(id)
        })
    }

    /// An SDK that sits at `<id>/<version>/<entry>` with exactly the hash `catalog` lists, and no entry: installed by
    /// an earlier build that had the path and the hash compiled in. It gets an entry, so it keeps working.
    /// Returns the ids adopted.
    pub fn adopt_legacy(&self, catalog: &Catalog) -> Vec<String> {
        let mut adopted = Vec::new();
        let Ok(known) = self.read() else {
            return adopted;
        };
        for provider in &catalog.providers {
            if known.find(&provider.id).is_some() {
                continue;
            }
            let Some(art) = provider.artifact_for(
                std::env::consts::OS,
                std::env::consts::ARCH,
                led_core::APP_VERSION,
            ) else {
                continue;
            };
            if art.validate().is_err() {
                continue;
            }
            let path = format!("{}/{}/{}", provider.id, art.version, art.entry);
            let file = self.dir.join(&path);
            let hash_matches =
                sha256_file(&file).is_ok_and(|hash| hash.eq_ignore_ascii_case(&art.entry_sha256));
            if !hash_matches {
                continue;
            }
            let entry = InstalledProvider {
                id: provider.id.clone(),
                version: art.version.clone(),
                path,
                sha256: art.entry_sha256.to_ascii_lowercase(),
                previous: None,
            };
            let id = entry.id.clone();
            let added = self.update(|state| {
                if state.find(&id).is_none() {
                    state.providers.push(entry);
                }
                Ok(())
            });
            match added {
                Ok(()) => {
                    log::info!("adopted the installed {id} SDK into installed.json");
                    adopted.push(id);
                }
                Err(e) => log::warn!("cannot record the installed {id} SDK: {e}"),
            }
        }
        adopted
    }
}
