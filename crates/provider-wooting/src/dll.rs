//! Where the SDK DLL lives and whether it is the one we pinned.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use led_core::ProviderError;
use platform::paths::Paths;
use sha2::{Digest, Sha256};

/// Env var that overrides the DLL location (development, tests). The hash check still applies.
pub const DLL_ENV: &str = "LED_SETTER_WOOTING_DLL";
pub const SDK_VERSION: &str = "1.8.0";
pub const DLL_NAME: &str = "wooting-rgb-sdk64.dll";
/// SHA-256 of `wooting-rgb-sdk64.dll` from `wooting-rgb-sdk-v1.8.0-win-x64.zip` (zip hash
/// `0cba843f1d4e58762d51b8d9371c28e31962b5484bea3cf07345444c306f08a2`, Authenticode-signed).
/// The M3 catalog replaces this constant.
pub const PINNED_DLL_SHA256: &str =
    "d01e9bbd4d05a826e9e0054561a5f61787fa18efcd122142f7dbf79fa254bec9";

/// `LED_SETTER_WOOTING_DLL` if set, else `<providers dir>/wooting-rgb/1.8.0/wooting-rgb-sdk64.dll`.
/// `None` when neither the env var nor a home dir exists.
pub fn default_dll_path() -> Option<PathBuf> {
    resolve_dll_path(std::env::var_os(DLL_ENV), Paths::discover().as_ref())
}

pub(crate) fn resolve_dll_path(env: Option<OsString>, paths: Option<&Paths>) -> Option<PathBuf> {
    match env.filter(|v| !v.is_empty()) {
        Some(path) => Some(PathBuf::from(path)),
        None => Some(
            paths?
                .providers_dir()
                .join("wooting-rgb")
                .join(SDK_VERSION)
                .join(DLL_NAME),
        ),
    }
}

/// `NotInstalled` when the file is missing, `LoadFailed` when it cannot be read or its hash differs.
pub(crate) fn verify(path: &Path, pinned_sha256: &str) -> Result<(), ProviderError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ProviderError::NotInstalled);
        }
        Err(e) => {
            return Err(ProviderError::LoadFailed(format!(
                "cannot read {}: {e}",
                path.display()
            )));
        }
    };
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if digest.eq_ignore_ascii_case(pinned_sha256) {
        Ok(())
    } else {
        Err(ProviderError::LoadFailed(format!(
            "{} has SHA-256 {digest}, expected {pinned_sha256}",
            path.display()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[test]
    fn env_var_beats_the_providers_dir() {
        let paths = Paths::from_bases(Path::new("cfg"), Path::new("loc"));
        assert_eq!(
            resolve_dll_path(Some("C:\\x\\sdk.dll".into()), Some(&paths)),
            Some(PathBuf::from("C:\\x\\sdk.dll"))
        );
        let expected = Path::new("loc")
            .join("led-setter")
            .join("providers")
            .join("wooting-rgb")
            .join("1.8.0")
            .join(DLL_NAME);
        assert_eq!(resolve_dll_path(None, Some(&paths)), Some(expected.clone()));
        // An empty value counts as unset.
        assert_eq!(
            resolve_dll_path(Some("".into()), Some(&paths)),
            Some(expected)
        );
        assert_eq!(resolve_dll_path(None, None), None);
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
        fs::write(&file, b"hello").unwrap();
        verify(&file, HELLO_SHA256).unwrap();
        verify(&file, &HELLO_SHA256.to_uppercase()).unwrap();
        let err = verify(&file, PINNED_DLL_SHA256).unwrap_err();
        assert!(matches!(err, ProviderError::LoadFailed(_)), "{err}");
    }
}
