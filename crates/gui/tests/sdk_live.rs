//! The real Wooting SDK from the network, through the GUI's install job, into a temp folder. Slow and needs the
//! internet, so it only runs on request:
//!
//! `cargo test -p gui --test sdk_live -- --ignored --nocapture`
//!
//! It never touches the user's `providers` folder and never starts a daemon or a window.

use std::sync::{Arc, atomic::AtomicBool};

use catalog::{Http, Installs, Transport};
use gui::sdk::{
    Backend,
    backend::Signed,
    job::{self, FinalOp, Wanted},
};

#[test]
#[ignore = "downloads the real Wooting SDK (internet)"]
fn the_real_wooting_artifact_downloads_verifies_and_installs_into_a_temp_folder() {
    let dir = tempfile::tempdir().unwrap();
    let transport: Arc<dyn Transport + Send + Sync> = Arc::new(Http::new());
    let backend = Backend {
        installs: Installs::new(dir.path().join("providers")),
        catalogs: Arc::new(Signed {
            transport: transport.clone(),
            dir: dir.path().join("catalog"),
        }),
        transport,
        stamp_dir: dir.path().join("catalog"),
    };
    // What the consent dialog would have shown: the catalog the app ships with.
    let offer = catalog::offer(catalog::embedded(), "wooting-rgb")
        .expect("the embedded catalog lists a Wooting build for this computer");
    let mut last = (0, 0);
    let installation = job::install(
        &backend,
        &Wanted::of(&offer),
        &Arc::new(AtomicBool::new(false)),
        &mut |done, total| last = (done, total),
    )
    .unwrap_or_else(|e| panic!("{}", e.message()));

    let library = &installation.library.path;
    assert!(library.is_file(), "{library:?}");
    assert!(
        library.starts_with(dir.path()),
        "the files went into the temp folder"
    );
    assert!(
        last.0 > 0 && last.0 == last.1,
        "progress ended full: {last:?}"
    );
    let installed = backend.installs.read().unwrap();
    let entry = installed
        .providers
        .iter()
        .find(|p| p.id == "wooting-rgb")
        .expect("recorded in installed.json");
    assert_eq!(entry.version, offer.version);
    job::finalize(&backend, "wooting-rgb", &FinalOp::Commit).unwrap();
    job::finalize(&backend, "wooting-rgb", &FinalOp::Uninstall).unwrap();
    assert!(backend.installs.read().unwrap().providers.is_empty());
}
