//! Key generation, signing and checking of `catalog/catalog.json`.

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey, SecretKeyBox, sign as minisign_sign};

type Res<T> = Result<T, Box<dyn Error>>;

const PASSWORD_ENV: &str = "CATALOG_SIGNING_PASSWORD";
const KEY_ENV: &str = "CATALOG_SIGNING_KEY";

fn catalog_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("catalog")
        .join("catalog.json")
}

fn signature_file() -> PathBuf {
    catalog_file().with_file_name("catalog.json.minisig")
}

/// Writes `catalog.key` (secret) and `catalog.pub` into `dir`, prints the public key for `signature.rs`.
/// The secret key is encrypted with `CATALOG_SIGNING_PASSWORD` when that is set. Without it the key is plain text:
/// fine for a throw-away development key, never for the production one.
pub fn keygen(dir: &str) -> Res<()> {
    keygen_as(dir, "catalog", PASSWORD_ENV)
}

/// Writes `<name>.key` and `<name>.pub`; the password is in `password_env`.
pub fn keygen_as(dir: &str, name: &str, password_env: &str) -> Res<()> {
    let dir = Path::new(dir);
    let (key_file, pub_file) = (
        dir.join(format!("{name}.key")),
        dir.join(format!("{name}.pub")),
    );
    if key_file.exists() || pub_file.exists() {
        return Err(format!(
            "{} or {} exists: not overwriting",
            key_file.display(),
            pub_file.display()
        )
        .into());
    }
    fs::create_dir_all(dir)?;
    // Ed25519, not the newer SLH-DSA default: the signature stays 100 bytes and `minisign -G` of every version reads it.
    let pair = match std::env::var(password_env).ok().filter(|p| !p.is_empty()) {
        Some(password) => {
            KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, Some(password))?
        }
        None => {
            eprintln!(
                "xtask: {password_env} is not set: the secret key is NOT encrypted (development only)"
            );
            KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)?
        }
    };
    let comment = format!("Lampkey {name} signing key");
    fs::write(&key_file, pair.sk.to_box(Some(&comment))?.into_string())?;
    fs::write(&pub_file, pair.pk.to_box()?.into_string())?;
    println!("secret key: {}", key_file.display());
    println!("public key file: {}", pub_file.display());
    println!("PUBLIC_KEY = {}", pair.pk.to_base64());
    Ok(())
}

pub fn sign(flags: &[&str]) -> Res<()> {
    let mut bump = false;
    let mut check = false;
    let mut key_file = None;
    let mut it = flags.iter();
    while let Some(&flag) = it.next() {
        match flag {
            "--bump" => bump = true,
            "--check-artifacts" => check = true,
            "--key-file" => key_file = Some(*it.next().ok_or("--key-file needs a path")?),
            other => return Err(format!("unknown flag {other}").into()),
        }
    }
    let secret = secret_key(key_file, KEY_ENV, PASSWORD_ENV)?;
    let public = PublicKey::from_secret_key(&secret)?;
    // A key the app does not trust would sign a catalog every client then rejects.
    if public.to_base64() != catalog::PUBLIC_KEY {
        return Err(format!(
            "this key's public half is {}, the app trusts {}: swap them in crates/catalog/src/signature.rs first",
            public.to_base64(),
            catalog::PUBLIC_KEY
        )
        .into());
    }

    let path = catalog_file();
    let mut json = fs::read_to_string(&path)?;
    if bump {
        json = bump_serial(&json)?;
    }
    let catalog = catalog::Catalog::parse(&json)?;
    if check {
        check_artifacts(&catalog)?;
    }
    let comment = format!("file:catalog.json serial:{}", catalog.serial);
    let signature = minisign_sign(
        Some(&public),
        &secret,
        json.as_bytes(),
        Some(&comment),
        None,
    )?;
    fs::write(&path, &json)?;
    fs::write(signature_file(), signature.into_string())?;
    println!("signed catalog serial {}", catalog.serial);
    Ok(())
}

/// The key in `file`, else in the variable `key_env`; its password is in `password_env`.
pub fn secret_key(file: Option<&str>, key_env: &str, password_env: &str) -> Res<SecretKey> {
    let text = match file {
        Some(path) => fs::read_to_string(path)?,
        None => std::env::var(key_env).map_err(|_| {
            format!("no key: pass --key-file or set {key_env} to the secret key's text")
        })?,
    };
    let secret = SecretKeyBox::from_string(&text)?;
    Ok(
        match std::env::var(password_env).ok().filter(|p| !p.is_empty()) {
            Some(password) => secret.into_secret_key(Some(password))?,
            None => secret.into_unencrypted_secret_key()?,
        },
    )
}

pub fn verify() -> Res<()> {
    let json = fs::read_to_string(catalog_file())?;
    let sig = fs::read_to_string(signature_file())?;
    catalog::verify_signature(catalog::PUBLIC_KEY, json.as_bytes(), &sig).map_err(|e| {
        format!(
            "catalog/catalog.json.minisig does not sign catalog/catalog.json as it is ({e}). The `catalog` workflow \
             signs it after a change on main: catalog/README.md."
        )
    })?;
    let catalog = catalog::Catalog::parse(&json)?;
    println!("catalog serial {} verifies", catalog.serial);
    Ok(())
}

/// Adds one to the `"serial": N` line, leaving the rest of the file as a person wrote it.
fn bump_serial(json: &str) -> Res<String> {
    let mut out = String::with_capacity(json.len());
    let mut done = false;
    for line in json.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if !done && let Some(rest) = trimmed.strip_prefix("\"serial\":") {
            let value = rest.trim().trim_end_matches(',');
            let next = value.parse::<u64>()? + 1;
            let indent = &line[..line.len() - trimmed.len()];
            let comma = if rest.trim_end().ends_with(',') {
                ","
            } else {
                ""
            };
            let eol = &line[line.trim_end_matches(['\r', '\n']).len()..];
            out.push_str(&format!("{indent}\"serial\": {next}{comma}{eol}"));
            done = true;
        } else {
            out.push_str(line);
        }
    }
    if !done {
        return Err("no \"serial\" line in catalog.json".into());
    }
    Ok(out)
}

/// Downloads every `download` artifact and runs it through the app's own install checks (size limit, archive hash,
/// unpack, entry hash) in a scratch folder.
fn check_artifacts(catalog: &catalog::Catalog) -> Res<()> {
    let http = catalog::Http::new();
    for provider in &catalog.providers {
        for artifact in provider.artifacts.iter().filter(|a| a.kind == "download") {
            let scratch = tempfile::tempdir()?;
            let installs = catalog::Installs::new(scratch.path());
            installs
                .install(&http, provider, artifact, &mut |_, _| {})
                .map_err(|e| format!("{} {}: {e}", provider.id, artifact.version))?;
            println!("{} {} {}: ok", provider.id, artifact.version, artifact.url);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::bump_serial;

    #[test]
    fn bump_changes_only_the_serial_line() {
        let json = "{\n  \"schema\": 1,\n  \"serial\": 9,\n  \"providers\": []\n}\n";
        assert_eq!(
            bump_serial(json).unwrap(),
            "{\n  \"schema\": 1,\n  \"serial\": 10,\n  \"providers\": []\n}\n"
        );
        assert!(bump_serial("{}").is_err());
    }
}
