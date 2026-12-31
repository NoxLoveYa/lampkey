//! Provider catalog: the signed list of vendor SDKs, its signature check, the download, unpack and install of a
//! library, and the install state the daemon loads from (architecture "Provider catalog" and "Install flow").
//!
//! Everything but [`Http`] is offline code and the daemon uses it that way. The HTTP transport is behind the
//! `download` feature, which only the GUI enables, so the daemon code path never builds `Http`.

mod error;
mod files;
mod install;
mod model;
mod signature;
mod source;
mod state;
mod transport;

pub use error::{CatalogError, FetchError, InstallError, StateError};
pub use files::sha256_file;
pub use files::{read_limited, write_atomic};
pub use install::Installation;
pub use model::{Artifact, Catalog, CatalogMatch, ProviderEntry, is_provider_id, version_key};
pub use signature::{PUBLIC_KEY, RELEASE_PUBLIC_KEY, verify as verify_signature};
pub use source::{CATALOG_URL, embedded, load, load_with, refresh, refresh_with};
pub use state::{
    FILE_NAME as INSTALLED_FILE, InstalledFile, InstalledProvider, InstalledVersion, Installs,
};
#[cfg(feature = "download")]
pub use transport::{Http, post_json};
pub use transport::{Response, Transport, fetch};

/// `catalog.json` schema this build reads.
pub const SCHEMA: u32 = 1;
/// `installed.json` schema this build reads and writes.
pub const INSTALLED_SCHEMA: u32 = 1;
/// A catalog file over this size is refused.
pub const MAX_CATALOG_BYTES: u64 = 256 * 1024;

/// What the consent dialog shows for an SDK this build can install on this OS, from `catalog`.
pub fn offer(catalog: &Catalog, provider: &str) -> Option<led_core::device::SdkOffer> {
    let p = catalog.provider(provider)?;
    let a = p.artifact_for(
        std::env::consts::OS,
        std::env::consts::ARCH,
        led_core::APP_VERSION,
    )?;
    Some(led_core::device::SdkOffer {
        provider: p.id.clone(),
        name: p.name.clone(),
        vendor: p.vendor.clone(),
        version: a.version.clone(),
        license: p.license.clone(),
        license_url: p.license_url.clone(),
        download_host: a.host().to_owned(),
        size: a.size,
        sha256: a.sha256.to_ascii_lowercase(),
        requires: p.requires.clone(),
    })
}

#[cfg(test)]
mod tests;
