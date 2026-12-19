// No console window; logs go to a file.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod cli;
mod logging;

use std::process::ExitCode;

use cli::Mode;
use logging::LogFile;

fn main() -> ExitCode {
    let mode = match cli::parse(std::env::args().skip(1)) {
        Ok(mode) => mode,
        Err(message) => {
            logging::init(LogFile::Daemon, false);
            return fail(&message);
        }
    };
    let result = match mode {
        Mode::Gui => {
            logging::init(LogFile::Gui, true);
            log::info!("GUI {} starting", led_core::APP_VERSION);
            gui::run()
        }
        Mode::Daemon {
            open_gui_if_running,
        } => run_daemon(open_gui_if_running),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&e.to_string()),
    }
}

/// The exe has no console, so an error must reach the user as a box as well as the log.
fn fail(message: &str) -> ExitCode {
    log::error!("{message}");
    platform::dialog::error("led-setter", message);
    ExitCode::FAILURE
}

fn run_daemon(open_gui_if_running: bool) -> Result<(), Box<dyn std::error::Error>> {
    match daemon::claim() {
        Ok(daemon::Claim::Owner(daemon)) => {
            logging::init(LogFile::Daemon, true);
            log::info!("led-setter {} daemon starting", led_core::APP_VERSION);
            daemon.run()
        }
        Ok(daemon::Claim::Running) => {
            logging::init(LogFile::Daemon, false);
            if open_gui_if_running {
                daemon::open_gui_in_running_daemon()
            } else {
                log::info!("a daemon already runs, nothing to do");
                Ok(())
            }
        }
        Err(e) => {
            logging::init(LogFile::Daemon, false);
            Err(e.into())
        }
    }
}
