//! The SDK DLL: the development override and the locked-handle hash check run before every load.

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
};

use led_core::{ProviderError, provider::LibraryRef};
use sha2::{Digest, Sha256};

/// Env var that overrides the DLL location (development, tests). Whatever file it names loads: there is no install
/// entry to check it against, so the hash passed to `verify` is the file's own.
pub const DLL_ENV: &str = "LED_SETTER_WOOTING_DLL";

/// The library `LED_SETTER_WOOTING_DLL` names, with its current hash. An unreadable file gets an empty hash, which
/// `verify` then reports as `NotInstalled` (missing) or a mismatch.
pub fn env_override() -> Option<LibraryRef> {
    library_from_env(std::env::var_os(DLL_ENV))
}

pub(crate) fn library_from_env(env: Option<OsString>) -> Option<LibraryRef> {
    let path = PathBuf::from(env.filter(|v| !v.is_empty())?);
    let sha256 = hash_file(&path).unwrap_or_default();
    Some(LibraryRef { path, sha256 })
}

// A second copy of `catalog`'s hash helpers on purpose: this crate loads the library and must not depend on the
// catalog's zip, JSON and signature code for ten lines of SHA-256.
fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher)?;
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
/// Opens the file so nobody can write to it, and hashes it from that handle. The caller keeps the returned handle
/// open until the loader has mapped the DLL: the file that was checked is then the file that runs.
///
/// `NotInstalled` when the file is missing, `LoadFailed` when it cannot be read or its hash differs.
pub(crate) fn verify(path: &Path, expected_sha256: &str) -> Result<File, ProviderError> {
    let unreadable =
        |e: io::Error| ProviderError::LoadFailed(format!("cannot read {}: {e}", path.display()));
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1; // no write and no delete while we hold it
        options.share_mode(FILE_SHARE_READ);
    }
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(ProviderError::NotInstalled),
        Err(e) => return Err(unreadable(e)),
    };
    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => hasher.update(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(unreadable(e)),
        }
    }
    let digest = hex(&hasher.finalize());
    if digest.eq_ignore_ascii_case(expected_sha256) {
        Ok(file)
    } else {
        Err(ProviderError::LoadFailed(format!(
            "{} has SHA-256 {digest}, expected {expected_sha256}",
            path.display()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[test]
    fn the_env_var_names_a_library_with_its_own_hash() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sdk.dll");
        std::fs::write(&file, b"hello").unwrap();
        let lib = library_from_env(Some(file.clone().into_os_string())).unwrap();
        assert_eq!(lib.path, file);
        assert_eq!(lib.sha256, HELLO_SHA256);
        // Missing file: no hash, so `verify` reports NotInstalled.
        let gone = library_from_env(Some(dir.path().join("gone.dll").into_os_string())).unwrap();
        assert_eq!(gone.sha256, "");
        // Unset and empty both mean no override.
        assert_eq!(library_from_env(None), None);
        assert_eq!(library_from_env(Some("".into())), None);
    }
    #[test]
    fn missing_file_is_not_installed() {
        let dir = tempfile::tempdir().unwrap();
        let err = verify(&dir.path().join("nope.dll"), HELLO_SHA256).unwrap_err();
        assert!(matches!(err, ProviderError::NotInstalled), "{err}");
    }

    #[test]
    fn hash_mismatch_is_load_failed_and_match_passes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sdk.dll");
        std::fs::write(&file, b"hello").unwrap();
        verify(&file, HELLO_SHA256).unwrap();
        verify(&file, &HELLO_SHA256.to_uppercase()).unwrap();
        let err = verify(&file, &"0".repeat(64)).unwrap_err();
        assert!(matches!(err, ProviderError::LoadFailed(_)), "{err}");
    }

    /// The file cannot be swapped between the hash check and the load while the handle is held.
    #[cfg(windows)]
    #[test]
    fn the_verified_file_is_locked_against_writes_until_the_handle_drops() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sdk.dll");
        // Any real DLL will do: it is only hashed here.
        let system = Path::new(&std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("version.dll");
        std::fs::copy(&system, &file).unwrap();
        let hash: String = Sha256::digest(std::fs::read(&file).unwrap())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let held = verify(&file, &hash).unwrap();
        assert!(OpenOptions::new().write(true).open(&file).is_err());
        assert!(std::fs::remove_file(&file).is_err());
        assert!(
            File::open(&file).is_ok(),
            "the loader itself can still read it"
        );
        drop(held);
        assert!(OpenOptions::new().write(true).open(&file).is_ok());
    }
}
