// No console window; logs go to a file.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod cli;
mod logging;

use std::process::ExitCode;

use cli::Mode;
use logging::LogFile;

fn main() -> ExitCode {
    // Only the daemon that holds the instance lock, and a window that finds it, open a log: any other launch may come
    // while the installer works, and would keep a file open or bring back a folder that was just deleted.
    let mode = match cli::parse(std::env::args().skip(1)) {
        Ok(mode) => mode,
        Err(message) => return fail(&message),
    };
    let result = match mode {
        Mode::Gui { install } => {
            // Held, so that the daemon does not see a client that left at once.
            let daemon = platform::ipc::connect();
            if daemon.is_ok() {
                logging::init(LogFile::Gui);
                log::info!("GUI {} starting", led_core::APP_VERSION);
            }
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
    // For a launch without a log.
    eprintln!("{message}");
    log::error!("{message}");
    platform::dialog::error("Lampkey", message);
    ExitCode::FAILURE
}

/// Every lighting backend the daemon drives.
static FACTORIES: &[&dyn led_core::provider::ProviderFactory] = &[provider_wooting::factory()];

fn run_daemon(open_gui: bool) -> Result<(), Box<dyn std::error::Error>> {
    match daemon::claim() {
        Ok(daemon::Claim::Owner(daemon)) => {
            logging::init(LogFile::Daemon);
            log::info!("Lampkey {} daemon starting", led_core::APP_VERSION);
            platform::carry_over::log_unused_folders();
            daemon.run(open_gui, FACTORIES)
        }
        Ok(daemon::Claim::Running) if open_gui => daemon::open_gui_in_running_daemon(),
        Ok(daemon::Claim::Running) => {
            eprintln!("a daemon already runs, nothing to do");
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}
