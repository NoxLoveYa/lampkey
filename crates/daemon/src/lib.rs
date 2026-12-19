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
    pub fn run(self) -> Result<(), Box<dyn Error>> {
        let exe = std::env::current_exe()?;
        let autostart = Autostart::new(&exe)?;
        let initial = autostart.is_enabled().unwrap_or_else(|e| {
            log::warn!("cannot read autostart state: {e}");
            false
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

        log::info!(
            "daemon started, autostart {}",
            if initial { "on" } else { "off" }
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
                TrayCommand::SetAutostart(on) => match autostart.set_enabled(on) {
                    Ok(()) => {
                        log::info!("autostart {}", if on { "enabled" } else { "disabled" });
                        true
                    }
                    Err(e) => {
                        log::error!("cannot change autostart: {e}");
                        false
                    }
                },
            },
        )?;
        log::info!("daemon quit");
        Ok(())
    }
}
