//! The catalog signature (minisign, Ed25519). The public key is compiled in; the secret key never touches the repo.

use minisign_verify::{PublicKey, Signature};

use crate::CatalogError;

/// The minisign public key (base64, the second line of a `.pub` file) that signs `catalog/catalog.json`.
///
/// The secret half is the owner's (`catalog/README.md`, "The signing key").
pub const PUBLIC_KEY: &str = "RWTRPM4U0GfxnBIqucneags0YIeOb15vBe6/KhFycm/Uq2brvPOz2ESV";

/// The minisign public key that signs `SHA256SUMS` of a release (docs/ARCHITECTURE.md, "Self-update"). Not the one of the
/// catalog: whoever can sign a list of drivers must not be able to replace the app.
///
/// `None` until the owner has made one: the app then looks for no new version. A test build brings its own key in
/// `LAMPKEY_RELEASE_KEY`, which is read when it is compiled.
pub const RELEASE_PUBLIC_KEY: Option<&str> = match option_env!("LAMPKEY_RELEASE_KEY") {
    Some(key) => Some(key),
    None => OWNERS_RELEASE_KEY,
};
const OWNERS_RELEASE_KEY: Option<&str> = None;

/// `Ok` only when `minisig` (the text of a `.minisig` file) is a valid signature of exactly `data` by `public_key`.
/// Legacy (non pre-hashed) signatures are refused.
pub fn verify(public_key: &str, data: &[u8], minisig: &str) -> Result<(), CatalogError> {
    let bad = |e: minisign_verify::Error| CatalogError::BadSignature(e.to_string());
    let key = PublicKey::from_base64(public_key).map_err(bad)?;
    let signature = Signature::decode(minisig).map_err(bad)?;
    key.verify(data, &signature, false).map_err(bad)
}
