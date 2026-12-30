//! Catalog tests. Everything runs offline: temp dirs, a fake transport, throw-away signing keys.

use std::{
    collections::HashMap,
    io::{Cursor, Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use minisign::{KeyAlgorithm, KeyPair};
use sha2::{Digest, Sha256};

use crate::{install::Scratch, source::CACHE_FILE, transport::fetch_bytes, *};

const OS: &str = std::env::consts::OS;
const ARCH: &str = std::env::consts::ARCH;

fn sha(bytes: &[u8]) -> String {
    files_hex(&Sha256::digest(bytes))
}

fn files_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in files {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

const DLL_NAME: &str = "vendor.dll";

/// A catalog entry for an SDK whose archive holds `dll` (and some noise), plus the archive bytes.
fn sdk(version: &str, dll: &[u8]) -> (ProviderEntry, Artifact, Vec<u8>) {
    let zip = make_zip(&[
        ("readme.txt", b"not unpacked"),
        (DLL_NAME, dll),
        ("vendor.pdb", &[7u8; 5000]),
    ]);
    let artifact = Artifact {
        os: OS.into(),
        arch: ARCH.into(),
        version: version.into(),
        kind: "download".into(),
        url: format!("https://example.test/vendor-{version}.zip"),
        sha256: sha(&zip),
        size: zip.len() as u64,
        entry: DLL_NAME.into(),
        entry_sha256: sha(dll),
        authenticode_subject: None,
        min_app_version: None,
    };
    let provider = ProviderEntry {
        id: "vendor-rgb".into(),
        name: "Vendor RGB SDK".into(),
        vendor: "Vendor".into(),
        license: "MIT".into(),
        license_url: "https://example.test/license".into(),
        source_url: "https://example.test/source".into(),
        usb: vec![CatalogMatch {
            vid: 0x1234,
            pid: 0x5670,
            pid_mask: 0xFFF0,
        }],
        requires: None,
        artifacts: vec![artifact.clone()],
    };
    (provider, artifact, zip)
}

fn catalog_json(serial: u64, provider: &ProviderEntry) -> String {
    Catalog {
        schema: SCHEMA,
        serial,
        providers: vec![provider.clone()],
    }
    .to_json()
    .unwrap()
}

/// Serves canned bodies and records every URL asked for.
#[derive(Default)]
struct Fake {
    routes: HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl Fake {
    fn with(url: &str, body: Vec<u8>) -> Self {
        let mut f = Self::default();
        f.routes.insert(url.to_owned(), body);
        f
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Transport for Fake {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        self.asked.lock().unwrap().push(url.to_owned());
        let body = self
            .routes
            .get(url)
            .ok_or_else(|| FetchError::Network(format!("404 {url}")))?;
        Ok(Response {
            content_length: Some(body.len() as u64),
            body: Box::new(Cursor::new(body.clone())),
        })
    }
}

/// A body that never ends and does not announce a length; counts what was read from it.
struct Endless(Arc<AtomicU64>);

impl Read for Endless {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        buf.fill(0xAA);
        self.0.fetch_add(buf.len() as u64, Ordering::SeqCst);
        Ok(buf.len())
    }
}

struct EndlessTransport(Arc<AtomicU64>);

impl Transport for EndlessTransport {
    fn get(&self, _: &str) -> Result<Response, FetchError> {
        Ok(Response {
            content_length: None,
            body: Box::new(Endless(self.0.clone())),
        })
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn keypair() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}

fn sign_with(pair: &KeyPair, json: &str) -> String {
    minisign::sign(Some(&pair.pk), &pair.sk, json.as_bytes(), None, None)
        .unwrap()
        .into_string()
}

/// The cache file as `refresh_with` writes it.
fn write_cache(dir: &Path, catalog: &str, signature: &str) {
    let cached = serde_json::json!({ "catalog": catalog, "signature": signature });
    std::fs::write(dir.join(CACHE_FILE), cached.to_string()).unwrap();
}

// ---- the committed catalog ---------------------------------------------------------------------------------

// Its signature is not checked here: a pull request that edits it cannot sign it. The `catalog` workflow signs it on
// main, and `release.yml` refuses one that is not signed (`cargo xtask catalog-verify`).
#[test]
fn the_embedded_catalog_parses_and_lists_the_wooting_sdk() {
    let c = embedded();
    assert_eq!(c.schema, SCHEMA);
    let wooting = c.provider("wooting-rgb").unwrap();
    let a = wooting
        .artifact_for("windows", "x86_64", "0.1.0")
        .expect("a Windows build");
    assert_eq!(a.version, "1.8.0");
    assert!(a.url.starts_with("https://"));
    assert_eq!(a.entry, "wooting-rgb-sdk64.dll");
    assert_eq!(
        a.entry_sha256,
        "d01e9bbd4d05a826e9e0054561a5f61787fa18efcd122142f7dbf79fa254bec9"
    );
    assert_eq!(a.size, 179_800);
}

#[test]
fn the_offer_carries_what_the_consent_dialog_shows() {
    let offer = if OS == "windows" && ARCH == "x86_64" {
        offer(embedded(), "wooting-rgb").unwrap()
    } else {
        return;
    };
    assert_eq!(offer.vendor, "Wooting");
    assert_eq!(offer.version, "1.8.0");
    assert_eq!(offer.download_host, "github.com");
    assert_eq!(offer.size, 179_800);
    assert!(offer.license_url.starts_with("https://"));
    assert_eq!(offer.sha256.len(), 64);
    assert!(super::offer(embedded(), "no-such-provider").is_none());
}

// ---- catalog trust -------------------------------------------------------------------------------------------

#[test]
fn a_fetched_catalog_must_verify_and_is_cached() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let pair = keypair();
    let key = pair.pk.to_base64();
    let json = catalog_json(5, &provider);
    let mut fake = Fake::default();
    fake.routes.insert(
        "https://example.test/c.json".into(),
        json.clone().into_bytes(),
    );
    fake.routes.insert(
        "https://example.test/c.json.minisig".into(),
        sign_with(&pair, &json).into_bytes(),
    );
    let dir = tempfile::tempdir().unwrap();
    let embedded_catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    let got = refresh_with(
        &fake,
        "https://example.test/c.json",
        dir.path(),
        &key,
        &embedded_catalog,
    )
    .unwrap();
    assert_eq!(got.serial, 5);
    // The next start reads it from the cache, verified again.
    assert_eq!(load_with(dir.path(), &key, &embedded_catalog).serial, 5);
}

#[test]
fn a_bad_signature_is_rejected_and_nothing_is_cached() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let (trusted, attacker) = (keypair(), keypair());
    let json = catalog_json(9, &provider);
    let embedded_catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();

    let serve = |json: &str, sig: String| {
        let mut fake = Fake::default();
        fake.routes.insert(
            "https://example.test/c.json".into(),
            json.as_bytes().to_vec(),
        );
        fake.routes.insert(
            "https://example.test/c.json.minisig".into(),
            sig.into_bytes(),
        );
        fake
    };
    let run = |fake: &Fake| {
        refresh_with(
            fake,
            "https://example.test/c.json",
            dir.path(),
            &trusted.pk.to_base64(),
            &embedded_catalog,
        )
    };
    // Signed by another key.
    let err = run(&serve(&json, sign_with(&attacker, &json))).unwrap_err();
    assert!(matches!(err, CatalogError::BadSignature(_)), "{err}");
    // Signed by the right key, then one byte of the catalog flipped.
    let sig = sign_with(&trusted, &json);
    let flipped = json.replacen("\"serial\": 9", "\"serial\": 8", 1);
    assert_ne!(flipped, json);
    let err = run(&serve(&flipped, sig)).unwrap_err();
    assert!(matches!(err, CatalogError::BadSignature(_)), "{err}");
    // Not a signature at all.
    let err = run(&serve(&json, "garbage".into())).unwrap_err();
    assert!(matches!(err, CatalogError::BadSignature(_)), "{err}");
    assert!(names(dir.path()).is_empty(), "nothing was cached");
}

/// What an app meets between the merge of a changed catalog and its signing: the new list with the old signature.
#[test]
fn a_catalog_changed_and_not_signed_again_leaves_the_list_the_app_has() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let pair = keypair();
    let key = pair.pk.to_base64();
    let embedded_catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let serve = |json: String, signature: String| {
        let mut fake = Fake::default();
        fake.routes
            .insert("https://example.test/c.json".into(), json.into_bytes());
        fake.routes.insert(
            "https://example.test/c.json.minisig".into(),
            signature.into_bytes(),
        );
        refresh_with(
            &fake,
            "https://example.test/c.json",
            dir.path(),
            &key,
            &embedded_catalog,
        )
    };
    let signed = catalog_json(5, &provider);
    let signature = sign_with(&pair, &signed);
    serve(signed, signature.clone()).unwrap();

    let mut changed = provider.clone();
    changed.name = "Another brand's SDK".into();
    let err = serve(catalog_json(5, &changed), signature).unwrap_err();
    assert!(matches!(err, CatalogError::BadSignature(_)), "{err}");
    let kept = load_with(dir.path(), &key, &embedded_catalog);
    assert_eq!((kept.serial, &kept.providers[0].name), (5, &provider.name));
}

#[test]
fn a_cache_with_a_bad_signature_is_ignored() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let (trusted, attacker) = (keypair(), keypair());
    let json = catalog_json(50, &provider);
    let dir = tempfile::tempdir().unwrap();
    write_cache(dir.path(), &json, &sign_with(&attacker, &json));
    let embedded_catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    assert_eq!(
        load_with(dir.path(), &trusted.pk.to_base64(), &embedded_catalog).serial,
        1
    );
}

#[test]
fn a_lower_serial_is_rejected_equal_and_higher_pass() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let pair = keypair();
    let key = pair.pk.to_base64();
    let embedded_catalog = Catalog::parse(&catalog_json(5, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let fetch_serial = |serial: u64| {
        let json = catalog_json(serial, &provider);
        let mut fake = Fake::default();
        fake.routes.insert(
            "https://example.test/c.json".into(),
            json.clone().into_bytes(),
        );
        fake.routes.insert(
            "https://example.test/c.json.minisig".into(),
            sign_with(&pair, &json).into_bytes(),
        );
        refresh_with(
            &fake,
            "https://example.test/c.json",
            dir.path(),
            &key,
            &embedded_catalog,
        )
    };
    // Below the embedded serial.
    let err = fetch_serial(4).unwrap_err();
    assert!(
        matches!(err, CatalogError::SerialTooLow { got: 4, known: 5 }),
        "{err}"
    );
    assert_eq!(fetch_serial(5).unwrap().serial, 5);
    assert_eq!(fetch_serial(8).unwrap().serial, 8);
    // Below the cached serial: a signed, older catalog an attacker replays.
    let err = fetch_serial(7).unwrap_err();
    assert!(
        matches!(err, CatalogError::SerialTooLow { got: 7, known: 8 }),
        "{err}"
    );
    assert_eq!(load_with(dir.path(), &key, &embedded_catalog).serial, 8);
}

#[test]
fn a_cache_older_than_the_embedded_catalog_loses_to_it() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let pair = keypair();
    let json = catalog_json(2, &provider);
    let dir = tempfile::tempdir().unwrap();
    write_cache(dir.path(), &json, &sign_with(&pair, &json));
    let embedded_catalog = Catalog::parse(&catalog_json(6, &provider)).unwrap();
    assert_eq!(
        load_with(dir.path(), &pair.pk.to_base64(), &embedded_catalog).serial,
        6
    );
}

#[test]
fn the_cache_is_one_file_and_an_old_two_file_cache_is_ignored() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let pair = keypair();
    let key = pair.pk.to_base64();
    let embedded_catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    // What an earlier build wrote: a valid signed catalog in two files.
    let old = catalog_json(40, &provider);
    std::fs::write(dir.path().join("catalog.json"), &old).unwrap();
    std::fs::write(
        dir.path().join("catalog.json.minisig"),
        sign_with(&pair, &old),
    )
    .unwrap();
    assert_eq!(load_with(dir.path(), &key, &embedded_catalog).serial, 1);

    let json = catalog_json(5, &provider);
    let mut fake = Fake::default();
    fake.routes.insert(
        "https://example.test/c.json".into(),
        json.clone().into_bytes(),
    );
    fake.routes.insert(
        "https://example.test/c.json.minisig".into(),
        sign_with(&pair, &json).into_bytes(),
    );
    refresh_with(
        &fake,
        "https://example.test/c.json",
        dir.path(),
        &key,
        &embedded_catalog,
    )
    .unwrap();
    assert!(dir.path().join(CACHE_FILE).exists());
    assert_eq!(load_with(dir.path(), &key, &embedded_catalog).serial, 5);
    // A catalog beside the signature of another one is not a cache any more: they are one file, one write.
    let other = catalog_json(6, &provider);
    write_cache(dir.path(), &other, &sign_with(&pair, &json));
    assert_eq!(load_with(dir.path(), &key, &embedded_catalog).serial, 1);
}

#[test]
fn the_same_serial_with_other_content_is_refused() {
    let (provider, _, _) = sdk("1.0.0", b"dll");
    let mut other = provider.clone();
    other.name = "Another name".into();
    let pair = keypair();
    let key = pair.pk.to_base64();
    let embedded_catalog = Catalog::parse(&catalog_json(5, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let fetch = |json: String| {
        let mut fake = Fake::default();
        fake.routes.insert(
            "https://example.test/c.json".into(),
            json.clone().into_bytes(),
        );
        fake.routes.insert(
            "https://example.test/c.json.minisig".into(),
            sign_with(&pair, &json).into_bytes(),
        );
        refresh_with(
            &fake,
            "https://example.test/c.json",
            dir.path(),
            &key,
            &embedded_catalog,
        )
    };
    // Same serial, same content: fine.
    fetch(catalog_json(5, &provider)).unwrap();
    let err = fetch(catalog_json(5, &other)).unwrap_err();
    assert!(
        matches!(err, CatalogError::SameSerialOtherContent(5)),
        "{err}"
    );
    assert_eq!(
        load_with(dir.path(), &key, &embedded_catalog).providers[0].name,
        provider.name
    );
    // A higher serial may change anything.
    fetch(catalog_json(6, &other)).unwrap();
}

#[test]
fn a_catalog_over_the_size_limit_is_refused_while_streaming() {
    let served = Arc::new(AtomicU64::new(0));
    let err = fetch_bytes(
        &EndlessTransport(served.clone()),
        "https://example.test/c.json",
        MAX_CATALOG_BYTES,
    )
    .unwrap_err();
    assert!(matches!(err, FetchError::TooLarge { .. }), "{err}");
    assert!(served.load(Ordering::SeqCst) <= MAX_CATALOG_BYTES + 32 * 1024);
}

#[test]
fn an_unknown_catalog_schema_or_a_non_https_url_does_not_parse() {
    let (provider, artifact, _) = sdk("1.0.0", b"dll");
    let newer = catalog_json(1, &provider).replace("\"schema\": 1", "\"schema\": 2");
    assert!(matches!(
        Catalog::parse(&newer).unwrap_err(),
        CatalogError::UnknownSchema(2)
    ));
    let mut http = provider.clone();
    http.artifacts[0].url = artifact.url.replace("https://", "http://");
    let err = Catalog::parse(&catalog_json(1, &http)).unwrap_err();
    assert!(err.to_string().contains("not https://"), "{err}");
    let mut traversal = provider.clone();
    traversal.artifacts[0].entry = "../evil.dll".into();
    assert!(Catalog::parse(&catalog_json(1, &traversal)).is_err());
    let mut id = provider;
    id.id = "../x".into();
    assert!(Catalog::parse(&catalog_json(1, &id)).is_err());
}

// ---- download and install ------------------------------------------------------------------------------------

#[test]
fn an_http_url_is_refused_before_any_request() {
    let (provider, mut artifact, zip) = sdk("1.0.0", b"dll");
    artifact.url = artifact.url.replace("https://", "http://");
    let fake = Fake::with(&artifact.url, zip);
    let dir = tempfile::tempdir().unwrap();
    let err = Installs::new(dir.path())
        .install(&fake, &provider, &artifact, &mut |_, _| {})
        .unwrap_err();
    assert!(err.to_string().contains("not https://"), "{err}");
    assert!(fake.asked().is_empty(), "no request was made");
    assert!(names(dir.path()).is_empty());
}

#[test]
fn an_oversize_download_stops_at_the_limit_and_installs_nothing() {
    let (provider, artifact, _) = sdk("1.0.0", b"dll");
    let limit = artifact.download_limit();
    let served = Arc::new(AtomicU64::new(0));
    let dir = tempfile::tempdir().unwrap();
    let err = Installs::new(dir.path())
        .install(
            &EndlessTransport(served.clone()),
            &provider,
            &artifact,
            &mut |_, _| {},
        )
        .unwrap_err();
    assert!(
        matches!(err, InstallError::Fetch(FetchError::TooLarge { .. })),
        "{err}"
    );
    let read = served.load(Ordering::SeqCst);
    assert!(
        read <= limit + 32 * 1024,
        "read {read} bytes for a limit of {limit}"
    );
    assert!(names(dir.path()).is_empty(), "scratch files are gone");
}

#[test]
fn an_announced_size_over_the_limit_is_refused_without_reading() {
    let (provider, artifact, zip) = sdk("1.0.0", b"dll");
    let mut big = zip;
    big.resize(artifact.download_limit() as usize + 1, 0);
    let fake = Fake::with(&artifact.url, big);
    let dir = tempfile::tempdir().unwrap();
    let err = Installs::new(dir.path())
        .install(&fake, &provider, &artifact, &mut |_, _| {})
        .unwrap_err();
    assert!(
        matches!(err, InstallError::Fetch(FetchError::TooLarge { .. })),
        "{err}"
    );
}

#[test]
fn a_flipped_byte_in_the_archive_is_rejected_before_unzip() {
    let (provider, artifact, mut zip) = sdk("1.0.0", b"dll");
    let middle = zip.len() / 2;
    zip[middle] ^= 1;
    let fake = Fake::with(&artifact.url, zip);
    let dir = tempfile::tempdir().unwrap();
    let err = Installs::new(dir.path())
        .install(&fake, &provider, &artifact, &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, InstallError::ArchiveHash { .. }), "{err}");
    assert!(
        names(dir.path()).is_empty(),
        "nothing installed, scratch removed"
    );
}

#[test]
fn a_dll_that_differs_from_the_catalog_hash_is_rejected() {
    // The archive matches its own hash (a wrong catalog entry or a swapped DLL inside a re-zipped archive).
    let (provider, mut artifact, zip) = sdk("1.0.0", b"dll");
    artifact.entry_sha256 = sha(b"another dll");
    let fake = Fake::with(&artifact.url, zip);
    let dir = tempfile::tempdir().unwrap();
    let err = Installs::new(dir.path())
        .install(&fake, &provider, &artifact, &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, InstallError::EntryHash { .. }), "{err}");
    assert!(names(dir.path()).is_empty());
}

#[test]
fn an_archive_with_a_path_traversal_entry_is_refused() {
    for evil in [
        "../evil.dll",
        "a/../../evil.dll",
        "/abs.dll",
        "C:/win.dll",
        "dir\\x.dll",
    ] {
        let dll = b"dll";
        let zip = make_zip(&[(evil, b"x"), (DLL_NAME, dll)]);
        let (provider, mut artifact, _) = sdk("1.0.0", dll);
        artifact.sha256 = sha(&zip);
        artifact.size = zip.len() as u64;
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        std::fs::write(&archive, &zip).unwrap();
        let installs = Installs::new(dir.path().join("providers"));
        let err = installs
            .install_file(&archive, &provider, &artifact)
            .unwrap_err();
        assert!(
            matches!(err, InstallError::UnsafeArchive(_)),
            "{evil}: {err}"
        );
        assert!(!dir.path().join("evil.dll").exists());
        assert_eq!(installs.library("vendor-rgb"), None);
    }
}

#[test]
fn an_archive_with_a_symlink_or_without_the_entry_is_refused() {
    let dll = b"dll";
    let (provider, mut artifact, _) = sdk("1.0.0", dll);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path().join("providers"));
    let mut try_zip = |zip: Vec<u8>| {
        artifact.sha256 = sha(&zip);
        artifact.size = zip.len() as u64;
        let archive = dir.path().join("a.zip");
        std::fs::write(&archive, &zip).unwrap();
        installs
            .install_file(&archive, &provider, &artifact)
            .unwrap_err()
    };

    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file(DLL_NAME, opts).unwrap();
    w.write_all(dll).unwrap();
    w.add_symlink("link.dll", "C:/Windows/System32/kernel32.dll", opts)
        .unwrap();
    let err = try_zip(w.finish().unwrap().into_inner());
    assert!(matches!(err, InstallError::UnsafeArchive(m) if m.contains("symbolic")));

    let err = try_zip(make_zip(&[("other.dll", dll)]));
    assert!(matches!(err, InstallError::MissingEntry(_)), "{err}");
}

#[test]
fn install_records_the_path_and_hash_the_daemon_loads() {
    let dll = b"the vendor library";
    let (provider, artifact, zip) = sdk("1.0.0", dll);
    let fake = Fake::with(&artifact.url, zip.clone());
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    let mut seen = Vec::new();
    let done = installs
        .install(&fake, &provider, &artifact, &mut |d, total| {
            seen.push((d, total))
        })
        .unwrap();
    assert_eq!(seen.last(), Some(&(zip.len() as u64, zip.len() as u64)));
    assert_eq!(done.replaced, None);

    let lib = installs.library("vendor-rgb").unwrap();
    assert_eq!(lib, done.library);
    assert_eq!(
        lib.path,
        dir.path().join("vendor-rgb").join("1.0.0").join(DLL_NAME)
    );
    assert_eq!(lib.sha256, sha(dll));
    assert_eq!(std::fs::read(&lib.path).unwrap(), dll);
    // Only the listed file is unpacked, and no scratch folder is left.
    assert_eq!(
        names(&dir.path().join("vendor-rgb").join("1.0.0")),
        [DLL_NAME]
    );
    assert_eq!(names(dir.path()), ["installed.json", "vendor-rgb"]);

    let on_disk = installs.read().unwrap();
    assert_eq!(on_disk.schema, INSTALLED_SCHEMA);
    assert_eq!(on_disk.providers.len(), 1);
    assert_eq!(on_disk.providers[0].path, "vendor-rgb/1.0.0/vendor.dll");
    assert_eq!(installs.library("not-installed"), None);
}

#[test]
fn a_newer_installed_json_is_kept_and_nothing_is_installed() {
    let (provider, artifact, zip) = sdk("1.0.0", b"dll");
    let fake = Fake::with(&artifact.url, zip);
    let dir = tempfile::tempdir().unwrap();
    let newer = r#"{"schema":2,"things":{"changed":"shape"}}"#;
    std::fs::write(dir.path().join("installed.json"), newer).unwrap();
    let installs = Installs::new(dir.path());
    let err = installs
        .install(&fake, &provider, &artifact, &mut |_, _| {})
        .unwrap_err();
    assert!(
        matches!(err, InstallError::State(StateError::UnknownSchema(2))),
        "{err}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("installed.json")).unwrap(),
        newer
    );
    assert_eq!(
        names(dir.path()),
        ["installed.json"],
        "no files were unpacked either"
    );
    assert_eq!(installs.library("vendor-rgb"), None);
    assert!(installs.uninstall("vendor-rgb").is_err());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("installed.json")).unwrap(),
        newer
    );
}

#[test]
fn a_corrupt_installed_json_is_set_aside_and_replaced() {
    let (provider, artifact, zip) = sdk("1.0.0", b"dll");
    let fake = Fake::with(&artifact.url, zip);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("installed.json"), "{not json").unwrap();
    let installs = Installs::new(dir.path());
    assert_eq!(installs.library("vendor-rgb"), None);
    installs
        .install(&fake, &provider, &artifact, &mut |_, _| {})
        .unwrap();
    assert!(dir.path().join("installed.json.bad").exists());
    assert!(installs.library("vendor-rgb").is_some());
}

#[test]
fn an_installed_json_entry_that_points_outside_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    for path in ["../outside.dll", "/abs.dll", "C:/x.dll"] {
        let json = format!(
            r#"{{"schema":1,"providers":[{{"id":"vendor-rgb","version":"1.0.0","path":"{path}","sha256":"{}"}}]}}"#,
            "0".repeat(64)
        );
        std::fs::write(dir.path().join("installed.json"), json).unwrap();
        assert_eq!(
            Installs::new(dir.path()).library("vendor-rgb"),
            None,
            "{path}"
        );
    }
}

#[test]
fn an_update_installs_beside_the_old_version_and_commit_deletes_the_old_one() {
    let (provider, a1, z1) = sdk("1.0.0", b"old dll");
    let (_, a2, z2) = sdk("1.1.0", b"new dll");
    let mut fake = Fake::with(&a1.url, z1);
    fake.routes.insert(a2.url.clone(), z2);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();

    let done = installs
        .install(&fake, &provider, &a2, &mut |_, _| {})
        .unwrap();
    assert_eq!(done.replaced.as_deref(), Some("1.0.0"));
    assert_eq!(
        names(&dir.path().join("vendor-rgb")),
        ["1.0.0", "1.1.0"],
        "both on disk"
    );
    assert_eq!(
        installs.library("vendor-rgb").unwrap().sha256,
        sha(b"new dll")
    );
    assert_eq!(
        installs.read().unwrap().providers[0]
            .previous
            .as_ref()
            .unwrap()
            .version,
        "1.0.0"
    );

    installs.commit("vendor-rgb").unwrap();
    assert_eq!(names(&dir.path().join("vendor-rgb")), ["1.1.0"]);
    assert_eq!(installs.read().unwrap().providers[0].previous, None);
    assert_eq!(
        installs.library("vendor-rgb").unwrap().sha256,
        sha(b"new dll")
    );
}

#[test]
fn rollback_puts_the_old_version_back_in_force() {
    let (provider, a1, z1) = sdk("1.0.0", b"old dll");
    let (_, a2, z2) = sdk("1.1.0", b"new dll");
    let mut fake = Fake::with(&a1.url, z1);
    fake.routes.insert(a2.url.clone(), z2);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    installs
        .install(&fake, &provider, &a2, &mut |_, _| {})
        .unwrap();

    installs.rollback("vendor-rgb").unwrap();
    assert_eq!(names(&dir.path().join("vendor-rgb")), ["1.0.0"]);
    let lib = installs.library("vendor-rgb").unwrap();
    assert_eq!(lib.sha256, sha(b"old dll"));
    assert!(lib.path.exists());
    // Nothing to roll back to is not an error; an unknown id is.
    installs.rollback("vendor-rgb").unwrap();
    assert!(installs.rollback("nope").is_err());
}

#[test]
fn a_failed_update_leaves_the_working_version_alone() {
    let (provider, a1, z1) = sdk("1.0.0", b"old dll");
    let (_, a2, mut z2) = sdk("1.1.0", b"new dll");
    let mid = z2.len() / 2;
    z2[mid] ^= 1;
    let mut fake = Fake::with(&a1.url, z1);
    fake.routes.insert(a2.url.clone(), z2);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    assert!(
        installs
            .install(&fake, &provider, &a2, &mut |_, _| {})
            .is_err()
    );
    assert_eq!(
        installs.library("vendor-rgb").unwrap().sha256,
        sha(b"old dll")
    );
    assert_eq!(names(&dir.path().join("vendor-rgb")), ["1.0.0"]);
}

#[test]
fn reinstalling_the_same_version_repairs_it() {
    let dll = b"dll";
    let (provider, a1, z1) = sdk("1.0.0", dll);
    let fake = Fake::with(&a1.url, z1);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    let file = installs.library("vendor-rgb").unwrap().path;
    std::fs::write(&file, b"corrupted").unwrap();
    let done = installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    assert_eq!(done.replaced, None);
    assert_eq!(std::fs::read(&file).unwrap(), dll);
    assert_eq!(installs.read().unwrap().providers.len(), 1);
}

#[test]
fn uninstall_removes_the_files_and_the_entry() {
    let (provider, a1, z1) = sdk("1.0.0", b"dll");
    let fake = Fake::with(&a1.url, z1);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    installs.uninstall("vendor-rgb").unwrap();
    assert_eq!(installs.library("vendor-rgb"), None);
    assert!(installs.read().unwrap().providers.is_empty());
    assert_eq!(names(dir.path()), ["installed.json"]);
    // Again, and for an id that never was: fine.
    installs.uninstall("vendor-rgb").unwrap();
    assert!(installs.uninstall("../x").is_err());
}

/// Replaces the installed DLL with a copy of a system DLL and loads it, as the daemon loads a provider's SDK.
/// A mapped DLL cannot be deleted, while its folder can still be renamed (Windows 11): the case `uninstall` guards.
#[cfg(windows)]
fn load_installed_dll(installs: &Installs) -> libloading::Library {
    let path = installs.library("vendor-rgb").unwrap().path;
    std::fs::copy(r"C:\Windows\System32\version.dll", &path).unwrap();
    // SAFETY: version.dll runs nothing of interest in its entry point.
    unsafe { libloading::Library::new(&path) }.unwrap()
}

#[cfg(windows)]
#[test]
fn uninstall_of_a_loaded_library_fails_and_changes_nothing() {
    let (provider, a1, z1) = sdk("1.0.0", b"dll");
    let fake = Fake::with(&a1.url, z1);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    let lib = installs.library("vendor-rgb").unwrap();
    let loaded = load_installed_dll(&installs);

    assert!(installs.uninstall("vendor-rgb").is_err());
    assert!(installs.library("vendor-rgb").is_some(), "the entry stays");
    assert!(
        lib.path.exists(),
        "and so does the file, where the entry says"
    );
    assert_eq!(
        names(dir.path()),
        ["installed.json", "vendor-rgb"],
        "no trash left"
    );

    drop(loaded);
    installs.uninstall("vendor-rgb").unwrap();
    assert_eq!(installs.library("vendor-rgb"), None);
    assert_eq!(names(dir.path()), ["installed.json"]);
}

#[cfg(windows)]
#[test]
fn a_commit_that_cannot_delete_the_old_version_keeps_it_recorded() {
    let (provider, a1, z1) = sdk("1.0.0", b"old dll");
    let (_, a2, z2) = sdk("1.1.0", b"new dll");
    let mut fake = Fake::with(&a1.url, z1);
    fake.routes.insert(a2.url.clone(), z2);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    let loaded = load_installed_dll(&installs);
    installs
        .install(&fake, &provider, &a2, &mut |_, _| {})
        .unwrap();

    assert!(installs.commit("vendor-rgb").is_err());
    let kept = installs.read().unwrap().providers[0].previous.clone();
    assert_eq!(kept.map(|p| p.version).as_deref(), Some("1.0.0"));

    drop(loaded);
    installs.commit("vendor-rgb").unwrap();
    assert_eq!(installs.read().unwrap().providers[0].previous, None);
    assert_eq!(names(&dir.path().join("vendor-rgb")), ["1.1.0"]);
}

#[cfg(windows)]
#[test]
// Windows only, where this is the read-only attribute and nothing more.
#[allow(clippy::permissions_set_readonly_false)]
fn a_reinstall_that_cannot_record_itself_keeps_the_listed_copy() {
    let (provider, a1, z1) = sdk("1.0.0", b"dll");
    let fake = Fake::with(&a1.url, z1);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    let file = installs.library("vendor-rgb").unwrap().path;
    std::fs::write(&file, b"marker").unwrap();

    // A read-only `installed.json` cannot be replaced: the write at the end of the install fails.
    let record = dir.path().join("installed.json");
    let mut perms = std::fs::metadata(&record).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&record, perms.clone()).unwrap();
    let result = installs.install(&fake, &provider, &a1, &mut |_, _| {});
    perms.set_readonly(false);
    std::fs::set_permissions(&record, perms).unwrap();

    assert!(result.is_err());
    assert_eq!(
        std::fs::read(&file).unwrap(),
        b"marker",
        "the listed copy is still there"
    );
    assert_eq!(
        names(dir.path()),
        ["installed.json", "vendor-rgb"],
        "and nothing is left over"
    );
}

#[test]
fn two_scratch_folders_for_one_id_are_distinct() {
    let dir = tempfile::tempdir().unwrap();
    let a = Scratch::new(dir.path(), "vendor-rgb").unwrap();
    let b = Scratch::new(dir.path(), "vendor-rgb").unwrap();
    assert_ne!(a.0, b.0);
    assert!(a.0.is_dir() && b.0.is_dir());
}

#[test]
fn sweep_deletes_leftovers_and_keeps_what_the_state_lists() {
    let (provider, a1, z1) = sdk("1.0.0", b"old dll");
    let (_, a2, z2) = sdk("1.1.0", b"new dll");
    let mut fake = Fake::with(&a1.url, z1);
    fake.routes.insert(a2.url.clone(), z2);
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    installs
        .install(&fake, &provider, &a1, &mut |_, _| {})
        .unwrap();
    // 1.1.0 installed but not committed: both versions are listed and both stay.
    installs
        .install(&fake, &provider, &a2, &mut |_, _| {})
        .unwrap();
    let make = |rel: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("f"), b"x").unwrap();
    };
    // Other processes' scratch and trash (pid 1 is not this process), and a version no entry lists.
    make(".tmp-vendor-rgb-1-0");
    make(".trash-vendor-rgb-1-3");
    make("vendor-rgb/0.9.0");
    make("gone-rgb/1.0.0");
    // This process's own scratch belongs to a job that may still run.
    let own = Scratch::new(dir.path(), "vendor-rgb").unwrap();

    installs.sweep();

    let own_name = own.0.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        names(dir.path()),
        [own_name.as_str(), "installed.json", "vendor-rgb"]
    );
    assert_eq!(names(&dir.path().join("vendor-rgb")), ["1.0.0", "1.1.0"]);
    assert!(installs.library("vendor-rgb").unwrap().path.exists());
}

#[test]
fn sweep_leaves_everything_when_the_state_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("installed.json"), r#"{"schema":2}"#).unwrap();
    let version = dir.path().join("vendor-rgb").join("1.0.0");
    std::fs::create_dir_all(&version).unwrap();
    Installs::new(dir.path()).sweep();
    assert!(version.is_dir());
}

// ---- an install made before installed.json existed --------------------------------------------------------

#[test]
fn an_sdk_installed_by_an_earlier_build_is_adopted() {
    let dll = b"the old install";
    let (provider, artifact, _) = sdk("1.0.0", dll);
    let catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("vendor-rgb").join("1.0.0").join(DLL_NAME);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, dll).unwrap();
    let installs = Installs::new(dir.path());
    assert_eq!(installs.library("vendor-rgb"), None, "no entry yet");

    assert_eq!(installs.adopt_legacy(&catalog), ["vendor-rgb"]);
    let lib = installs.library("vendor-rgb").unwrap();
    assert_eq!((lib.path, lib.sha256), (file, artifact.entry_sha256));
    // Written to disk, and a second run changes nothing.
    assert!(dir.path().join("installed.json").exists());
    assert!(installs.adopt_legacy(&catalog).is_empty());
}

#[test]
fn the_first_resolve_adopts_an_sdk_of_an_earlier_build() {
    let dll = b"the old install";
    let (provider, artifact, _) = sdk("1.0.0", dll);
    let catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("vendor-rgb").join("1.0.0").join(DLL_NAME);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, dll).unwrap();
    let installs = Installs::new(dir.path());
    assert_eq!(installs.library("vendor-rgb"), None, "no entry before");

    let lib = installs.resolve_with("vendor-rgb", &catalog).unwrap();
    assert_eq!((lib.path, lib.sha256), (file, artifact.entry_sha256));
    assert!(dir.path().join("installed.json").exists());
}

#[test]
fn a_file_at_the_old_path_with_another_hash_is_not_adopted() {
    let (provider, _, _) = sdk("1.0.0", b"the real dll");
    let catalog = Catalog::parse(&catalog_json(1, &provider)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("vendor-rgb").join("1.0.0").join(DLL_NAME);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"a flipped or planted dll").unwrap();
    let installs = Installs::new(dir.path());
    assert!(installs.adopt_legacy(&catalog).is_empty());
    assert_eq!(installs.library("vendor-rgb"), None);
    assert!(!dir.path().join("installed.json").exists());
}

#[test]
fn resolve_without_an_entry_or_an_old_install_is_none() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Installs::new(dir.path()).resolve("wooting-rgb"), None);
    assert_eq!(
        Installs::new(dir.path().join("missing")).resolve("wooting-rgb"),
        None
    );
}

// ---- the real artifact -------------------------------------------------------------------------------------------

/// Downloads the embedded catalog's Wooting SDK from GitHub and checks both hashes.
/// `cargo test -p catalog --features download -- --ignored live`
#[cfg(feature = "download")]
#[test]
#[ignore = "downloads about 180 KB from github.com"]
fn live_download_of_the_wooting_sdk_matches_both_hashes() {
    let catalog = embedded();
    let provider = catalog.provider("wooting-rgb").unwrap();
    let artifact = provider.artifact_for("windows", "x86_64", "0.1.0").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let installs = Installs::new(dir.path());
    let done = installs
        .install(&Http::new(), provider, artifact, &mut |_, _| {})
        .expect("the catalog URL, size and both hashes are right");
    assert_eq!(done.library.sha256, artifact.entry_sha256);
    let dll = std::fs::read(&done.library.path).unwrap();
    assert_eq!(sha(&dll), artifact.entry_sha256);
    assert_eq!(
        names(&dir.path().join("wooting-rgb").join("1.8.0")),
        ["wooting-rgb-sdk64.dll"]
    );
}
