//! The GUI process: connects to the daemon, shows the window, and ends when the window closes.

use std::{error::Error, thread};

use led_core::{
    APP_VERSION,
    ipc::{Response, handshake, read_frame},
};
use platform::ipc;

mod frame;

slint::include_modules!();

const REPO_URL: &str = "https://github.com/NoxLoveYa/led-setter";
const LICENSE: &str = "MIT OR Apache-2.0";

/// Runs until the window closes or the daemon goes away. Fails if no daemon answers.
pub fn run() -> Result<(), Box<dyn Error>> {
    let mut stream =
        ipc::connect().map_err(|e| format!("cannot reach the led-setter daemon: {e}"))?;
    let daemon = handshake(&mut stream, APP_VERSION)?;

    let custom_frame = frame::install_backend();
    let window = MainWindow::new()?;
    if custom_frame {
        frame::connect(&window);
    }
    window.set_version(APP_VERSION.into());
    window.set_license(LICENSE.into());
    window.set_repo_url(REPO_URL.into());
    if !daemon.is_compatible(APP_VERSION) {
        log::warn!(
            "daemon is version {} protocol {}",
            daemon.app_version,
            daemon.protocol
        );
        window.set_notice("Restart led-setter: the running tray app is a different version".into());
    }
    window.on_open_repo(|| {
        if let Err(e) = platform::url::open(REPO_URL) {
            log::error!("cannot open {REPO_URL}: {e}");
        }
    });

    // The daemon sends nothing yet; this read returns only when the pipe closes (Quit, crash).
    thread::Builder::new()
        .name("led-setter-gui-ipc".into())
        .spawn(move || {
            while let Ok(message) = read_frame::<_, Response>(&mut stream) {
                log::debug!("daemon message: {message:?}");
            }
            log::info!("daemon closed the pipe, closing the window");
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        })?;

    window.run()?;
    Ok(())
}
