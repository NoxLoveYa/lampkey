//! The install flow against a real daemon on a real board, with no window: the GUI's own install job and the real
//! catalog, then `ReloadProvider` / `UnloadProvider` through the pipe. Slow, needs the internet and a board, so it
//! only runs on request. Drive it from a shell script that starts a daemon first:
//!
//! ```text
//! $env:LED_SETTER_SDK_DIR = '<empty temp dir>'; $env:LED_SETTER_INSTANCE = 'm3it'
//! led-setter.exe --tray                      # in the background, same two variables
//! $env:SDK_E2E = 'install'                   # install | offline | update | tamper | uninstall
//! cargo test -p gui --test sdk_e2e --release -- --ignored --nocapture
//! ```
//!
//! It acts on `LED_SETTER_SDK_DIR` and `LED_SETTER_INSTANCE`, so both must be set (it refuses to run against the
//! user's own SDK folder or daemon). Phases run in this order: `install`, `update`, `tamper`, `uninstall`;
//! `offline` runs on an empty folder with `HTTPS_PROXY=http://127.0.0.1:9` set.

use std::{
    fs,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use gui::sdk::{
    Backend,
    job::{self, Failure, FinalOp, Wanted},
};
use led_core::{
    device::{DeviceEntry, DeviceStatus},
    ipc::{Request, Response, handshake, read_frame, write_frame},
};
use platform::ipc;

const ID: &str = "wooting-rgb";

struct Daemon {
    pipe: ipc::IpcStream,
}

impl Daemon {
    fn connect() -> Self {
        let mut pipe = ipc::connect().expect("the daemon runs with the same LED_SETTER_INSTANCE");
        handshake(&mut pipe, led_core::APP_VERSION).expect("handshake");
        Self { pipe }
    }

    fn call(&mut self, request: Request) -> Response {
        write_frame(&mut self.pipe, &request).expect("write");
        loop {
            let reply: Response = read_frame(&mut self.pipe).expect("read");
            if !reply.is_event() {
                return reply;
            }
        }
    }

    fn devices(&mut self) -> Vec<DeviceEntry> {
        match self.call(Request::ListDevices) {
            Response::Devices(list) => list,
            other => panic!("ListDevices: {other:?}"),
        }
    }

    /// The first board whose entry satisfies `until`, polled for up to 20 s; also how long that took.
    fn wait(
        &mut self,
        what: &str,
        until: impl Fn(&DeviceEntry) -> bool,
    ) -> (DeviceEntry, Duration) {
        let started = Instant::now();
        loop {
            let list = self.devices();
            if let Some(found) = list.iter().find(|d| until(d)) {
                return (found.clone(), started.elapsed());
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "no board {what} within 20 s: {list:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn expect_ok(&mut self, request: Request) -> Duration {
        let started = Instant::now();
        match self.call(request) {
            Response::Ok => started.elapsed(),
            other => panic!("expected Ok, got {other:?}"),
        }
    }
}

fn ms(d: Duration) -> String {
    format!("{:.0} ms", d.as_secs_f64() * 1000.0)
}

fn backend() -> Backend {
    assert!(
        std::env::var_os("LED_SETTER_SDK_DIR").is_some()
            && std::env::var_os("LED_SETTER_INSTANCE").is_some(),
        "set LED_SETTER_SDK_DIR and LED_SETTER_INSTANCE: this test must never touch the user's own SDK or daemon"
    );
    Backend::native().expect("home folder")
}

fn install(
    backend: &Backend,
    offer: &led_core::device::SdkOffer,
) -> Result<catalog::Installation, Failure> {
    let started = Instant::now();
    let mut last = (0, 0);
    let result = job::install(
        backend,
        &Wanted::of(offer),
        &Arc::new(AtomicBool::new(false)),
        &mut |done, total| last = (done, total),
    );
    println!(
        "install job: {} ({} of {} bytes), {}",
        if result.is_ok() { "ok" } else { "failed" },
        last.0,
        last.1,
        ms(started.elapsed())
    );
    result
}

#[test]
#[ignore = "needs a running daemon with a board, and the internet; see the module docs"]
fn the_install_flow_on_a_real_board() {
    let backend = backend();
    let mut daemon = Daemon::connect();
    let phase = std::env::var("SDK_E2E").unwrap_or_default();
    let installs = &backend.installs;
    match phase.as_str() {
        "install" | "offline" => {
            let (board, took) = daemon.wait("with SdkMissing and an offer", |d| {
                d.status == DeviceStatus::SdkMissing && d.sdk_offer.is_some()
            });
            let offer = board.sdk_offer.clone().unwrap();
            println!("offer after {}: {board:?}", ms(took));
            match backend.catalogs.refresh(backend.transport.as_ref()) {
                Ok(catalog) => println!("fresh signed catalog: serial {}", catalog.serial),
                Err(e) => println!("fresh catalog failed, the embedded copy stands: {e}"),
            }
            let result = install(&backend, &offer);
            if phase == "offline" {
                let Err(failure) = result else {
                    panic!("the install worked with the network blocked")
                };
                println!("offline message: {}", failure.message());
                assert!(matches!(failure, Failure::Network { .. }), "{failure:?}");
                assert!(installs.read().unwrap().providers.is_empty());
                let (board, _) = daemon.wait("still SdkMissing", |d| {
                    d.status == DeviceStatus::SdkMissing && d.sdk_offer.is_some()
                });
                println!("board after the failed install: {:?}", board.status);
                return;
            }
            let installation = result.unwrap_or_else(|e| panic!("{}", e.message()));
            println!("installed at {}", installation.library.path.display());
            let load = daemon.expect_ok(Request::ReloadProvider { id: ID.into() });
            println!("ReloadProvider reply: {}", ms(load));
            let (board, took) = daemon.wait("Ready", |d| d.status == DeviceStatus::Ready);
            println!("board Ready {} after the reload reply: {board:?}", ms(took));
            job::finalize(&backend, ID, &FinalOp::Commit).unwrap();
        }
        "update" => {
            let current = installs.read().unwrap().providers[0].clone();
            let catalog = backend.catalogs.current();
            let provider = catalog.provider(ID).unwrap();
            let mut artifact = provider
                .artifact_for(
                    std::env::consts::OS,
                    std::env::consts::ARCH,
                    led_core::APP_VERSION,
                )
                .unwrap()
                .clone();
            artifact.version = "99.0.0".into();
            let started = Instant::now();
            let installation = installs
                .install(
                    backend.transport.as_ref(),
                    provider,
                    &artifact,
                    &mut |_, _| {},
                )
                .expect("the update installs beside the old version");
            println!("update download+install: {}", ms(started.elapsed()));
            assert_eq!(
                installation.replaced.as_deref(),
                Some(current.version.as_str())
            );
            let old_dir = installs.dir().join(ID).join(&current.version);
            assert!(
                old_dir.is_dir(),
                "the old version stays until it is committed"
            );
            let load = daemon.expect_ok(Request::ReloadProvider { id: ID.into() });
            let (board, took) = daemon.wait("Ready on the new version", |d| {
                d.status == DeviceStatus::Ready
            });
            println!("reload {} + Ready {}: {board:?}", ms(load), ms(took));
            job::finalize(&backend, ID, &FinalOp::Commit).unwrap();
            assert!(!old_dir.exists(), "commit deleted {}", old_dir.display());
            let now = installs.read().unwrap().providers[0].clone();
            assert_eq!(now.version, "99.0.0");
            assert!(now.previous.is_none());
            println!(
                "update ok: {} -> {}, old folder deleted",
                current.version, now.version
            );
        }
        "tamper" => {
            // A loaded DLL cannot be written to, so unload first, as an attacker with the file would.
            daemon.expect_ok(Request::UnloadProvider { id: ID.into() });
            let path = installs.library(ID).expect("installed").path;
            let mut bytes = fs::read(&path).unwrap();
            let at = bytes.len() / 2;
            bytes[at] ^= 0x01;
            fs::write(&path, &bytes).unwrap();
            let reply = daemon.call(Request::ReloadProvider { id: ID.into() });
            println!("reload of a tampered DLL: {reply:?}");
            assert!(matches!(reply, Response::Error(_)), "{reply:?}");
            let (board, _) = daemon.wait("SdkMissing after the refusal", |d| {
                d.status == DeviceStatus::SdkMissing
            });
            println!("board: {:?}, daemon still answers", board.status);
            // Put the byte back: the same file loads again.
            bytes[at] ^= 0x01;
            fs::write(&path, &bytes).unwrap();
            daemon.expect_ok(Request::ReloadProvider { id: ID.into() });
            daemon.wait("Ready again", |d| d.status == DeviceStatus::Ready);
            println!("restored file loads again, board Ready");
        }
        "uninstall" => {
            let dir = installs.dir().join(ID);
            // Control: a loaded DLL cannot be deleted. (Renaming its folder does work on current Windows, so the
            // rename in `Installs::uninstall` does not prove the unload; deleting the files does.)
            let dll = installs.library(ID).expect("installed").path;
            let while_loaded = fs::remove_file(&dll);
            println!("delete of the DLL while loaded: {while_loaded:?}");
            assert!(
                while_loaded.is_err(),
                "the DLL is not held, so this proves nothing"
            );
            let unload = daemon.expect_ok(Request::UnloadProvider { id: ID.into() });
            println!("UnloadProvider reply: {}", ms(unload));
            job::finalize(&backend, ID, &FinalOp::Uninstall)
                .unwrap_or_else(|e| panic!("{}", e.message()));
            assert!(!dir.exists());
            assert!(installs.read().unwrap().providers.is_empty());
            let (board, took) = daemon.wait("SdkMissing with an offer", |d| {
                d.status == DeviceStatus::SdkMissing && d.sdk_offer.is_some()
            });
            println!(
                "uninstalled: files and entry gone, board {:?} after {}",
                board.status,
                ms(took)
            );
        }
        other => {
            panic!("SDK_E2E must be install, offline, update, tamper or uninstall, not {other:?}")
        }
    }
}
