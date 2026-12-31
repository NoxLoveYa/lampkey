//! The engine and the IPC server alone, so a client can be tested against the daemon's real rules.

use std::{io, path::Path, sync::Arc, thread};

use platform::ipc;

use crate::{
    engine::{self, EngineConfig, EngineHandle, Host, Retry},
    gui_launcher::OpenGui,
    server,
};

struct NoHost;
impl Host for NoHost {}

struct NoGui;
impl OpenGui for NoGui {
    fn open(&self) -> io::Result<()> {
        Ok(())
    }
}

/// No tray, window, keyboard or vendor SDK, and no file outside `dir`. Serves the pipe of instance `label` until the
/// process ends; the label keeps it away from the installed app's pipe.
#[doc(hidden)]
pub fn serve_headless(label: &str, dir: &Path) -> io::Result<()> {
    let listener = ipc::bind_labeled(Some(label))?;
    let engine = EngineHandle::spawn(EngineConfig {
        brands: &[],
        // With no brand it is never asked.
        hid: platform::hid::bus(),
        devices_file: Some(dir.join("devices.json")),
        profiles_dir: Some(dir.join("profiles")),
        settings_file: Some(dir.join("settings.json")),
        providers_dir: None,
        catalog: catalog::embedded().clone(),
        retry: Retry::default(),
        calibration_idle: engine::CALIBRATION_IDLE,
        held_check: engine::HELD_CHECK,
        sleep_unit: engine::SLEEP_UNIT,
        renderer: engine::compositor,
        host: Arc::new(NoHost),
    })?;
    thread::Builder::new()
        .name("lampkey-ipc".into())
        .spawn(move || server::serve(listener, Arc::new(NoGui), engine))?;
    Ok(())
}
