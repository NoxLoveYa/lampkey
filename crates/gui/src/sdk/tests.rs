//! The install flow end to end without a window: the real state machine and the real jobs, on a temp folder, with a
//! fake network and a fake daemon. Nothing here touches the user's SDK folder or opens a socket.

use std::{
    collections::{HashMap, VecDeque},
    io::{Cursor, Read, Write},
    path::Path,
    sync::{Arc, Condvar, Mutex, mpsc},
    time::Duration,
};

use catalog::{
    Artifact, Catalog, CatalogError, FetchError, Installs, ProviderEntry, Response, Transport,
};
use led_core::ipc::Request;
use sha2::{Digest, Sha256};

use super::{
    backend::{Backend, Catalogs},
    job::{Failure, FinalOp},
    library::Library,
    machine::{Action, Flow, Machine, Opened, Step},
    view::{self, Phase, Status},
    work::{Env, Msg},
};

const OS: &str = std::env::consts::OS;
const ARCH: &str = std::env::consts::ARCH;
const DLL: &[u8] = b"pretend vendor library";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn zip_of(dll: &[u8]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("vendor.dll", opts).unwrap();
    w.write_all(dll).unwrap();
    w.start_file("padding.bin", opts).unwrap();
    w.write_all(&[7u8; 9000]).unwrap();
    w.finish().unwrap().into_inner()
}

/// A catalog with one SDK at `version`, and the archive its artifact points at.
fn catalog_at(version: &str) -> (Catalog, Vec<u8>) {
    let zip = zip_of(&[DLL, version.as_bytes()].concat());
    let dll = [DLL, version.as_bytes()].concat();
    let artifact = Artifact {
        os: OS.into(),
        arch: ARCH.into(),
        version: version.into(),
        kind: "download".into(),
        url: format!("https://dl.example.test/vendor-{version}.zip"),
        sha256: sha(&zip),
        size: zip.len() as u64,
        entry: "vendor.dll".into(),
        entry_sha256: sha(&dll),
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
        usb: vec![],
        requires: None,
        artifacts: vec![artifact],
    };
    (
        Catalog {
            schema: catalog::SCHEMA,
            serial: 1,
            providers: vec![provider],
        },
        zip,
    )
}

/// What the fake catalog server answers.
enum Fresh {
    Down,
    Serves(Catalog),
    Unsigned,
    /// A catalog of a newer schema than this build reads.
    OtherSchema,
    /// Reads [`SLOW_CATALOG`] through the transport it is given, then serves the current list.
    Reads,
}

/// A route of [`FakeNet`] big enough for several chunks.
const SLOW_CATALOG: &str = "https://catalog.example.test/catalog.json";

struct FakeCatalogs {
    current: Catalog,
    fresh: Mutex<Fresh>,
}

impl Catalogs for FakeCatalogs {
    fn current(&self) -> Catalog {
        self.current.clone()
    }

    fn refresh(&self, transport: &dyn Transport) -> Result<Catalog, CatalogError> {
        match &*self.fresh.lock().unwrap() {
            Fresh::Down => Err(FetchError::Network("offline".into()).into()),
            Fresh::Serves(c) => Ok(c.clone()),
            Fresh::Unsigned => Err(CatalogError::BadSignature("wrong key".into())),
            Fresh::OtherSchema => Err(CatalogError::UnknownSchema(catalog::SCHEMA + 1)),
            Fresh::Reads => {
                std::io::copy(&mut transport.get(SLOW_CATALOG)?.body, &mut std::io::sink())
                    .map_err(FetchError::Io)?;
                Ok(self.current.clone())
            }
        }
    }
}

type ChunkHook = Arc<dyn Fn(usize) + Send + Sync>;

/// Serves archives from memory, in 1 KB chunks; `on_chunk(n)` runs before chunk `n` is handed out.
#[derive(Default)]
struct FakeNet {
    routes: Mutex<HashMap<String, Vec<u8>>>,
    on_chunk: Mutex<Option<ChunkHook>>,
}

struct Chunks {
    data: Cursor<Vec<u8>>,
    n: usize,
    hook: Option<ChunkHook>,
}

impl Read for Chunks {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.n += 1;
        if let Some(hook) = &self.hook {
            hook(self.n);
        }
        let end = buf.len().min(1024);
        self.data.read(&mut buf[..end])
    }
}

impl Transport for FakeNet {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        let body = self
            .routes
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .ok_or_else(|| FetchError::Network(format!("no route to {url}")))?;
        Ok(Response {
            content_length: Some(body.len() as u64),
            body: Box::new(Chunks {
                data: Cursor::new(body),
                n: 0,
                hook: self.on_chunk.lock().unwrap().clone(),
            }),
        })
    }
}

/// The machine, a library, an env that runs jobs on the spot, and a daemon that answers as scripted.
struct Rig {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    net: Arc<FakeNet>,
    catalogs: Arc<FakeCatalogs>,
    env: Env,
    inbox: Arc<Mutex<VecDeque<Msg>>>,
    /// Rung when a worker posts: the threaded tests wait on it instead of sleeping.
    arrived: Arc<Condvar>,
    machine: Machine,
    library: Library,
    /// What the daemon is asked, in order.
    asked: Vec<(Step, Request)>,
    /// Reply of the daemon to a step; `Ok` unless set.
    refuse: HashMap<Step, String>,
    snacks: Vec<String>,
    progress_seen: Vec<(u64, u64)>,
}

impl Rig {
    /// `installed`: versions already on disk (through a real install); `listed`: the version the catalog offers.
    fn new(installed: Option<&str>, listed: &str) -> Self {
        Self::with_spawn(installed, listed, Box::new(|work| work()))
    }

    /// [`Rig::new`] with the way jobs are started: on the spot (`new`) or on real threads.
    fn with_spawn(installed: Option<&str>, listed: &str, spawn: super::work::Spawn) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("providers");
        let net = Arc::new(FakeNet::default());
        let (catalog, zip) = catalog_at(listed);
        net.routes
            .lock()
            .unwrap()
            .insert(catalog.providers[0].artifacts[0].url.clone(), zip);
        let catalogs = Arc::new(FakeCatalogs {
            current: catalog,
            fresh: Mutex::new(Fresh::Down),
        });
        let backend = Backend {
            installs: Installs::new(&root),
            catalogs: catalogs.clone(),
            transport: net.clone(),
            stamp_dir: dir.path().join("catalog"),
        };
        let inbox: Arc<Mutex<VecDeque<Msg>>> = Arc::default();
        let arrived: Arc<Condvar> = Arc::default();
        let (queue, bell) = (inbox.clone(), arrived.clone());
        let env = Env::new(
            backend,
            Arc::new(move |msg| {
                queue.lock().unwrap().push_back(msg);
                bell.notify_all();
            }),
            spawn,
            Box::new(|| 1_000),
        );
        if let Some(version) = installed {
            let (old, zip) = catalog_at(version);
            let artifact = &old.providers[0].artifacts[0];
            net.routes.lock().unwrap().insert(artifact.url.clone(), zip);
            env.backend
                .installs
                .install(&*net, &old.providers[0], artifact, &mut |_, _| {})
                .unwrap();
        }
        let library = Library::read(&env.backend);
        Self {
            _dir: dir,
            root,
            net,
            catalogs,
            env,
            inbox,
            arrived,
            machine: Machine::default(),
            library,
            asked: Vec::new(),
            refuse: HashMap::new(),
            snacks: Vec::new(),
            progress_seen: Vec::new(),
        }
    }

    fn open(&mut self) -> Opened {
        self.machine
            .open_install(&self.library, "vendor-rgb")
            .unwrap()
    }

    fn run(&mut self, actions: Vec<Action>) {
        let mut todo: VecDeque<Action> = actions.into();
        loop {
            while let Some(action) = todo.pop_front() {
                match action {
                    Action::Download {
                        job,
                        wanted,
                        cancel,
                    } => self.env.download(job, wanted, cancel),
                    Action::Finalize { job, provider, op } => self.env.finalize(job, provider, op),
                    Action::Daemon { job, step, request } => {
                        self.asked.push((step, request));
                        let result = match self.refuse.get(&step) {
                            Some(why) => Err(why.clone()),
                            None => Ok(()),
                        };
                        todo.extend(self.machine.daemon_replied(job, step, result));
                    }
                    Action::Snack(text) => self.snacks.push(text),
                }
            }
            let Some(msg) = self.inbox.lock().unwrap().pop_front() else {
                break;
            };
            todo.extend(self.deliver(msg));
        }
        self.library.reread(&self.env.backend);
    }

    /// A worker's report goes to the machine, as the controller does it.
    fn deliver(&mut self, msg: Msg) -> Vec<Action> {
        match msg {
            Msg::Progress { job, done, total } => {
                self.progress_seen.push((done, total));
                self.machine.progress(job, done, total);
                Vec::new()
            }
            Msg::Downloaded {
                job,
                provider,
                result,
            } => self.machine.downloaded(job, &provider, result),
            Msg::Finalized { job, result } => self.machine.finalized(job, result),
            Msg::Checked { .. } => unreachable!("no update check in these tests"),
        }
    }

    /// The next result of a job on a real thread. Waits on the worker's post, up to a limit that only a hang reaches.
    fn next_result(&mut self) -> Vec<Action> {
        loop {
            let guard = self.inbox.lock().unwrap();
            let (mut guard, timeout) = self
                .arrived
                .wait_timeout_while(guard, Duration::from_secs(60), |queue| queue.is_empty())
                .unwrap();
            assert!(!timeout.timed_out(), "no worker reported within 60 s");
            let msg = guard.pop_front().unwrap();
            drop(guard);
            let result = matches!(msg, Msg::Downloaded { .. } | Msg::Finalized { .. });
            let actions = self.deliver(msg);
            if result {
                return actions;
            }
        }
    }

    /// The primary button, and everything that follows until the flow waits for the user again.
    fn confirm(&mut self) {
        let actions = self.machine.confirm();
        self.run(actions);
    }

    fn installed(&self) -> Option<String> {
        self.library.installed.get("vendor-rgb").cloned()
    }

    fn versions_on_disk(&self) -> Vec<String> {
        names(&self.root.join("vendor-rgb"))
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

fn failed_message(rig: &Rig) -> String {
    match rig.machine.flow() {
        Flow::Failed { message, .. } => message.clone(),
        other => panic!("expected a failure, the flow is {other:?}"),
    }
}

fn reload() -> Request {
    Request::ReloadProvider {
        id: "vendor-rgb".into(),
    }
}

#[test]
fn a_first_install_downloads_loads_and_finishes() {
    let mut rig = Rig::new(None, "1.0.0");
    assert_eq!(rig.open(), Opened::Consent);
    let Flow::Consent { offer, from, .. } = rig.machine.flow() else {
        panic!("not asking")
    };
    assert_eq!((offer.version.as_str(), from.as_deref()), ("1.0.0", None));

    rig.confirm();

    assert!(rig.machine.is_idle());
    assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
    assert_eq!(rig.asked, vec![(Step::Load, reload())]);
    assert_eq!(rig.snacks, ["Vendor RGB SDK 1.0.0 installed"]);
    let (last_done, last_total) = *rig.progress_seen.last().expect("progress was reported");
    assert_eq!(last_done, last_total, "the bar ends full");
    assert!(
        rig.progress_seen.windows(2).all(|w| w[0].0 <= w[1].0),
        "progress only grows"
    );
    assert!(
        rig.progress_seen.len() > 3,
        "a 9 KB archive in 1 KB chunks reports several times"
    );
}

#[test]
fn the_flow_moves_through_every_state_in_order() {
    let mut rig = Rig::new(None, "1.0.0");
    rig.open();
    let actions = rig.machine.confirm();
    assert!(matches!(
        rig.machine.flow(),
        Flow::Downloading { done: 0, .. }
    ));
    let [
        Action::Download {
            job,
            wanted,
            cancel,
        },
    ] = &actions[..]
    else {
        panic!("one download expected: {actions:?}")
    };
    let job = *job;
    rig.env.download(job, wanted.clone(), cancel.clone());
    // Drain the progress, then the result by hand to see the state between.
    let mut msgs: Vec<Msg> = rig.inbox.lock().unwrap().drain(..).collect();
    let Some(Msg::Downloaded {
        provider, result, ..
    }) = msgs.pop()
    else {
        panic!("the last message is the result")
    };
    for m in msgs {
        let Msg::Progress { job, done, total } = m else {
            panic!("only progress before the result")
        };
        rig.machine.progress(job, done, total);
    }
    assert!(matches!(
        rig.machine.flow(),
        Flow::Downloading { done, total, .. } if done == total
    ));
    let actions = rig.machine.downloaded(job, &provider, result);
    assert!(matches!(rig.machine.flow(), Flow::Loading { .. }));
    assert!(matches!(
        &actions[..],
        [Action::Daemon {
            step: Step::Load,
            ..
        }]
    ));
    let Action::Daemon { job, step, .. } = actions[0].clone() else {
        unreachable!()
    };
    let actions = rig.machine.daemon_replied(job, step, Ok(()));
    assert!(matches!(rig.machine.flow(), Flow::Finishing { .. }));
    assert!(matches!(
        &actions[..],
        [Action::Finalize {
            op: FinalOp::Commit,
            ..
        }]
    ));
}

#[test]
fn an_update_installs_beside_the_old_version_and_deletes_it_after_the_load() {
    let mut rig = Rig::new(Some("1.0.0"), "1.1.0");
    assert_eq!(rig.versions_on_disk(), ["1.0.0"]);
    assert_eq!(rig.open(), Opened::Consent);
    let Flow::Consent { from, .. } = rig.machine.flow() else {
        panic!()
    };
    assert_eq!(from.as_deref(), Some("1.0.0"));
    let d = view::dialog(&rig.machine, &rig.library, rig.env.backend.installs.dir());
    assert_eq!(
        (d.title.as_str(), d.primary.as_str()),
        ("Update the Vendor driver?", "Update")
    );

    // At the moment the daemon is asked to load, both versions are on disk.
    let actions = rig.machine.confirm();
    let [
        Action::Download {
            job,
            wanted,
            cancel,
        },
    ] = &actions[..]
    else {
        panic!()
    };
    rig.env.download(*job, wanted.clone(), cancel.clone());
    let mut msgs: Vec<Msg> = rig.inbox.lock().unwrap().drain(..).collect();
    let Some(Msg::Downloaded {
        provider, result, ..
    }) = msgs.pop()
    else {
        panic!()
    };
    let actions = rig.machine.downloaded(*job, &provider, result);
    assert!(matches!(
        &actions[..],
        [Action::Daemon {
            step: Step::Load,
            ..
        }]
    ));
    assert_eq!(rig.versions_on_disk(), ["1.0.0", "1.1.0"]);

    let Action::Daemon { job, step, .. } = actions[0].clone() else {
        unreachable!()
    };
    let actions = rig.machine.daemon_replied(job, step, Ok(()));
    rig.run(actions);

    assert_eq!(rig.versions_on_disk(), ["1.1.0"]);
    assert_eq!(rig.installed().as_deref(), Some("1.1.0"));
    assert_eq!(rig.snacks, ["Vendor RGB SDK updated to 1.1.0"]);
    assert!(rig.machine.is_idle());
}

#[test]
fn a_load_failure_puts_an_update_back_and_reloads_the_old_version() {
    let mut rig = Rig::new(Some("1.0.0"), "1.1.0");
    rig.refuse.insert(Step::Load, "access denied".into());
    rig.open();
    rig.confirm();

    assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
    assert_eq!(rig.versions_on_disk(), ["1.0.0"], "the new version is gone");
    assert_eq!(
        rig.asked,
        vec![(Step::Load, reload()), (Step::Restore, reload())]
    );
    let message = failed_message(&rig);
    assert!(message.contains("access denied"), "{message}");
    assert!(message.contains("put back as it was"), "{message}");
    assert_eq!(rig.machine.error_of("vendor-rgb"), Some(message.as_str()));
    rig.machine.cancel();
    // The old version works: its row does not look broken.
    let row = view::rows(&rig.library, &rig.machine).remove(0);
    assert_eq!(row.status, Status::Update);
    assert_eq!(row.line, "Update failed, you have 1.0.0");
    assert!(row.can_update && row.can_remove);
}

#[test]
fn an_update_that_the_catalog_changed_asks_for_update_again() {
    let mut rig = Rig::new(Some("1.0.0"), "1.1.0");
    let (newer, zip) = catalog_at("1.1.1");
    rig.net
        .routes
        .lock()
        .unwrap()
        .insert(newer.providers[0].artifacts[0].url.clone(), zip);
    *rig.catalogs.fresh.lock().unwrap() = Fresh::Serves(newer);
    rig.open();
    rig.confirm();
    let Flow::Consent { note, .. } = rig.machine.flow() else {
        panic!("back at the consent: {:?}", rig.machine.flow())
    };
    assert!(note.as_deref().unwrap().ends_with("then choose Update."));
}

#[test]
fn a_load_failure_of_a_first_install_deletes_it_so_retry_starts_clean() {
    let mut rig = Rig::new(None, "1.0.0");
    rig.refuse.insert(Step::Load, "blocked".into());
    rig.open();
    rig.confirm();

    assert_eq!(rig.installed(), None);
    assert!(rig.versions_on_disk().is_empty());
    assert_eq!(
        rig.asked,
        vec![(Step::Load, reload())],
        "nothing to restore"
    );
    assert!(matches!(rig.machine.flow(), Flow::Failed { .. }));

    // Retry works once the daemon is happy.
    rig.refuse.clear();
    rig.confirm();
    assert!(rig.machine.is_idle());
    assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
    assert_eq!(
        rig.machine.error_of("vendor-rgb"),
        None,
        "a new job clears the error"
    );
}

#[test]
fn cancel_while_downloading_stops_the_download_and_cleans_up() {
    let mut rig = Rig::new(None, "1.0.0");
    rig.open();
    let actions = rig.machine.confirm();
    let [
        Action::Download {
            job,
            wanted,
            cancel,
        },
    ] = &actions[..]
    else {
        panic!()
    };
    // The user presses Cancel while the third chunk is coming.
    let flag = cancel.clone();
    *rig.net.on_chunk.lock().unwrap() = Some(Arc::new(move |n| {
        if n == 3 {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }));
    rig.env.download(*job, wanted.clone(), cancel.clone());
    let mut msgs: Vec<Msg> = rig.inbox.lock().unwrap().drain(..).collect();
    let Some(Msg::Downloaded {
        provider, result, ..
    }) = msgs.pop()
    else {
        panic!()
    };
    assert_eq!(result.as_ref().err(), Some(&Failure::Cancelled));
    assert!(
        msgs.len() < 5,
        "the download stopped early: {} reports",
        msgs.len()
    );
    rig.machine.downloaded(*job, &provider, result);
    assert!(rig.machine.is_idle());
    assert_eq!(rig.installed(), None);
    // The scratch folder inside the providers dir is gone too.
    let left = names(&rig.root);
    assert!(left.iter().all(|n| !n.starts_with(".tmp")), "{left:?}");
}

#[test]
fn the_cancel_button_ends_the_flow_at_once_and_undoes_a_late_install() {
    let mut rig = Rig::new(None, "1.0.0");
    rig.open();
    let actions = rig.machine.confirm();
    let [
        Action::Download {
            job,
            wanted,
            cancel,
        },
    ] = &actions[..]
    else {
        panic!()
    };
    rig.machine.cancel();
    assert!(rig.machine.is_idle());
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));

    // The worker had already finished the install when it saw the flag: the result arrives late.
    let flag_never_seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
    rig.env.download(*job, wanted.clone(), flag_never_seen);
    let mut msgs: Vec<Msg> = rig.inbox.lock().unwrap().drain(..).collect();
    let Some(Msg::Downloaded {
        provider, result, ..
    }) = msgs.pop()
    else {
        panic!()
    };
    assert!(result.is_ok());
    assert_eq!(Library::read(&rig.env.backend).installed.len(), 1);
    let actions = rig.machine.downloaded(*job, &provider, result);
    assert!(matches!(
        &actions[..],
        [Action::Finalize {
            op: FinalOp::Undo {
                had_previous: false
            },
            ..
        }]
    ));
    rig.run(actions);
    assert!(rig.machine.is_idle(), "still idle");
    assert_eq!(rig.installed(), None, "the stray install is deleted");
    // And a progress report of the dead job changes nothing.
    rig.machine.progress(*job, 5, 10);
    assert!(rig.machine.is_idle());
}

#[test]
fn a_cancelled_download_still_running_blocks_a_new_job_until_it_has_reported() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let mut rig = Rig::with_spawn(
        None,
        "1.0.0",
        Box::new(|work| {
            std::thread::spawn(work);
        }),
    );
    // The first download parks at its second chunk until the test lets it go; later ones run through.
    let (reached_tx, reached_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let (reached_tx, release_rx) = (Mutex::new(reached_tx), Mutex::new(release_rx));
    let parked = AtomicBool::new(false);
    *rig.net.on_chunk.lock().unwrap() = Some(Arc::new(move |n| {
        if n == 2 && !parked.swap(true, Ordering::SeqCst) {
            reached_tx.lock().unwrap().send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
        }
    }));

    rig.open();
    let actions = rig.machine.confirm();
    let [
        Action::Download {
            job: first, wanted, ..
        },
    ] = &actions[..]
    else {
        panic!()
    };
    // The worker never sees the cancel flag, as when the cancel comes after its last chunk: it ends with an install.
    rig.env
        .download(*first, wanted.clone(), Arc::new(AtomicBool::new(false)));
    reached_rx
        .recv_timeout(Duration::from_secs(60))
        .expect("the download started");

    rig.machine.cancel();
    assert!(rig.machine.is_idle());
    assert_eq!(rig.open(), Opened::Stopping, "its files are not safe yet");
    assert!(!rig.machine.open_remove(&rig.library, "vendor-rgb"));
    assert!(rig.machine.confirm().is_empty());

    release_tx.send(()).unwrap();
    // The late install is undone, and that is a job of this provider too.
    let actions = rig.next_result();
    let [Action::Finalize { job, provider, op }] = actions.as_slice() else {
        panic!("{actions:?}")
    };
    assert_eq!(
        *op,
        FinalOp::Undo {
            had_previous: false
        }
    );
    assert_eq!(rig.open(), Opened::Stopping);
    rig.env.finalize(*job, provider.clone(), op.clone());
    assert!(rig.next_result().is_empty());
    rig.library.reread(&rig.env.backend);
    assert_eq!(rig.installed(), None);

    // Now the second job has the folder to itself and its install survives.
    assert_eq!(rig.open(), Opened::Consent);
    let actions = rig.machine.confirm();
    let [
        Action::Download {
            job: second,
            wanted,
            cancel,
        },
    ] = &actions[..]
    else {
        panic!()
    };
    rig.env.download(*second, wanted.clone(), cancel.clone());
    let actions = rig.next_result();
    let [Action::Daemon { job, step, .. }] = &actions[..] else {
        panic!("{actions:?}")
    };
    let actions = rig.machine.daemon_replied(*job, *step, Ok(()));
    let [Action::Finalize { job, provider, op }] = actions.as_slice() else {
        panic!("{actions:?}")
    };
    rig.env.finalize(*job, provider.clone(), op.clone());
    let actions = rig.next_result();
    assert!(matches!(&actions[..], [Action::Snack(_)]));
    rig.library.reread(&rig.env.backend);
    assert!(rig.machine.is_idle());
    assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
    assert_eq!(rig.versions_on_disk(), ["1.0.0"]);
    assert!(!rig.machine.stopping("vendor-rgb"));
}

#[test]
fn offline_the_download_shows_the_network_error_and_retry_works_once_back() {
    let mut rig = Rig::new(None, "1.0.0");
    let url = rig.library.catalog.providers[0].artifacts[0].url.clone();
    let zip = rig.net.routes.lock().unwrap().remove(&url).unwrap();
    rig.open();
    rig.confirm();

    assert_eq!(
        failed_message(&rig),
        "Couldn't reach dl.example.test. Check your internet connection and try again."
    );
    let d = view::dialog(&rig.machine, &rig.library, Path::new("x"));
    assert_eq!(
        (d.phase, d.primary.as_str(), d.cancel_text.as_str()),
        (Phase::Failed, "Try again", "Close")
    );
    assert_eq!(rig.installed(), None);
    assert!(rig.asked.is_empty(), "the daemon was never asked");

    rig.net.routes.lock().unwrap().insert(url, zip);
    rig.confirm();
    assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
}

#[test]
fn a_damaged_download_installs_nothing_and_says_so() {
    let mut rig = Rig::new(None, "1.0.0");
    let url = rig.library.catalog.providers[0].artifacts[0].url.clone();
    rig.net.routes.lock().unwrap().get_mut(&url).unwrap()[100] ^= 0xFF;
    rig.open();
    rig.confirm();

    assert_eq!(
        failed_message(&rig),
        "The download was damaged or changed; nothing was installed."
    );
    assert_eq!(rig.installed(), None);
    assert!(rig.asked.is_empty());
}

#[test]
fn a_fresh_catalog_that_does_not_verify_or_parse_falls_back_to_the_trusted_list() {
    // The cache and the embedded copy are untouched by a refresh that fails (tested in the catalog crate), so the
    // list `current` returns is the one the install goes on with.
    for fresh in [Fresh::Unsigned, Fresh::OtherSchema] {
        let mut rig = Rig::new(None, "1.0.0");
        *rig.catalogs.fresh.lock().unwrap() = fresh;
        rig.open();
        rig.confirm();
        assert!(rig.machine.is_idle(), "{:?}", rig.machine.flow());
        assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
        assert!(!rig.progress_seen.is_empty(), "the archive was downloaded");
        assert_eq!(rig.snacks, ["Vendor RGB SDK 1.0.0 installed"]);
    }
}

#[test]
fn cancel_during_the_catalog_request_ends_the_job_before_any_download() {
    let mut rig = Rig::new(None, "1.0.0");
    *rig.catalogs.fresh.lock().unwrap() = Fresh::Reads;
    rig.net
        .routes
        .lock()
        .unwrap()
        .insert(SLOW_CATALOG.into(), vec![b'x'; 8 * 1024]);
    rig.open();
    let actions = rig.machine.confirm();
    let [
        Action::Download {
            job,
            wanted,
            cancel,
        },
    ] = &actions[..]
    else {
        panic!()
    };
    // Cancel is pressed while the third chunk of the catalog is coming.
    let flag = cancel.clone();
    *rig.net.on_chunk.lock().unwrap() = Some(Arc::new(move |n| {
        if n == 3 {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }));
    rig.env.download(*job, wanted.clone(), cancel.clone());
    let mut msgs: Vec<Msg> = rig.inbox.lock().unwrap().drain(..).collect();
    let Some(Msg::Downloaded { result, .. }) = msgs.pop() else {
        panic!()
    };
    assert_eq!(result.err(), Some(Failure::Cancelled));
    assert!(msgs.is_empty(), "no archive progress: {msgs:?}");
    assert_eq!(rig.installed(), None);
}

#[test]
fn a_fresh_catalog_that_lists_another_build_asks_again() {
    let mut rig = Rig::new(None, "1.0.0");
    let (newer, zip) = catalog_at("1.0.1");
    rig.net
        .routes
        .lock()
        .unwrap()
        .insert(newer.providers[0].artifacts[0].url.clone(), zip);
    *rig.catalogs.fresh.lock().unwrap() = Fresh::Serves(newer);
    rig.open();
    rig.confirm();

    let Flow::Consent { offer, note, .. } = rig.machine.flow() else {
        panic!("back at the consent: {:?}", rig.machine.flow())
    };
    assert_eq!(offer.version, "1.0.1");
    assert!(note.as_deref().unwrap().contains("changed"));
    assert_eq!(
        rig.installed(),
        None,
        "nothing was installed without consent"
    );

    // The user agrees to the new one.
    rig.confirm();
    assert_eq!(rig.installed().as_deref(), Some("1.0.1"));
}

#[test]
fn up_to_date_and_busy_do_not_open_a_dialog() {
    let mut rig = Rig::new(Some("1.0.0"), "1.0.0");
    assert_eq!(rig.open(), Opened::UpToDate);
    assert!(rig.machine.is_idle());
    let mut rig = Rig::new(None, "1.0.0");
    assert_eq!(rig.open(), Opened::Consent);
    assert_eq!(rig.open(), Opened::Busy, "a second request is dropped");
    assert!(rig.machine.open_install(&rig.library, "nope").is_err() || !rig.machine.is_idle());
}

#[test]
fn remove_unloads_deletes_and_asks_the_daemon_to_show_sdk_missing() {
    let mut rig = Rig::new(Some("1.0.0"), "1.0.0");
    assert!(rig.machine.open_remove(&rig.library, "vendor-rgb"));
    let d = view::dialog(&rig.machine, &rig.library, Path::new("x"));
    assert_eq!(
        (d.phase, d.primary.as_str()),
        (Phase::ConfirmRemove, "Remove")
    );
    rig.confirm();

    assert!(rig.machine.is_idle());
    assert_eq!(rig.installed(), None);
    assert!(rig.versions_on_disk().is_empty());
    assert_eq!(
        rig.asked,
        vec![
            (
                Step::Unload,
                Request::UnloadProvider {
                    id: "vendor-rgb".into()
                }
            ),
            (Step::Refresh, reload()),
        ]
    );
    assert_eq!(rig.snacks, ["Vendor RGB SDK removed"]);
}

#[test]
fn a_daemon_that_refuses_the_unload_leaves_the_sdk_in_place() {
    let mut rig = Rig::new(Some("1.0.0"), "1.0.0");
    rig.refuse.insert(Step::Unload, "busy".into());
    assert!(rig.machine.open_remove(&rig.library, "vendor-rgb"));
    rig.confirm();
    assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
    assert!(failed_message(&rig).contains("busy"));
    assert_eq!(
        rig.asked.len(),
        1,
        "no files were touched, nothing to reload"
    );
}

#[test]
fn a_remove_that_cannot_delete_reloads_the_sdk() {
    let mut rig = Rig::new(Some("1.0.0"), "1.0.0");
    assert!(rig.machine.open_remove(&rig.library, "vendor-rgb"));
    // Holding the library open the way a loaded DLL is held: the folder cannot be renamed on Windows. On other
    // systems a rename of an open file works, so the test only checks the Windows behavior.
    let held = std::fs::File::open(rig.root.join("vendor-rgb/1.0.0/vendor.dll")).unwrap();
    rig.confirm();
    drop(held);
    if cfg!(windows) {
        assert!(matches!(rig.machine.flow(), Flow::Failed { .. }));
        assert_eq!(rig.installed().as_deref(), Some("1.0.0"));
        assert_eq!(rig.asked.last().map(|a| a.0), Some(Step::Restore));
    }
}

#[test]
fn cancel_leaves_a_question_or_a_failure_but_not_a_job_that_has_files_in_place() {
    let mut rig = Rig::new(None, "1.0.0");
    rig.open();
    rig.machine.cancel();
    assert!(rig.machine.is_idle());

    // After the download, Cancel does nothing: the daemon and the disk must agree first.
    rig.open();
    let actions = rig.machine.confirm();
    let [
        Action::Download {
            job,
            wanted,
            cancel,
        },
    ] = &actions[..]
    else {
        panic!()
    };
    rig.env.download(*job, wanted.clone(), cancel.clone());
    let mut msgs: Vec<Msg> = rig.inbox.lock().unwrap().drain(..).collect();
    let Some(Msg::Downloaded {
        provider, result, ..
    }) = msgs.pop()
    else {
        panic!()
    };
    rig.machine.downloaded(*job, &provider, result);
    assert!(matches!(rig.machine.flow(), Flow::Loading { .. }));
    rig.machine.cancel();
    assert!(matches!(rig.machine.flow(), Flow::Loading { .. }));
    let d = view::dialog(&rig.machine, &rig.library, Path::new("x"));
    assert!(!d.can_cancel);
}

#[test]
fn the_sdk_list_shows_each_state() {
    let status = |rig: &Rig| {
        let rows = view::rows(&rig.library, &rig.machine);
        assert_eq!(rows.len(), 1);
        (
            rows[0].status,
            rows[0].line.clone(),
            rows[0].can_install,
            rows[0].can_update,
            rows[0].can_remove,
        )
    };
    // Not installed.
    let mut rig = Rig::new(None, "1.0.0");
    assert_eq!(
        status(&rig),
        (
            Status::NotInstalled,
            "Not installed".into(),
            true,
            false,
            false
        )
    );
    // Installing, with a percentage.
    rig.open();
    let actions = rig.machine.confirm();
    let [Action::Download { job, .. }] = &actions[..] else {
        panic!()
    };
    rig.machine.progress(*job, 50, 200);
    assert_eq!(
        status(&rig),
        (
            Status::Installing,
            "Installing, 25%".into(),
            false,
            false,
            false
        )
    );
    let dialog = view::dialog(&rig.machine, &rig.library, Path::new(""));
    assert_eq!(dialog.progress, 0.25);
    // Installed.
    let rig = Rig::new(Some("1.0.0"), "1.0.0");
    assert_eq!(
        status(&rig),
        (
            Status::Installed,
            "1.0.0, up to date".into(),
            false,
            false,
            true
        )
    );
    // Update available.
    let rig = Rig::new(Some("1.0.0"), "1.1.0");
    assert_eq!(
        status(&rig),
        (
            Status::Update,
            "1.1.0 is ready, you have 1.0.0".into(),
            false,
            true,
            true
        )
    );
    assert_eq!(rig.library.updates().len(), 1);
    // Error after a failed attempt.
    let mut rig = Rig::new(None, "1.0.0");
    rig.refuse.insert(Step::Load, "blocked".into());
    rig.open();
    rig.confirm();
    rig.machine.cancel();
    assert_eq!(status(&rig).0, Status::Error);
    assert!(
        rig.machine
            .error_of("vendor-rgb")
            .unwrap()
            .contains("blocked")
    );
}

#[test]
fn the_update_banner_names_one_sdk_and_goes_quiet_while_a_dialog_is_on() {
    let mut rig = Rig::new(Some("1.0.0"), "1.1.0");
    assert_eq!(
        view::update_banner(&rig.library, &rig.machine),
        "Vendor RGB SDK 1.1.0 is ready. You have 1.0.0."
    );
    rig.open();
    assert_eq!(view::update_banner(&rig.library, &rig.machine), "");
    rig.machine.cancel();
    let rig = Rig::new(Some("1.1.0"), "1.1.0");
    assert_eq!(view::update_banner(&rig.library, &rig.machine), "");
}

#[test]
fn an_older_catalog_is_no_update() {
    let rig = Rig::new(Some("1.2.0"), "1.1.0");
    assert!(rig.library.update_for("vendor-rgb").is_none());
    assert!(rig.library.updates().is_empty());
    let mut rig = rig;
    assert_eq!(rig.open(), Opened::UpToDate);
}

#[test]
fn the_consent_shows_what_the_user_decides_on() {
    let rig = {
        let mut rig = Rig::new(None, "1.0.0");
        rig.open();
        rig
    };
    let dir = Path::new(r"C:\sdk\providers");
    let d = view::dialog(&rig.machine, &rig.library, dir);
    assert_eq!(d.phase, Phase::Consent);
    assert_eq!(d.title, "Install the Vendor driver?");
    assert_eq!(d.primary, "Install");
    let fact = |label: &str| d.facts.iter().find(|f| f.label == label).unwrap().clone();
    assert_eq!(fact("Driver").value, "Vendor RGB SDK 1.0.0");
    assert!(
        fact("Download").value.ends_with("KB from dl.example.test"),
        "{}",
        fact("Download").value
    );
    assert_eq!(fact("Licence").value, "MIT");
    assert_eq!(fact("Licence").link_url, "https://example.test/license");
    assert_eq!(fact("Source code").link_url, "https://example.test/source");
    assert_eq!(
        fact("Goes to").value,
        Path::new(r"C:\sdk\providers")
            .join("vendor-rgb")
            .join("1.0.0")
            .display()
            .to_string()
    );
}

#[test]
fn sizes_read_like_a_file_manager() {
    assert_eq!(view::size_text(179_800), "176 KB");
    assert_eq!(view::size_text(10), "1 KB");
    assert_eq!(view::size_text(1_500_000), "1.4 MB");
}
