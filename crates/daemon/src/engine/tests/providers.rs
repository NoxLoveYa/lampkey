//! The vendor SDK install flow as the daemon sees it: `UnloadProvider`, `ReloadProvider`, the files `installed.json`
//! names, an install an earlier build made, and the tray's prompt for a keyboard whose SDK is missing.
//!
//! The fake factory loads like the real one when `from_install` is set: it takes the file from `installed.json`, checks
//! its SHA-256 and keeps it open, so a test can also see that an unloaded "library" no longer blocks its folder.

use std::path::{Path, PathBuf};

use led_core::Settings;
use platform::tray::TrayInstall;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::*;
use crate::engine::fake::catalog_with_fake_sdk;

const LIB_V1: &[u8] = b"fake vendor sdk 1.0.0";
const LIB_V2: &[u8] = b"fake vendor sdk 2.0.0";
/// The one placeholder the fake boards share: one per board type, under the id a ready board would report.
const PLACEHOLDER: &str = "fake-rgb:f00d:0100:usb";

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Writes `<providers>/fake-rgb/<version>/fake.dll`; returns its path in `installed.json` form and its real hash.
fn put(providers: &Path, version: &str, bytes: &[u8]) -> (String, String) {
    let path = format!("fake-rgb/{version}/fake.dll");
    let file = providers.join(&path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, bytes).unwrap();
    (path, sha(bytes))
}

/// Writes the files and an `installed.json` that lists `current`, claiming `claimed` as its hash when given.
fn install(
    providers: &Path,
    current: (&str, &[u8]),
    claimed: Option<String>,
    previous: Option<(&str, &[u8])>,
) {
    let (path, real) = put(providers, current.0, current.1);
    let mut entry = json!({
        "id": "fake-rgb",
        "version": current.0,
        "path": path,
        "sha256": claimed.unwrap_or(real),
    });
    if let Some((version, bytes)) = previous {
        let (path, sha256) = put(providers, version, bytes);
        entry["previous"] = json!({ "version": version, "path": path, "sha256": sha256 });
    }
    let state = json!({ "schema": 1, "providers": [entry] });
    fs::write(providers.join("installed.json"), state.to_string()).unwrap();
}

fn providers(r: &Rig) -> PathBuf {
    r.dir.path().join("providers")
}

/// An engine that loads the fake SDK from `<tmp>/providers`, which `setup` fills before the engine starts.
fn rig_with(catalog: catalog::Catalog, setup: impl FnOnce(&Path)) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let providers = dir.path().join("providers");
    fs::create_dir_all(&providers).unwrap();
    setup(&providers);
    let fake = Fake::new(vec![
        board("A", "ansi", LayoutStatus::Exact),
        board("B", "ansi", LayoutStatus::Exact),
    ]);
    start_over(fake, dir, catalog)
}

/// The engine of [`rig_with`] over boards and a folder that may have served one before.
fn start_over(fake: Fake, dir: tempfile::TempDir, catalog: catalog::Catalog) -> Rig {
    let providers = dir.path().join("providers");
    let cfg = dir.path().join("cfg");
    let host = Arc::new(RecordingHost::default());
    let (engine, factory) = spawn_engine_with(&fake, true, |config| {
        config.devices_file = Some(cfg.join("devices.json"));
        config.profiles_dir = Some(cfg.join("profiles"));
        config.settings_file = Some(cfg.join("settings.json"));
        config.providers_dir = Some(providers.clone());
        config.catalog = catalog;
        config.host = host.clone();
    });
    // Nothing is plugged in yet, so nothing has loaded: the flag is set before the first USB event.
    factory
        .from_install
        .store(true, std::sync::atomic::Ordering::SeqCst);
    Rig {
        engine,
        fake,
        factory,
        client: Client::new(),
        dir,
        host,
    }
}

/// Nothing installed; the catalog offers the fake SDK.
fn rig(setup: impl FnOnce(&Path)) -> Rig {
    rig_with(catalog_with_fake_sdk(&sha(LIB_V1)), setup)
}

/// Version 1 installed and loaded, board A plugged in.
fn installed_rig() -> Rig {
    let r = rig(|p| install(p, ("1.0.0", LIB_V1), None, None));
    r.plug("A");
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    r
}

fn unload(r: &Rig) -> Response {
    r.req(Request::UnloadProvider {
        id: "fake-rgb".into(),
    })
}

fn reload(r: &Rig) -> Response {
    r.req(Request::ReloadProvider {
        id: "fake-rgb".into(),
    })
}

fn provider_events(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, Event::ProviderChanged { .. }))
        .count()
}

fn last_tray(r: &Rig) -> platform::tray::TrayModel {
    r.host.tray.lock().unwrap().last().cloned().unwrap()
}

fn error_text(response: Response) -> String {
    match response {
        Response::Error(e) => e,
        other => panic!("expected an error, got {other:?}"),
    }
}

// --- UnloadProvider --------------------------------------------------------------------------------------------

#[test]
fn unload_releases_the_boards_drops_the_library_and_lists_them_as_sdk_missing() {
    let r = installed_rig();
    r.subscribe();
    r.events();
    let released = r.fake.state().released;
    assert_eq!(r.fake.state().dropped, 0);
    // A loaded library keeps its folder: the uninstall of the app would fail here (the file cannot be deleted).
    #[cfg(windows)]
    assert!(
        catalog::Installs::new(providers(&r))
            .uninstall("fake-rgb")
            .is_err()
    );

    assert_eq!(unload(&r), Response::Ok);
    assert!(
        r.fake.state().released > released,
        "boards go back to their own lighting"
    );
    assert_eq!(r.fake.state().dropped, 1, "the library is unloaded");
    let list = r.devices();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].id.0, PLACEHOLDER);
    assert_eq!(list[0].status, DeviceStatus::SdkMissing);
    assert!(list[0].sdk_offer.is_some());
    let events = r.events();
    assert!(events.contains(&Event::DeviceRemoved(Rig::id("A"))));
    assert_eq!(provider_events(&events), 1);

    // The files are free now: this is what the app's uninstall does next.
    let installs = catalog::Installs::new(providers(&r));
    installs.uninstall("fake-rgb").unwrap();
    assert_eq!(installs.library("fake-rgb"), None);
}

#[test]
fn a_second_unload_does_nothing() {
    let r = installed_rig();
    assert_eq!(unload(&r), Response::Ok);
    r.subscribe();
    r.events();
    let released = r.fake.state().released;
    assert_eq!(unload(&r), Response::Ok);
    assert_eq!(r.fake.state().released, released);
    assert_eq!(r.fake.state().dropped, 1);
    assert_eq!(provider_events(&r.events()), 0);
}

#[test]
fn an_unknown_provider_id_is_an_error() {
    let r = installed_rig();
    for request in [
        Request::UnloadProvider { id: "nope".into() },
        Request::ReloadProvider { id: "nope".into() },
    ] {
        assert!(error_text(r.req(request)).contains("unknown provider"));
    }
}

#[test]
fn a_provider_that_never_loaded_can_be_unloaded() {
    let r = rig(|_| {});
    assert_eq!(unload(&r), Response::Ok);
    assert_eq!(r.fake.state().dropped, 0);
}

// --- ReloadProvider --------------------------------------------------------------------------------------------

#[test]
fn reload_after_an_install_brings_the_board_back_with_the_profile() {
    let r = rig(|_| {});
    r.plug("A");
    let list = r.devices();
    assert_eq!(list[0].status, DeviceStatus::SdkMissing);
    assert_eq!(list[0].id.0, PLACEHOLDER);

    // The GUI installs the files, then asks for the load.
    install(&providers(&r), ("1.0.0", LIB_V1), None, None);
    r.subscribe();
    r.events();
    assert_eq!(reload(&r), Response::Ok);
    let list = r.devices();
    assert_eq!(list.len(), 1, "the placeholder is gone: {list:?}");
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
    let events = r.events();
    assert_eq!(provider_events(&events), 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::DeviceChanged(d) if d.id == Rig::id("A")))
    );
}

#[test]
fn reload_of_a_loaded_provider_unloads_the_old_library_first() {
    let r = installed_rig();
    // (No `previous`: its file is the one the first load still holds.)
    install(&providers(&r), ("2.0.0", LIB_V2), None, None);
    assert_eq!(reload(&r), Response::Ok);
    assert_eq!(r.fake.state().dropped, 1, "the first load went away");
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn a_bad_hash_fails_the_reload_and_rollback_brings_the_old_version_back() {
    let r = installed_rig();
    assert_eq!(unload(&r), Response::Ok);
    // The new version's entry names a hash its file does not have.
    install(
        &providers(&r),
        ("2.0.0", LIB_V2),
        Some(sha(b"something else")),
        Some(("1.0.0", LIB_V1)),
    );
    let message = error_text(reload(&r));
    assert!(message.contains("SHA-256"), "{message}");
    let list = r.devices();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].status, DeviceStatus::SdkMissing);
    assert_eq!(r.fake.state().dropped, 1, "nothing of the bad file loaded");

    catalog::Installs::new(providers(&r))
        .rollback("fake-rgb")
        .unwrap();
    assert_eq!(reload(&r), Response::Ok);
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
    assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
}

#[test]
fn reload_with_nothing_installed_says_so_and_changes_nothing() {
    let r = rig(|_| {});
    r.plug("A");
    let message = error_text(reload(&r));
    assert!(message.contains("not installed"), "{message}");
    assert_eq!(r.devices()[0].status, DeviceStatus::SdkMissing);
}

// --- requests while the library is out ---------------------------------------------------------------------------

#[test]
fn nobody_else_touches_a_provider_that_is_being_updated() {
    let r = installed_rig();
    assert_eq!(unload(&r), Response::Ok);
    let other = Client::new();
    for request in [
        Request::UnloadProvider {
            id: "fake-rgb".into(),
        },
        Request::ReloadProvider {
            id: "fake-rgb".into(),
        },
    ] {
        let message = error_text(r.engine.request(&other, request));
        assert!(message.contains("being updated"), "{message}");
    }
    let message = error_text(r.req(Request::GetFrame {
        device: DeviceId(PLACEHOLDER.into()),
    }));
    assert!(message.contains("being updated"), "{message}");

    // A USB event does not load the library under the update.
    r.unplug("A");
    r.plug("A");
    assert_eq!(r.devices()[0].status, DeviceStatus::SdkMissing);
    assert_eq!(r.fake.state().dropped, 1);
    assert_eq!(reload(&r), Response::Ok, "the window that unloaded it may");
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
}

#[test]
fn a_provider_loads_again_when_the_window_that_unloaded_it_closes() {
    let r = installed_rig();
    assert_eq!(unload(&r), Response::Ok);
    assert_eq!(r.devices()[0].status, DeviceStatus::SdkMissing);
    r.engine.client_gone(r.client.id);
    assert_eq!(r.device("A").status, DeviceStatus::Ready);
}

// --- a brand without a vendor library ----------------------------------------------------------------------------

#[test]
fn a_brand_without_a_vendor_library_works_with_nothing_installed() {
    let without_library = |r: &Rig| {
        r.factory
            .no_library
            .store(true, std::sync::atomic::Ordering::SeqCst);
    };
    // Board A is lit anew, and nothing anywhere offers an install.
    let works = |r: &Rig| {
        let device = r.device("A");
        assert_eq!(device.status, DeviceStatus::Ready);
        assert_eq!(device.sdk_offer, None);
        assert_eq!(r.colors("A"), vec![DEFAULT_COLOR; 4]);
        assert!(r.host.notices.lock().unwrap().is_empty());
        assert!(last_tray(r).installs.is_empty());
        assert!(!providers(r).join("installed.json").exists());
        r.fake.state().writes.clear();
    };
    // Such a brand has no catalog entry.
    let r = rig_with(catalog::embedded().clone(), |_| {});
    without_library(&r);
    r.plug("A");
    works(&r);
    r.unplug("A");
    r.plug("A");
    works(&r);

    r.engine.shutdown();
    let r = start_over(r.fake, r.dir, catalog::embedded().clone());
    without_library(&r);
    r.engine.usb_snapshot(r.present().unwrap());
    works(&r);
}

// --- an install from before installed.json (adopted on the first resolve: tested in the catalog crate) ----------

#[test]
fn a_file_at_the_old_path_with_another_hash_is_not_adopted() {
    let r = rig(|p| {
        put(p, "1.0.0", b"not what the catalog lists");
    });
    r.plug("A");
    assert!(
        catalog::Installs::new(providers(&r))
            .read()
            .unwrap()
            .providers
            .is_empty()
    );
    assert_eq!(r.devices()[0].status, DeviceStatus::SdkMissing);
}

// --- the tray prompt -------------------------------------------------------------------------------------------

#[test]
fn a_board_without_its_sdk_gets_one_notice_and_a_tray_item() {
    let r = rig(|_| {});
    r.plug("A");
    let notices = r.host.notices.lock().unwrap().clone();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].provider, "fake-rgb");
    assert!(notices[0].title.contains("Fakery"));
    let tray = last_tray(&r);
    assert_eq!(
        tray.installs,
        [TrayInstall {
            provider: "fake-rgb".into(),
            label: "Install Fakery support\u{2026}".into(),
        }]
    );
    assert!(tray.dont_ask);
    assert_eq!(tray.status, "Fakery keyboard needs Fakery support");

    // Plugging it out and in again is the same board: no second notice, and the item is back.
    r.unplug("A");
    assert!(last_tray(&r).installs.is_empty());
    r.plug("A");
    assert_eq!(r.host.notices.lock().unwrap().len(), 1);
    assert_eq!(last_tray(&r).installs.len(), 1);
}

#[test]
fn dont_ask_again_silences_the_notice_but_the_menu_item_stays() {
    let r = rig(|_| {});
    let Response::Settings(settings) = r.req(Request::GetSettings) else {
        panic!("expected Settings")
    };
    let settings = Settings {
        dont_ask_sdk_install: true,
        ..settings
    };
    assert_eq!(r.req(Request::SetSettings(settings)), Response::Ok);
    r.plug("A");
    assert!(r.host.notices.lock().unwrap().is_empty());
    let tray = last_tray(&r);
    assert_eq!(tray.installs.len(), 1);
    assert!(!tray.dont_ask, "no \"Don't ask again\" once it is on");
}

#[test]
fn a_board_the_catalog_does_not_know_gets_no_prompt() {
    let r = rig_with(catalog::embedded().clone(), |_| {});
    r.plug("A");
    assert_eq!(r.devices()[0].status, DeviceStatus::SdkMissing);
    assert!(r.host.notices.lock().unwrap().is_empty());
    let tray = last_tray(&r);
    assert!(tray.installs.is_empty());
    assert!(!tray.dont_ask);
}

#[test]
fn an_installed_sdk_gets_no_prompt_and_neither_does_an_update() {
    let r = installed_rig();
    assert!(r.host.notices.lock().unwrap().is_empty());
    assert!(last_tray(&r).installs.is_empty());
    // While the app replaces the library the boards are SdkMissing, but the app is already on it.
    assert_eq!(unload(&r), Response::Ok);
    r.devices();
    assert!(r.host.notices.lock().unwrap().is_empty());
    assert!(last_tray(&r).installs.is_empty());
}

#[test]
fn the_tray_item_reaches_an_open_gui_as_an_event() {
    let r = rig(|_| {});
    assert!(!r.engine.open_install("fake-rgb"), "no GUI listens");
    r.subscribe();
    r.events();
    assert!(r.engine.open_install("fake-rgb"));
    assert_eq!(
        r.events(),
        [Event::OpenInstall {
            provider: "fake-rgb".into()
        }]
    );
}
