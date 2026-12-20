//! Which catalog is in force: the copy embedded in the exe, or a newer signed one fetched earlier.
//!
//! Trust: the embedded copy is part of the signed-by-us binary and needs no signature. A cached or fetched catalog
//! must verify against the compiled-in key and have a serial at least as high as the embedded and the cached ones.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use crate::{
    Catalog, CatalogError, MAX_CATALOG_BYTES,
    files::write_atomic,
    signature::{self, PUBLIC_KEY},
    transport::{Transport, fetch_bytes},
};

/// Where the signed catalog is published (the repository's raw files); the signature is this URL plus `.minisig`.
pub const CATALOG_URL: &str =
    "https://raw.githubusercontent.com/NoxLoveYa/led-setter/main/catalog/catalog.json";
const SIGNATURE_LIMIT: u64 = 32 * 1024;

const EMBEDDED_JSON: &str = include_str!("../../../catalog/catalog.json");

/// The catalog compiled into the exe: detection works offline and on first start.
pub fn embedded() -> &'static Catalog {
    static EMBEDDED: OnceLock<Catalog> = OnceLock::new();
    EMBEDDED.get_or_init(|| {
        Catalog::parse(EMBEDDED_JSON).expect("catalog/catalog.json is checked by a unit test")
    })
}

fn cache_files(dir: &Path) -> (PathBuf, PathBuf) {
    (dir.join("catalog.json"), dir.join("catalog.json.minisig"))
}

/// The cached catalog when its signature verifies and it parses. A bad or missing cache is `None`, with the reason
/// logged: the embedded copy then stands.
fn read_cache(dir: &Path, public_key: &str) -> Option<Catalog> {
    let (json_path, sig_path) = cache_files(dir);
    let json = fs::read(&json_path).ok()?;
    let sig = fs::read_to_string(&sig_path).ok()?;
    let checked = signature::verify(public_key, &json, &sig).and_then(|()| {
        Catalog::parse(
            std::str::from_utf8(&json).map_err(|e| CatalogError::Invalid(e.to_string()))?,
        )
    });
    checked
        .inspect_err(|e| log::warn!("ignoring the cached catalog: {e}"))
        .ok()
}

/// The catalog to use now: the verified cache when it is at least as new as `embedded`, else `embedded`.
pub fn load_with(dir: &Path, public_key: &str, embedded: &Catalog) -> Catalog {
    match read_cache(dir, public_key) {
        Some(cached) if cached.serial >= embedded.serial => cached,
        Some(cached) => {
            log::info!(
                "cached catalog serial {} is older than the embedded {}",
                cached.serial,
                embedded.serial
            );
            embedded.clone()
        }
        None => embedded.clone(),
    }
}

/// [`load_with`] for the real key and the embedded catalog. `dir` is `Paths::catalog_dir()`.
pub fn load(dir: &Path) -> Catalog {
    load_with(dir, PUBLIC_KEY, embedded())
}

/// Fetches `url` and `url.minisig`, verifies, applies the rollback rule and stores the pair in `dir`.
/// Errors leave the cache as it was.
pub fn refresh_with(
    transport: &dyn Transport,
    url: &str,
    dir: &Path,
    public_key: &str,
    embedded: &Catalog,
) -> Result<Catalog, CatalogError> {
    let json = fetch_bytes(transport, url, MAX_CATALOG_BYTES)?;
    let sig = fetch_bytes(transport, &format!("{url}.minisig"), SIGNATURE_LIMIT)?;
    let sig = String::from_utf8(sig).map_err(|e| CatalogError::BadSignature(e.to_string()))?;
    signature::verify(public_key, &json, &sig)?;
    let text = std::str::from_utf8(&json).map_err(|e| CatalogError::Invalid(e.to_string()))?;
    let fetched = Catalog::parse(text)?;
    let known = load_with(dir, public_key, embedded).serial;
    if fetched.serial < known {
        return Err(CatalogError::SerialTooLow {
            got: fetched.serial,
            known,
        });
    }
    let (json_path, sig_path) = cache_files(dir);
    write_atomic(&json_path, &json)?;
    write_atomic(&sig_path, sig.as_bytes())?;
    Ok(fetched)
}

/// [`refresh_with`] for the real URL, key and embedded catalog.
pub fn refresh(transport: &dyn Transport, dir: &Path) -> Result<Catalog, CatalogError> {
    refresh_with(transport, CATALOG_URL, dir, PUBLIC_KEY, embedded())
}
