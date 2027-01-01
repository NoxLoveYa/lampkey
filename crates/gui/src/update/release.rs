//! What a release has: `SHA256SUMS` names the installer with its version and its hash, and `SHA256SUMS.minisig` is the
//! owner's signature of it. Nothing of a release is used before that signature is checked.

use catalog::{FetchError, Transport};

/// The releases; also the page people are sent to.
pub const RELEASES: &str = "https://github.com/NoxLoveYa/lampkey/releases";
const SUMS: &str = "SHA256SUMS";
const SUMS_LIMIT: u64 = 32 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The file name of the installer.
    pub setup: String,
    /// Lower case.
    pub sha256: String,
    /// As signed, to be kept beside the installer.
    pub sums: String,
    pub signature: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ReleaseError {
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("the signature does not fit: {0}")]
    Signature(String),
    #[error("the release lists no installer")]
    NoSetup,
    #[error("asked for {asked}, got {got}")]
    Other { asked: String, got: String },
}

impl Release {
    /// Checks the signature, then reads the text.
    pub fn signed(key: &str, sums: String, signature: String) -> Result<Self, ReleaseError> {
        catalog::verify_signature(key, sums.as_bytes(), &signature)
            .map_err(|e| ReleaseError::Signature(e.to_string()))?;
        let (version, setup, sha256) = installer(&sums).ok_or(ReleaseError::NoSetup)?;
        Ok(Self {
            version,
            setup,
            sha256,
            sums,
            signature,
        })
    }

    /// The newest release. An older one that is served as the newest is still signed: compare the version.
    pub fn newest(transport: &dyn Transport, key: &str) -> Result<Self, ReleaseError> {
        Self::fetch(transport, key, &format!("{RELEASES}/latest/download"))
    }

    pub fn of(transport: &dyn Transport, key: &str, version: &str) -> Result<Self, ReleaseError> {
        let release = Self::fetch(transport, key, &folder(version))?;
        release.is(version)
    }

    /// `self` when it is this version. The release `v1.2.0` with the signed list of another is refused.
    pub fn is(self, version: &str) -> Result<Self, ReleaseError> {
        if self.version == version {
            Ok(self)
        } else {
            Err(ReleaseError::Other {
                asked: version.to_owned(),
                got: self.version,
            })
        }
    }

    pub fn setup_url(&self) -> String {
        format!("{}/{}", folder(&self.version), self.setup)
    }

    fn fetch(transport: &dyn Transport, key: &str, folder: &str) -> Result<Self, ReleaseError> {
        let text = |name: &str| -> Result<String, ReleaseError> {
            let mut bytes = Vec::new();
            let url = format!("{folder}/{name}");
            catalog::fetch(transport, &url, SUMS_LIMIT, &mut bytes, &mut |_| {})?;
            String::from_utf8(bytes).map_err(|e| ReleaseError::Signature(e.to_string()))
        };
        Self::signed(key, text(SUMS)?, text("SHA256SUMS.minisig")?)
    }
}

fn folder(version: &str) -> String {
    format!("{RELEASES}/download/v{version}")
}

/// Version, file name and hash of the one installer in `sums` (`<hash>  <name>` lines).
fn installer(sums: &str) -> Option<(String, String, String)> {
    let mut found = sums.lines().filter_map(|line| {
        let (hash, name) = line.split_once("  ")?;
        let version = name
            .strip_prefix("lampkey-")?
            .strip_suffix("-windows-x64-setup.exe")?;
        let is_hash = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (is_hash && is_version(version)).then(|| {
            (
                version.to_owned(),
                name.to_owned(),
                hash.to_ascii_lowercase(),
            )
        })
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// `1.10.0`: three numbers and nothing else, as it becomes part of a file name and an address.
pub fn is_version(text: &str) -> bool {
    let mut parts = 0;
    text.split('.').all(|part| {
        parts += 1;
        (1..=6).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
    }) && parts == 3
}
