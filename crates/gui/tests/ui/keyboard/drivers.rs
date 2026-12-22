//! A fake world of drivers: a signed list, archives to download, a network that can be cut, and a temp folder they are
//! installed to.

use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    io::{Cursor, Read, Write},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use catalog::{
    Artifact, Catalog, CatalogError, FetchError, Installs, ProviderEntry, Response as NetResponse,
    Transport,
};
use gui::sdk::{Backend, Env, Msg, backend::Catalogs};
use led_core::device::SdkOffer;
use sha2::{Digest, Sha256};

const OS: &str = std::env::consts::OS;
const ARCH: &str = std::env::consts::ARCH;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn dll(id: &str, version: &str) -> Vec<u8> {
    format!("pretend {id} library {version}").into_bytes()
}

fn zip_of(dll: &[u8]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("vendor.dll", opts).unwrap();
    w.write_all(dll).unwrap();
    w.start_file("padding.bin", opts).unwrap();
    w.write_all(&vec![7u8; 180_000]).unwrap();
    w.finish().unwrap().into_inner()
}

pub fn url_of(id: &str, version: &str) -> String {
    format!("https://dl.example.test/{id}-{version}.zip")
}

/// A catalog entry and the archive its download serves.
fn provider(
    id: &str,
    name: &str,
    vendor: &str,
    license: &str,
    version: &str,
) -> (ProviderEntry, Vec<u8>) {
    let library = dll(id, version);
    let zip = zip_of(&library);
    let entry = ProviderEntry {
        id: id.into(),
        name: name.into(),
        vendor: vendor.into(),
        license: license.into(),
        license_url: format!("https://example.test/{id}/license"),
        source_url: format!("https://example.test/{id}/source"),
        usb: vec![],
        requires: None,
        artifacts: vec![Artifact {
            os: OS.into(),
            arch: ARCH.into(),
            version: version.into(),
            kind: "download".into(),
            url: url_of(id, version),
            sha256: hex(&Sha256::digest(&zip)),
            size: zip.len() as u64,
            entry: "vendor.dll".into(),
            entry_sha256: hex(&Sha256::digest(&library)),
            authenticode_subject: None,
            min_app_version: None,
        }],
    };
    (entry, zip)
}

#[derive(Default)]
pub struct FakeNet {
    pub routes: Mutex<HashMap<String, Vec<u8>>>,
}

impl Transport for FakeNet {
    fn get(&self, url: &str) -> Result<NetResponse, FetchError> {
        let body = self
            .routes
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| FetchError::Network(format!("no route to {url}")))?;
        Ok(NetResponse {
            content_length: Some(body.len() as u64),
            body: Box::new(Cursor::new(body)) as Box<dyn Read + Send>,
        })
    }
}

/// The signed list: `current` is the cache; `refresh` counts the requests (the 24 h throttle is checked with it)
/// and answers with the same list, or as if offline.
struct FakeCatalogs {
    catalog: Catalog,
    refreshes: Arc<AtomicUsize>,
    online: Mutex<bool>,
}

impl Catalogs for FakeCatalogs {
    fn current(&self) -> Catalog {
        self.catalog.clone()
    }

    fn refresh(&self, _: &dyn Transport) -> Result<Catalog, CatalogError> {
        self.refreshes.fetch_add(1, Ordering::Relaxed);
        if *self.online.lock().unwrap() {
            Ok(self.catalog.clone())
        } else {
            Err(FetchError::Network("offline".into()).into())
        }
    }
}

pub type Jobs = Rc<std::cell::RefCell<VecDeque<Box<dyn FnOnce() + Send>>>>;

pub const WOOTING: &str = "wooting-rgb";
pub const RAZER: &str = "razer-chroma";
pub const CORSAIR: &str = "corsair-icue";

/// The drivers as they are listed: id, name, maker, licence, version.
const LISTED: [(&str, &str, &str, &str, &str); 3] = [
    (WOOTING, "Wooting RGB SDK", "Wooting", "MPL-2.0", "1.8.0"),
    (RAZER, "Razer Chroma SDK", "Razer", "Proprietary", "3.1.0"),
    (
        CORSAIR,
        "Corsair iCUE SDK",
        "Corsair",
        "Proprietary",
        "4.1.0",
    ),
];

pub struct Drivers {
    /// Jobs wait here until the test lets them run, so a shot can show the dialog mid-download.
    pub jobs: Jobs,
    pub inbox: Arc<Mutex<VecDeque<Msg>>>,
    pub net: Arc<FakeNet>,
    /// The requests of the daily check.
    pub refreshes: Arc<AtomicUsize>,
    pub now: Rc<Cell<u64>>,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

impl Drivers {
    /// `listed`: the ids of the signed list. `installed`: the versions on this computer, in any order.
    pub fn new(listed: &[&str], installed: &[(&str, &str)]) -> (Self, Env) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("providers");
        let net = Arc::new(FakeNet::default());
        let installs = Installs::new(&root);
        let made = |id: &str, version: Option<&str>| {
            let (id, name, maker, licence, newest) =
                *LISTED.iter().find(|l| l.0 == id).expect("a known driver");
            provider(id, name, maker, licence, version.unwrap_or(newest))
        };
        let serve = |entry: &ProviderEntry, zip: Vec<u8>| {
            let url = entry.artifacts[0].url.clone();
            net.routes.lock().unwrap().insert(url, zip);
        };
        for (id, version) in installed {
            let (entry, zip) = made(id, Some(version));
            serve(&entry, zip);
            installs
                .install(&*net, &entry, &entry.artifacts[0], &mut |_, _| {})
                .unwrap();
        }
        let mut catalog = Catalog {
            schema: catalog::SCHEMA,
            serial: 1,
            providers: vec![],
        };
        for id in listed {
            let (entry, zip) = made(id, None);
            serve(&entry, zip);
            catalog.providers.push(entry);
        }
        let refreshes = Arc::new(AtomicUsize::new(0));
        let backend = Backend {
            installs,
            catalogs: Arc::new(FakeCatalogs {
                catalog,
                refreshes: refreshes.clone(),
                online: Mutex::new(true),
            }),
            transport: net.clone(),
            stamp_dir: dir.path().join("catalog"),
        };
        let inbox: Arc<Mutex<VecDeque<Msg>>> = Arc::default();
        let jobs: Jobs = Rc::default();
        let now = Rc::new(Cell::new(1_000_000u64));
        let (queue, deferred, clock) = (inbox.clone(), jobs.clone(), now.clone());
        let env = Env::new(
            backend,
            Arc::new(move |msg| queue.lock().unwrap().push_back(msg)),
            Box::new(move |job| deferred.borrow_mut().push_back(job)),
            Box::new(move || clock.get()),
        );
        let world = Self {
            jobs,
            inbox,
            net,
            refreshes,
            now,
            root,
            _dir: dir,
        };
        (world, env)
    }

    /// The folders of the installed versions.
    pub fn versions(&self, id: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join(id))
            .map(|rd| {
                rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

/// What the daemon offers for a Wooting keyboard without its driver.
pub fn wooting_offer() -> SdkOffer {
    SdkOffer {
        provider: WOOTING.into(),
        name: "Wooting RGB SDK".into(),
        vendor: "Wooting".into(),
        version: "1.8.0".into(),
        license: "MPL-2.0".into(),
        license_url: "https://example.test/wooting-rgb/license".into(),
        download_host: "dl.example.test".into(),
        size: 180_000,
        sha256: "00".into(),
        requires: None,
    }
}
