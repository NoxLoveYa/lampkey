//! Download, verify, unpack and record a vendor library; update, roll back and remove it.
//!
//! Nothing here runs in the daemon. The GUI calls it, then asks the daemon to load the result: `UnloadProvider`
//! before files go away, `ReloadProvider` after they arrive.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use led_core::provider::LibraryRef;
use sha2::{Digest, Sha256};

use crate::{
    Artifact, InstallError, Installs, ProviderEntry,
    files::{hex, sha256_file},
    model::is_plain_name,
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
        let replaced = self.update(|state| {
            let old = state.find(id).cloned();
            // A directory this version already has (a repair, or leftovers) makes way. If the library is loaded the
            // removal fails: the caller sends `UnloadProvider` first.
            let keeps = old.as_ref().and_then(|o| o.previous.as_ref());
            if target.exists() {
                fs::remove_dir_all(&target)?;
            }
            if let Some(stale) = keeps.filter(|p| p.version != *version) {
                remove_version_dir(&self.provider_dir(id), &stale.version);
            }
            fs::create_dir_all(self.provider_dir(id))?;
            fs::rename(&staged, &target)?;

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
        let replaced =
            replaced.inspect_err(|_| remove_version_dir(&self.provider_dir(id), version))?;
        Ok(Installation {
            library: LibraryRef {
                path: self.dir.join(&rel),
                sha256: entry_sha256,
            },
            replaced,
        })
    }

    /// The new version loaded: delete the one it replaced.
    pub fn commit(&self, id: &str) -> Result<(), InstallError> {
        self.update(|state| {
            let entry = state
                .providers
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| InstallError::NotInstalled(id.to_owned()))?;
            if let Some(old) = entry.previous.take() {
                remove_version_dir(&self.provider_dir(id), &old.version);
            }
            Ok(())
        })
    }

    /// The new version did not load: remove it and put the previous one back in force.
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
            remove_version_dir(&self.provider_dir(id), &entry.version);
            entry.version = old.version;
            entry.path = old.path;
            entry.sha256 = old.sha256;
            Ok(())
        })
    }

    /// Removes every file of `id` and its entry. The daemon must have unloaded it. The folder is renamed first: while
    /// a loaded DLL is inside, the rename fails and nothing changes.
    pub fn uninstall(&self, id: &str) -> Result<(), InstallError> {
        if !is_plain_name(id, 64) {
            return Err(InstallError::NotInstalled(id.to_owned()));
        }
        let dir = self.provider_dir(id);
        let trash = self.dir.join(format!(".trash-{id}-{}", std::process::id()));
        let moved = match fs::rename(&dir, &trash) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        let result = self.update(|state| {
            state.providers.retain(|p| p.id != id);
            Ok(())
        });
        if moved {
            if result.is_ok() {
                if let Err(e) = fs::remove_dir_all(&trash) {
                    log::warn!("cannot delete {}: {e}", trash.display());
                }
            } else {
                // The entry is still there: put the files back so the two agree.
                let _ = fs::rename(&trash, &dir);
            }
        }
        result
    }
}

fn check_entry(provider: &ProviderEntry, artifact: &Artifact) -> Result<(), InstallError> {
    let bad = |why: String| InstallError::BadEntry(provider.id.clone(), why);
    if !is_plain_name(&provider.id, 64) || provider.id.contains('.') {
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

/// `<providers>/<id>/<version>`, when `version` is a plain name (it comes from a user-writable file).
fn remove_version_dir(provider_dir: &Path, version: &str) {
    if !is_plain_name(version, 32) {
        return;
    }
    let dir = provider_dir.join(version);
    if let Err(e) = fs::remove_dir_all(&dir)
        && e.kind() != io::ErrorKind::NotFound
    {
        log::warn!("cannot delete {}: {e}", dir.display());
    }
}

/// A scratch folder inside the providers dir (same volume, so the final move is a rename), deleted on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(providers_dir: &Path, id: &str) -> io::Result<Self> {
        let dir = providers_dir.join(format!(".tmp-{id}-{}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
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
