//! Download, verify, unpack and record a vendor library; update, roll back and remove it.
//!
//! Nothing here runs in the daemon. The GUI calls it, then asks the daemon to load the result: `UnloadProvider`
//! before files go away, `ReloadProvider` after they arrive.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use led_core::provider::LibraryRef;
use sha2::{Digest, Sha256};

use crate::{
    Artifact, InstallError, Installs, ProviderEntry, StateError,
    files::{hex, sha256_file},
    model::{is_plain_name, is_provider_id},
    state::{InstalledProvider, InstalledVersion},
    transport::{Transport, fetch},
};

/// A vendor library is a few hundred KB; this stops a zip bomb whatever the catalog says.
const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

/// A finished install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    pub library: LibraryRef,
    /// The older version still on disk until [`Installs::commit`]; `None` for a first install or a same-version repair.
    pub replaced: Option<String>,
}

impl Installs {
    /// Downloads `artifact`, checks it and installs it. `progress(done, expected)` after each chunk.
    ///
    /// Order: https check (before any request), streamed download capped at `size` + 10 %, archive SHA-256, unpack
    /// of the one listed file, its SHA-256, then an atomic move into `<id>/<version>/` and the `installed.json`
    /// entry. Any failure leaves the previous install untouched and removes what this call wrote.
    /// A newer version installs beside the old one (see [`commit`](Self::commit) and [`rollback`](Self::rollback)).
    pub fn install(
        &self,
        transport: &dyn Transport,
        provider: &ProviderEntry,
        artifact: &Artifact,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<Installation, InstallError> {
        check_entry(provider, artifact)?;
        let work = Scratch::new(&self.dir, &provider.id)?;
        let archive = work.path().join("archive.zip");
        let mut file = File::create(&archive)?;
        let expected = artifact.size;
        fetch(
            transport,
            &artifact.url,
            artifact.download_limit(),
            &mut file,
            &mut |done| progress(done, expected),
        )?;
        file.flush()?;
        drop(file);
        self.install_archive(&archive, provider, artifact, &work)
    }

    /// The part of [`install`](Self::install) after the download, for an archive already on disk.
    fn install_archive(
        &self,
        archive: &Path,
        provider: &ProviderEntry,
        artifact: &Artifact,
        work: &Scratch,
    ) -> Result<Installation, InstallError> {
        let got = sha256_file(archive)?;
        if !got.eq_ignore_ascii_case(&artifact.sha256) {
            return Err(InstallError::ArchiveHash {
                got,
                expected: artifact.sha256.clone(),
            });
        }
        let staged = work.path().join("unpacked");
        unpack_entry(archive, artifact, &staged)?;

        let (id, version) = (&provider.id, &artifact.version);
        let rel = format!("{id}/{version}/{}", artifact.entry);
        let target = self.provider_dir(id).join(version);
        let entry_sha256 = artifact.entry_sha256.to_ascii_lowercase();
        let new = InstalledProvider {
            id: id.clone(),
            version: version.clone(),
            path: rel.clone(),
            sha256: entry_sha256.clone(),
            previous: None,
        };
        // A folder this version already has (a repair, or leftovers) is moved aside, not deleted, until the new
        // entry is written: if that fails it comes back, and the listed copy is never lost.
        let mut aside: Option<PathBuf> = None;
        let mut placed = false;
        let replaced = self.update(|state| {
            let old = state.find(id).cloned();
            let keeps = old.as_ref().and_then(|o| o.previous.as_ref());
            if target.exists() {
                let to = self.dir.join(unique_name(&format!(".trash-{id}")));
                fs::rename(&target, &to)?;
                aside = Some(to);
            }
            if let Some(stale) = keeps.filter(|p| p.version != *version)
                && let Err(e) = remove_version_dir(&self.provider_dir(id), &stale.version)
            {
                log::warn!("cannot delete the stale version {}: {e}", stale.version);
            }
            fs::create_dir_all(self.provider_dir(id))?;
            fs::rename(&staged, &target)?;
            placed = true;

            let mut entry = new.clone();
            let replaced = match old {
                Some(old) if old.version != *version => {
                    entry.previous = Some(InstalledVersion {
                        version: old.version.clone(),
                        path: old.path,
                        sha256: old.sha256,
                    });
                    Some(old.version)
                }
                _ => None,
            };
            state.providers.retain(|p| p.id != *id);
            state.providers.push(entry);
            Ok(replaced)
        });
        let replaced = match replaced {
            Ok(replaced) => {
                if let Some(old) = aside {
                    delete_or_leave(&old);
                }
                replaced
            }
            Err(e) => {
                if placed {
                    delete_or_leave(&target);
                }
                if let Some(old) = aside
                    && let Err(restore) = fs::rename(&old, &target)
                {
                    log::error!("cannot put {} back: {restore}", target.display());
                }
                return Err(e);
            }
        };
        Ok(Installation {
            library: LibraryRef {
                path: self.dir.join(&rel),
                sha256: entry_sha256,
            },
            replaced,
        })
    }

    /// The new version loaded: delete the one it replaced. `previous` stays recorded until the delete worked, so a
    /// failure (an error here) leaves the entry and the files agreeing and a later commit tries again.
    pub fn commit(&self, id: &str) -> Result<(), InstallError> {
        self.update(|state| {
            let entry = state
                .providers
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| InstallError::NotInstalled(id.to_owned()))?;
            if let Some(old) = &entry.previous {
                remove_version_dir(&self.provider_dir(id), &old.version)?;
            }
            entry.previous = None;
            Ok(())
        })
    }

    /// The new version did not load: put the previous one back in force and delete the new one. The old version is
    /// in force whether or not the delete worked: a folder left behind is no entry's and the next [`sweep`](Self::sweep)
    /// removes it.
    pub fn rollback(&self, id: &str) -> Result<(), InstallError> {
        self.update(|state| {
            let entry = state
                .providers
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| InstallError::NotInstalled(id.to_owned()))?;
            let Some(old) = entry.previous.take() else {
                return Ok(());
            };
            let failed = std::mem::replace(&mut entry.version, old.version);
            entry.path = old.path;
            entry.sha256 = old.sha256;
            if let Err(e) = remove_version_dir(&self.provider_dir(id), &failed) {
                log::warn!("cannot delete the failed version {failed}: {e}");
            }
            Ok(())
        })
    }

    /// Removes every file of `id`, then its entry. The daemon must have unloaded it.
    ///
    /// A loaded DLL does not stop a folder rename on Windows 11, so the rename proves nothing: the folder is moved to
    /// a unique trash name (the loader keeps the file open but the path is free for a new install), deleted there,
    /// and put back when the delete fails (a locked file), with the entry untouched and an error. The entry goes only
    /// after the files are gone, so the two never disagree about a library that is still on disk.
    pub fn uninstall(&self, id: &str) -> Result<(), InstallError> {
        if !is_provider_id(id) {
            return Err(InstallError::NotInstalled(id.to_owned()));
        }
        // A file a newer build wrote must stay as it is: stop before any file is touched.
        if let Err(e @ StateError::UnknownSchema(_)) = self.read() {
            return Err(e.into());
        }
        let dir = self.provider_dir(id);
        let trash = self.dir.join(unique_name(&format!(".trash-{id}")));
        match fs::rename(&dir, &trash) {
            Ok(()) => {
                if let Err(e) = fs::remove_dir_all(&trash) {
                    // What is left of it goes back, so the folder and the entry stay together.
                    if let Err(back) = fs::rename(&trash, &dir) {
                        log::error!("cannot put {} back: {back}", dir.display());
                    }
                    return Err(e.into());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.update(|state| {
            state.providers.retain(|p| p.id != id);
            Ok(())
        })
    }

    /// Deletes what an earlier run left behind: scratch and trash folders of other processes, and version folders no
    /// entry lists (a failed delete, a crash). Whatever cannot be deleted (a loaded library) stays for the next
    /// sweep. Nothing is deleted when `installed.json` cannot be read.
    pub fn sweep(&self) {
        // An SDK installed before `installed.json` existed has no entry yet: it is not a leftover.
        self.adopt_legacy(crate::embedded());
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        self.locked(|| {
            let Ok(state) = self.read() else { return };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                if name.starts_with(".tmp-") || name.starts_with(".trash-") {
                    // This process's own scratch is somebody's running job.
                    if owner_pid(&name) != Some(std::process::id()) {
                        delete_or_leave(&path);
                    }
                } else if is_provider_id(&name) {
                    let listed = state.find(&name);
                    let keep: Vec<&str> = listed
                        .into_iter()
                        .flat_map(|p| {
                            [
                                Some(p.version.as_str()),
                                p.previous.as_ref().map(|v| v.version.as_str()),
                            ]
                        })
                        .flatten()
                        .collect();
                    sweep_versions(&path, &keep);
                }
            }
        });
    }
}

/// Deletes the version folders of `provider_dir` that are not in `keep`, and the folder itself once it is empty.
fn sweep_versions(provider_dir: &Path, keep: &[&str]) {
    let Ok(versions) = fs::read_dir(provider_dir) else {
        return;
    };
    for version in versions.flatten() {
        let name = version.file_name().to_string_lossy().into_owned();
        if version.path().is_dir() && !keep.contains(&name.as_str()) {
            delete_or_leave(&version.path());
        }
    }
    // Fails while anything is left in it, which is the point.
    let _ = fs::remove_dir(provider_dir);
}

fn delete_or_leave(dir: &Path) {
    if let Err(e) = fs::remove_dir_all(dir)
        && e.kind() != io::ErrorKind::NotFound
    {
        log::warn!("cannot delete {}: {e}", dir.display());
    }
}

/// A name no other call in any process shares: `<prefix>-<pid>-<counter>`.
fn unique_name(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    format!(
        "{prefix}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// The process id in a name made by [`unique_name`].
fn owner_pid(name: &str) -> Option<u32> {
    let mut parts = name.rsplitn(3, '-');
    let _counter = parts.next()?;
    parts.next()?.parse().ok()
}

fn check_entry(provider: &ProviderEntry, artifact: &Artifact) -> Result<(), InstallError> {
    let bad = |why: String| InstallError::BadEntry(provider.id.clone(), why);
    if !is_provider_id(&provider.id) {
        return Err(bad(format!("id {:?} is not a plain name", provider.id)));
    }
    artifact.validate().map_err(bad)
}

/// Unpacks the file `artifact.entry` of the zip at `archive` into `out_dir`, after checking every name in the zip.
fn unpack_entry(archive: &Path, artifact: &Artifact, out_dir: &Path) -> Result<(), InstallError> {
    let zip_err = |e: zip::result::ZipError| InstallError::Zip(e.to_string());
    let mut zip = zip::ZipArchive::new(File::open(archive)?).map_err(zip_err)?;
    // One bad name makes the whole archive untrustworthy, even if it is not the file we want.
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i).map_err(zip_err)?;
        let name = String::from_utf8_lossy(file.name_raw()).into_owned();
        // `enclosed_name` drops a leading `/` or `C:` instead of failing, so absolute names are refused here. `:` also
        // closes NTFS alternate data streams.
        if file.enclosed_name().is_none() || name.starts_with('/') || name.contains(['\\', ':']) {
            return Err(InstallError::UnsafeArchive(format!(
                "entry {name:?} leaves the target folder"
            )));
        }
        if file.is_symlink() {
            return Err(InstallError::UnsafeArchive(format!(
                "entry {name:?} is a symbolic link"
            )));
        }
    }
    let mut entry = zip
        .by_name(&artifact.entry)
        .map_err(|_| InstallError::MissingEntry(artifact.entry.clone()))?;
    if !entry.is_file() {
        return Err(InstallError::UnsafeArchive(format!(
            "{} is not a file",
            artifact.entry
        )));
    }
    let dest = out_dir.join(Path::new(&artifact.entry));
    fs::create_dir_all(dest.parent().unwrap_or(out_dir))?;
    let mut out = File::create(&dest)?;
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = entry.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        written += n as u64;
        if written > MAX_ENTRY_BYTES {
            return Err(InstallError::UnsafeArchive(format!(
                "{} unpacks to more than {MAX_ENTRY_BYTES} bytes",
                artifact.entry
            )));
        }
        hasher.update(&chunk[..n]);
        out.write_all(&chunk[..n])?;
    }
    out.flush()?;
    let got = hex(&hasher.finalize());
    if !got.eq_ignore_ascii_case(&artifact.entry_sha256) {
        return Err(InstallError::EntryHash {
            entry: artifact.entry.clone(),
            got,
            expected: artifact.entry_sha256.clone(),
        });
    }
    Ok(())
}

/// Deletes `<providers>/<id>/<version>` when `version` is a plain name (it comes from a user-writable file). A
/// folder that is not there is fine.
fn remove_version_dir(provider_dir: &Path, version: &str) -> io::Result<()> {
    if !is_plain_name(version, 32) {
        return Ok(());
    }
    match fs::remove_dir_all(provider_dir.join(version)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A scratch folder inside the providers dir (same volume, so the final move is a rename), deleted on drop. Its
/// name is unique per call: a cancelled job still running and the job that replaced it never share one.
pub(crate) struct Scratch(pub(crate) PathBuf);

impl Scratch {
    pub(crate) fn new(providers_dir: &Path, id: &str) -> io::Result<Self> {
        fs::create_dir_all(providers_dir)?;
        loop {
            let dir = providers_dir.join(unique_name(&format!(".tmp-{id}")));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                // Left by an earlier process that had this id: take the next counter value.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
impl Installs {
    /// Test entry for an archive that is already a file.
    pub(crate) fn install_file(
        &self,
        archive: &Path,
        provider: &ProviderEntry,
        artifact: &Artifact,
    ) -> Result<Installation, InstallError> {
        check_entry(provider, artifact)?;
        let work = Scratch::new(&self.dir, &provider.id)?;
        self.install_archive(archive, provider, artifact, &work)
    }
}
