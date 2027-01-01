//! The signature of a release: `SHA256SUMS.minisig` beside `SHA256SUMS`.

use std::{error::Error, fs};

use minisign::{PublicKey, sign as minisign_sign};

use crate::catalog_task::{keygen_as, secret_key};

const PASSWORD_ENV: &str = "RELEASE_SIGNING_PASSWORD";
const KEY_ENV: &str = "RELEASE_SIGNING_KEY";

pub fn keygen(dir: &str) -> Result<(), Box<dyn Error>> {
    keygen_as(dir, "release", PASSWORD_ENV)
}

/// Signs `file` with the key the app trusts. An app without a key looks for no update, so there is nothing to sign.
pub fn sign(file: &str, key_file: Option<&str>) -> Result<(), Box<dyn Error>> {
    let Some(trusted) = catalog::RELEASE_PUBLIC_KEY else {
        println!("no RELEASE_PUBLIC_KEY in crates/catalog/src/signature.rs: not signed");
        return Ok(());
    };
    let secret = secret_key(key_file, KEY_ENV, PASSWORD_ENV)?;
    let public = PublicKey::from_secret_key(&secret)?;
    if public.to_base64() != trusted {
        return Err(format!(
            "this key's public half is {}, the app trusts {trusted}: no app would take the update",
            public.to_base64()
        )
        .into());
    }
    let sums = fs::read(file)?;
    let comment = "Lampkey release, file:SHA256SUMS";
    let signature =
        minisign_sign(Some(&public), &secret, &sums[..], Some(comment), None)?.into_string();
    catalog::verify_signature(trusted, &sums, &signature)?;
    fs::write(format!("{file}.minisig"), signature)?;
    println!("signed {file}");
    Ok(())
}
