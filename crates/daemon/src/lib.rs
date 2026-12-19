//! The always-on process: tray, GUI launcher and the IPC server.

mod gui_launcher;
mod remote;
mod server;

use std::{error::Error, io, sync::Arc, thread};

use platform::{
    autostart::Autostart,
    ipc,
    single_instance::{self, Instance, InstanceGuard},
    tray::{self, TrayCommand, TrayConfig},
};

use gui_launcher::{GuiLauncher, OpenGui};

pub use remote::open_gui_in_running_daemon;

/// Result of looking for another daemon in this session.
pub enum Claim {
    /// No other daemon: this process must call [`Daemon::run`].
    Owner(Daemon),
    /// A daemon already runs.
    Running,
}

pub fn claim() -> io::Result<Claim> {
    Ok(match single_instance::acquire()? {
        Instance::First(guard) => Claim::Owner(Daemon { _guard: guard }),
        Instance::AlreadyRunning => Claim::Running,
    })
}

pub struct Daemon {
    _guard: InstanceGuard,
}

impl Daemon {
    /// Serve IPC and show the tray icon. Returns when the user chooses Quit.
    /// `open_gui`: open the window right away (manual launch); false for autostart (`--tray`).
    pub fn run(self, open_gui: bool) -> Result<(), Box<dyn Error>> {
        let exe = std::env::current_exe()?;
        // Without autostart the daemon still works: the tray shows the item unchecked and disabled.
        let autostart = Autostart::new(&exe)
            .map_err(|e| log::warn!("autostart is unavailable: {e}"))
            .ok();
        // Also rewrites the entry with this exe's path, so a portable exe that moved keeps starting at login.
        let initial = autostart.as_ref().map(|a| {
            a.refresh().unwrap_or_else(|e| {
                log::warn!("cannot refresh autostart: {e}");
                a.is_enabled().unwrap_or(false)
            })
        });

        // Bind before the tray appears, so a second launch right after finds the pipe.
        let listener = ipc::bind()?;
        let launcher = Arc::new(GuiLauncher::new(exe));
        thread::Builder::new()
            .name("led-setter-ipc".into())
            .spawn({
                let launcher = Arc::clone(&launcher);
                move || server::serve(listener, launcher)
            })?;
        if open_gui && let Err(e) = launcher.open() {
            log::error!("cannot open the GUI: {e}");
        }

        log::info!(
            "daemon started, autostart {}",
            match initial {
                Some(true) => "on",
                Some(false) => "off",
                None => "unavailable",
            }
        );
        tray::run(
            TrayConfig {
                tooltip: "led-setter",
                autostart: initial,
            },
            move |command| match command {
                TrayCommand::Open => {
                    if let Err(e) = launcher.open() {
                        log::error!("cannot open the GUI: {e}");
                    }
                    true
                }
                TrayCommand::SetAutostart(on) => {
                    let Some(autostart) = &autostart else {
                        return false;
                    };
                    match autostart.set_enabled(on) {
                        Ok(()) => {
                            log::info!("autostart {}", if on { "enabled" } else { "disabled" });
                            true
                        }
                        Err(e) => {
                            log::error!("cannot change autostart: {e}");
                            false
                        }
                    }
                }
                TrayCommand::Quit => {
                    launcher.begin_quit();
                    true
                }
            },
        )?;
        log::info!("daemon quit");
        Ok(())
    }
}
