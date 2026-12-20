//! The catalog signature (minisign, Ed25519). The public key is compiled in; the secret key never touches the repo.

use minisign_verify::{PublicKey, Signature};

use crate::CatalogError;

/// The minisign public key (base64, the second line of a `.pub` file) that signs `catalog/catalog.json`.
///
/// TODO(owner): replace with the production key (`catalog/README.md`, "Key ceremony"). This one is a development
/// key. Its secret half is unencrypted in `%LOCALAPPDATA%\Temp\opencode\led-setter-dev-key` on the dev machine, and
/// it must never sign a published catalog; the committed catalog carries its signature only so the build works end to
/// end. Until the owner swaps it the catalog is not a trust root, and `release.yml` fails while this marker stays.
pub const PUBLIC_KEY: &str = "RWTj8XGxkTFizWJPwYWBoZ3ryi/LqAIw9MUwL2etEWJRa3+PperEdHxJ";

/// `Ok` only when `minisig` (the text of a `.minisig` file) is a valid signature of exactly `data` by `public_key`.
/// Legacy (non pre-hashed) signatures are refused.
pub fn verify(public_key: &str, data: &[u8], minisig: &str) -> Result<(), CatalogError> {
    let bad = |e: minisign_verify::Error| CatalogError::BadSignature(e.to_string());
    let key = PublicKey::from_base64(public_key).map_err(bad)?;
    let signature = Signature::decode(minisig).map_err(bad)?;
    key.verify(data, &signature, false).map_err(bad)
}
