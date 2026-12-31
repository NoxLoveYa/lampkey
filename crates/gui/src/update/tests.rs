use std::{
    collections::HashMap,
    fs,
    io::Cursor,
    path::Path,
    sync::{Mutex, atomic::Ordering},
};

use catalog::{FetchError, Response, Transport};
use minisign::{KeyAlgorithm, KeyPair};

use super::{
    is_newer,
    job::{self, Failure},
    may_go_back,
    release::{RELEASES, Release, ReleaseError, is_version},
    report::Report,
    store::{Found, State, Store, take_reopen},
};
use crate::sdk::backend::Cancel;

/// Releases signed with a key of the test.
struct GitHub {
    pair: KeyPair,
    files: HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl GitHub {
    fn new() -> Self {
        Self {
            pair: KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap(),
            files: HashMap::new(),
            asked: Mutex::default(),
        }
    }

    fn key(&self) -> String {
        self.pair.pk.to_base64()
    }

    fn sign(&self, text: &str) -> String {
        let (pk, sk) = (Some(&self.pair.pk), &self.pair.sk);
        let signature = minisign::sign(pk, sk, text.as_bytes(), None, None).unwrap();
        signature.into_string()
    }

    fn put(&mut self, folder: &str, name: &str, bytes: impl Into<Vec<u8>>) {
        let url = format!("{RELEASES}/{folder}/{name}");
        self.files.insert(url, bytes.into());
    }

    /// Publishes `version`, the newest from now on.
    fn publish(&mut self, version: &str) {
        let setup = setup(version);
        let sums = sums(version, &setup);
        let signature = self.sign(&sums);
        for folder in ["latest/download".to_owned(), format!("download/v{version}")] {
            self.put(&folder, "SHA256SUMS", sums.as_str());
            self.put(&folder, "SHA256SUMS.minisig", signature.as_str());
            let name = format!("lampkey-{version}-windows-x64-setup.exe");
            self.put(&folder, &name, setup.as_slice());
        }
    }
}

impl Transport for GitHub {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        self.asked.lock().unwrap().push(url.to_owned());
        let bytes = self.files.get(url).cloned().ok_or(FetchError::NotFound)?;
        Ok(Response {
            content_length: Some(bytes.len() as u64),
            body: Box::new(Cursor::new(bytes)),
        })
    }
}

fn setup(version: &str) -> Vec<u8> {
    format!("the installer of {version} ")
        .repeat(10_000)
        .into_bytes()
}

fn sums(version: &str, setup: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(setup);
    let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    let zip = "0".repeat(64);
    format!(
        "{hash}  lampkey-{version}-windows-x64-setup.exe\n{zip}  lampkey-{version}-windows-x64.zip\n"
    )
}

fn get(store: &Store, hub: &GitHub, version: &str) -> Result<std::path::PathBuf, Failure> {
    let cancel = Cancel::default();
    job::download(store, hub, &hub.key(), version, &cancel, &mut |_, _| {})
}

#[test]
fn versions_are_compared_by_their_numbers() {
    assert!(is_newer("1.10.0", "1.9.9") && !is_newer("1.2.0", "1.2.0"));
    assert!(is_version("1.10.0"));
    for bad in [
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "1..2",
        "",
        "1.2.3-rc1",
        "../1.2",
        "1.2.1234567",
    ] {
        assert!(!is_version(bad), "{bad}");
    }
}

#[test]
fn nobody_goes_back_past_the_oldest_way_back() {
    // 1.5.0 changed the files: it is the oldest one to go back to.
    assert!(!may_go_back("1.4.0", "1.5.0"));
    assert!(may_go_back("1.5.0", "1.5.0") && may_go_back("1.6.0", "1.5.0"));
    assert!(may_go_back("1.4.0", "0.0.0"));
    assert!(is_version(super::OLDEST_WAY_BACK));
    assert!(
        !is_newer(super::OLDEST_WAY_BACK, led_core::APP_VERSION),
        "OLDEST_WAY_BACK is a version that is out, or the one about to be"
    );
}

#[test]
fn a_release_counts_only_with_the_owners_signature() {
    let mut hub = GitHub::new();
    let key = hub.key();
    assert_eq!(
        job::look(&hub, &key),
        Ok(None),
        "no release with a signature"
    );
    hub.publish("1.3.0");
    assert_eq!(job::look(&hub, &key), Ok(Some("1.3.0".into())));

    let text = sums("9.0.0", b"evil");
    let stranger = GitHub::new().sign(&text);
    let refused = Release::signed(&key, text.clone(), stranger);
    assert!(matches!(refused, Err(ReleaseError::Signature(_))));
    // The list was changed after it was signed.
    let signature = hub.sign(&text);
    let changed = Release::signed(&key, text.replace("9.0.0", "9.0.1"), signature);
    assert!(matches!(changed, Err(ReleaseError::Signature(_))));
}

#[test]
fn a_list_with_no_installer_or_two_is_refused() {
    let hub = GitHub::new();
    let one = sums("1.3.0", b"a");
    for bad in [
        String::new(),
        "abc  lampkey-1.3.0-windows-x64-setup.exe\n".into(),
        one.replace("1.3.0", "../1.3.0"),
        format!("{one}{}", sums("1.4.0", b"b")),
    ] {
        let signature = hub.sign(&bad);
        let read = Release::signed(&hub.key(), bad.clone(), signature);
        assert!(matches!(read, Err(ReleaseError::NoSetup)), "{bad}");
    }
}

#[test]
fn an_installer_is_downloaded_once_and_checked_every_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("updates"));
    let mut hub = GitHub::new();
    hub.publish("1.3.0");
    let file = get(&store, &hub, "1.3.0").unwrap();
    assert_eq!(fs::read(&file).unwrap(), setup("1.3.0"));

    hub.asked.lock().unwrap().clear();
    get(&store, &hub, "1.3.0").unwrap();
    assert!(hub.asked.lock().unwrap().is_empty(), "it was kept");

    // Changed on the disk: it is not run, a good one takes its place.
    fs::write(&file, b"something else").unwrap();
    get(&store, &hub, "1.3.0").unwrap();
    assert_eq!(fs::read(&file).unwrap(), setup("1.3.0"));
}

#[test]
fn a_changed_download_and_another_version_are_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("updates"));
    let mut hub = GitHub::new();
    hub.publish("1.3.0");
    let name = "lampkey-1.3.0-windows-x64-setup.exe";
    hub.put("download/v1.3.0", name, "evil");
    assert_eq!(get(&store, &hub, "1.3.0"), Err(Failure::Damaged));
    assert_eq!(
        fs::read_dir(store.dir()).unwrap().count(),
        0,
        "nothing stays"
    );

    // An old release, signed as it is, in the place of the new one.
    let old = sums("1.1.0", b"old");
    let signature = hub.sign(&old);
    hub.put("download/v1.4.0", "SHA256SUMS", old);
    hub.put("download/v1.4.0", "SHA256SUMS.minisig", signature);
    assert_eq!(get(&store, &hub, "1.4.0"), Err(Failure::Damaged));
    assert_eq!(get(&store, &hub, "1.5.0"), Err(Failure::Missing));
}

#[test]
fn a_cancelled_download_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("updates"));
    let mut hub = GitHub::new();
    hub.publish("1.3.0");
    let cancel = Cancel::default();
    let mut totals = Vec::new();
    let got = job::download(
        &store,
        &hub,
        &hub.key(),
        "1.3.0",
        &cancel,
        &mut |_, total| {
            totals.push(total);
            cancel.store(true, Ordering::Relaxed);
        },
    );
    assert_eq!(got, Err(Failure::Cancelled));
    assert_eq!(totals[0], setup("1.3.0").len() as u64);
    assert_eq!(fs::read_dir(store.dir()).unwrap().count(), 0);
}

#[test]
fn each_start_knows_the_version_before() {
    let mut s = State::default();
    assert_eq!(s.started("1.3.0"), Found::Nothing, "the first start");
    assert_eq!((s.previous.clone(), s.skipped.clone()), (None, None));
    // Also when the installer was started by hand.
    assert_eq!(s.started("1.4.0"), Found::Updated);
    assert_eq!(s.previous.as_deref(), Some("1.3.0"));
    assert_eq!(s.started("1.4.0"), Found::Nothing);

    s.installing = Some("1.3.0".into());
    assert_eq!(s.started("1.3.0"), Found::WentBack);
    assert_eq!(s.previous, None, "never further back");
    assert_eq!(s.skipped.as_deref(), Some("1.4.0"));

    s.installing = Some("1.4.0".into());
    assert_eq!(s.started("1.3.0"), Found::Failed("1.4.0".into()));
    assert_eq!(s.installing, None, "told once");
    assert_eq!(s.started("1.5.0"), Found::Updated);
    assert_eq!((s.previous.as_deref(), s.skipped), (Some("1.3.0"), None));
}

#[test]
fn the_state_survives_other_versions_and_damage() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf());
    assert_eq!(store.read(), State::default());
    let state = State {
        version: "1.3.0".into(),
        ..State::default()
    };
    store.write(&state).unwrap();
    assert_eq!(store.read(), state);
    let file = dir.path().join("state.json");
    fs::write(&file, r#"{"version":"1.3.0","of a later version":[1]}"#).unwrap();
    assert_eq!(store.read(), state);
    fs::write(&file, r#"{"version":"1.3.0","asked":"noon","newest":4}"#).unwrap();
    assert_eq!(store.read(), state, "a wrong value costs only itself");
    fs::write(&file, "{").unwrap();
    assert_eq!(store.read(), State::default());
}

#[test]
fn only_the_installers_of_two_versions_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("updates"));
    let mut hub = GitHub::new();
    for version in ["1.2.9", "1.3.0", "1.4.0"] {
        hub.publish(version);
        get(&store, &hub, version).unwrap();
    }
    fs::write(store.dir().join("1-0.part"), b"half").unwrap();
    store.write(&State::default()).unwrap();
    store.sweep(&["1.3.0", "1.4.0"]);
    let key = hub.key();
    assert!(store.release(&key, "1.2.9").is_none());
    assert!(store.release(&key, "1.3.0").is_some() && store.release(&key, "1.4.0").is_some());
    let left = fs::read_dir(store.dir()).unwrap().count();
    assert_eq!(left, 7, "three files each, and the state");
}

#[test]
fn the_window_is_asked_for_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("updates"));
    assert!(!take_reopen(store.dir()));
    store.ask_reopen().unwrap();
    assert!(take_reopen(store.dir()));
    assert!(!take_reopen(store.dir()));
    // Left over from an installation that never ended.
    store.ask_reopen().unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let mark = fs::File::options()
        .write(true)
        .open(store.dir().join("reopen"))
        .unwrap();
    mark.set_modified(old).unwrap();
    drop(mark);
    assert!(!take_reopen(store.dir()));
}

fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.path().is_dir() {
            let inside = tree(&entry.path());
            found.extend(inside.into_iter().map(|(n, b)| (format!("{name}/{n}"), b)));
        } else {
            found.push((name, fs::read(entry.path()).unwrap()));
        }
    }
    found.sort();
    found
}

#[test]
fn looks_and_presets_are_copied_and_never_touched() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("lampkey");
    fs::create_dir_all(data.join("presets")).unwrap();
    fs::create_dir_all(data.join("profiles")).unwrap();
    fs::write(data.join("settings.json"), b"{}").unwrap();
    fs::write(data.join("presets/mine.json"), b"a preset").unwrap();
    fs::write(data.join("profiles/work.json"), b"a look").unwrap();
    let before = tree(&data);
    let store = Store::new(dir.path().join("updates"));
    store.back_up(&data).unwrap();
    let copy = store.dir().join("settings-before");
    assert_eq!(tree(&copy), before);
    assert_eq!(tree(&data), before);

    // The next copy takes the place of the first, whole.
    fs::remove_file(data.join("presets/mine.json")).unwrap();
    store.back_up(&data).unwrap();
    assert_eq!(tree(&copy), tree(&data));
    // The folder is gone: the copy before stays.
    assert!(store.back_up(&dir.path().join("nowhere")).is_err());
    assert_eq!(tree(&copy), tree(&data));
}

fn report(words: &str) -> String {
    Report {
        kind: "Light",
        words,
        keyboard: "Wooting 60HE, ANSI",
        version: "1.4.0",
        back_to: Some("1.3.0"),
        system: "Windows 11 (26100)",
    }
    .url()
}

#[test]
fn a_report_is_an_address_of_the_repository_with_the_words_in_it() {
    let url = report("It stops & \"blinks\" #1\nafter sleep");
    let start = "https://github.com/NoxLoveYa/lampkey/issues/new?template=bug.yml&title=Light%3A%20It%20stops%20%26%20%22blinks%22%20%231&happened=";
    assert!(url.starts_with(start), "{url}");
    assert!(url.contains("%0Aafter%20sleep") && url.contains("went%20back%20to%201.3.0"));
    assert_eq!(
        url.matches('&').count(),
        5,
        "nothing the user typed adds a field"
    );
    assert!(!url.contains("labels="), "a 404 for most people");
}

/// GitHub fills in a field by its id.
#[test]
fn the_form_has_the_fields_that_the_report_fills_in() {
    let form = include_str!("../../../../.github/ISSUE_TEMPLATE/bug.yml");
    let url = report("It stops.");
    for field in url.split('&').skip(2) {
        let id = field.split('=').next().unwrap();
        assert!(
            form.lines().any(|line| line.trim() == format!("id: {id}")),
            "{id}"
        );
    }
}

#[test]
fn a_long_report_is_cut_to_what_windows_opens() {
    for words in ["a ".repeat(3_000), "ção ".repeat(1_000), "💡".repeat(1_000)] {
        let url = report(&words);
        assert!(url.len() <= 2_000, "{}", url.len());
        assert!(url.len() > 1_900, "no more than needed: {}", url.len());
        assert!(url.contains("%E2%80%A6"), "it says that it was cut");
        assert!(url.contains("Windows%2011"));
    }
}

/// The same limits as in reports/report.js.
#[test]
fn a_report_fits_the_relay() {
    let relay = include_str!("../../../../reports/report.js");
    assert!(relay.contains("words: 4000,"));
    let kinds = super::report::KINDS.map(|k| format!("\"{k}\"")).join(", ");
    assert!(relay.contains(&format!("const KINDS = [{kinds}];")));
    let words = "💡".repeat(3_000);
    let json = Report {
        kind: "Light",
        words: &words,
        keyboard: "k",
        version: "1.4.0",
        back_to: None,
        system: "s",
    }
    .json();
    let read: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        read["words"].as_str().unwrap().encode_utf16().count(),
        4_000
    );
    assert!(json.len() < 16 * 1024 && read["back_to"].is_null());
}

/// A real request, to a server on this PC.
#[test]
fn the_answer_of_the_relay_decides() {
    use std::io::{Read, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/report", server.local_addr().unwrap());
    let codes = [201, 400, 404, 429, 502];
    let serve = std::thread::spawn(move || {
        codes.map(|code| {
            let (mut peer, _) = server.accept().unwrap();
            let mut got = String::new();
            while !got.ends_with("{\"a\":1}") {
                let mut some = [0; 512];
                let n = peer.read(&mut some).unwrap();
                got.push_str(&String::from_utf8_lossy(&some[..n]));
            }
            write!(
                peer,
                "HTTP/1.1 {code} x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            )
            .unwrap();
            got
        })
    });
    let sent = codes.map(|_| super::report::send(&url, "{\"a\":1}"));
    use super::report::Sent::{Later, Posted, Refused};
    assert_eq!(sent, [Posted, Refused, Refused, Later, Later]);
    let got = serve.join().unwrap();
    assert!(
        got[0].starts_with("POST /report ") && got[0].to_lowercase().contains("application/json")
    );
    // Nobody listens there any more.
    assert_eq!(super::report::send(&url, "{}"), Later);
    assert_eq!(
        super::report::send("http://example.com/report", "{}"),
        Later,
        "only https"
    );
}
