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
        Mode::Gui { install } => {
            logging::init(LogFile::Gui, true);
            log::info!("GUI {} starting", led_core::APP_VERSION);
            gui::run(gui::Launch { install })
        }
        Mode::Daemon { open_gui } => run_daemon(open_gui),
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

/// Every lighting backend the daemon drives.
static FACTORIES: &[&dyn led_core::provider::ProviderFactory] = &[provider_wooting::factory()];

fn run_daemon(open_gui: bool) -> Result<(), Box<dyn std::error::Error>> {
    match daemon::claim() {
        Ok(daemon::Claim::Owner(daemon)) => {
            // Before anything opens a file in the data folders, the log included.
            let moves = platform::carry_over::data_dirs();
            logging::init(LogFile::Daemon, true);
            log::info!("led-setter {} daemon starting", led_core::APP_VERSION);
            moves.iter().for_each(platform::carry_over::Move::log);
            daemon.run(open_gui, FACTORIES)
        }
        Ok(daemon::Claim::Running) => {
            logging::init(LogFile::Daemon, false);
            if open_gui {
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
