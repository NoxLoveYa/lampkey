//! The always-on process: tray, GUI launcher and the IPC server.

mod client;
mod engine;
mod gui_launcher;
mod headless;
mod remote;
mod server;
mod system_host;

use std::{error::Error, io, path::Path, sync::Arc, thread};

use led_core::{
    Brand, HidBus, ProfileId,
    ipc::{Request, Response},
};
use platform::{
    autostart::{self, Autostart},
    carry_over, ipc,
    paths::Paths,
    raw_input::{Heard, RawInput},
    single_instance::{self, Instance, InstanceGuard},
    system_events::{self, Handlers, PowerEvent, SystemEvents},
    tray::{self, TrayCommand, TrayConfig, TrayHandle},
};

use client::Client;
use engine::{EngineConfig, EngineHandle, Retry};
use gui_launcher::{GuiLauncher, OpenGui};
use system_host::SystemHost;

pub use headless::serve_headless;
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
    /// Serve IPC and show the tray icon. Returns when the user chooses Quit or Windows ends the session.
    /// `open_gui`: open the window right away (manual launch); false for autostart (`--tray`).
    /// `brands`: the keyboard brands; each loads its vendor library when one of its boards is plugged in.
    /// `hid`: the keyboards of the brands without a vendor library.
    pub fn run(
        self,
        open_gui: bool,
        brands: &'static [Brand],
        hid: &'static dyn HidBus,
    ) -> Result<(), Box<dyn Error>> {
        let exe = std::env::current_exe()?;
        // Without autostart the daemon still works: the tray shows the item unchecked and disabled.
        let autostart = autostart_for(platform::instance::label().as_deref(), &exe);
        // The entry an older release wrote under its own name. A labelled instance leaves both alone.
        if autostart.is_some()
            && let Err(e) = carry_over::autostart(&exe)
        {
            log::warn!("cannot carry autostart over: {e}");
        }
        // Also rewrites the entry with this exe's path, so a portable exe that moved keeps starting at login.
        let initial = autostart.as_ref().map(|a| {
            a.refresh().unwrap_or_else(|e| {
                log::warn!("cannot refresh autostart: {e}");
                a.is_enabled().unwrap_or(false)
            })
        });

        // At log off the window's last edits must reach this process, so Windows is to end that one first.
        if let Err(e) = system_events::end_after_other_programs() {
            log::warn!("the window's last edits may be lost at log off: {e}");
        }

        // Bind before the tray appears, so a second launch right after finds the pipe.
        let listener = ipc::bind()?;
        let paths = Paths::discover();
        let tray_handle = TrayHandle::new();
        let host = Arc::new(SystemHost::new(tray_handle.clone()));
        let engine = EngineHandle::spawn(EngineConfig {
            brands,
            hid,
            devices_file: paths.as_ref().map(Paths::devices_file),
            profiles_dir: paths.as_ref().map(Paths::profiles_dir),
            settings_file: paths.as_ref().map(Paths::settings_file),
            providers_dir: paths.as_ref().map(Paths::providers_dir),
            catalog: paths.as_ref().map_or_else(
                || catalog::embedded().clone(),
                |p| catalog::load(&p.catalog_dir()),
            ),
            retry: Retry::default(),
            calibration_idle: engine::CALIBRATION_IDLE,
            held_check: engine::HELD_CHECK,
            sleep_unit: engine::SLEEP_UNIT,
            renderer: engine::compositor,
            host: host.clone(),
        })?;
        // The key window has a thread of its own, so the tray waiting for the engine does not hold up a lock or a
        // session switch there. Without it reactive effects and the key preview see nothing, and everything else works.
        let key_interfaces = brands
            .iter()
            .map(|b| b.factory)
            .filter_map(|f| Some((f.usb_matches(), f.key_interface()?)))
            .collect();
        // Kept alive until the tray loop ends.
        let _raw_input = RawInput::install(
            key_interfaces,
            {
                let engine = engine.clone();
                move |heard| match heard {
                    Heard::Key(press, state) => engine.key(press, state),
                    Heard::LetGo(press) => engine.let_go(press),
                    Heard::Press => engine.pressed(),
                    Heard::Held => engine.still_held(),
                    Heard::AllUp => engine.all_up(),
                }
            },
            {
                let engine = engine.clone();
                move |event| engine.board_event(event)
            },
        )
        .inspect(|raw| host.attach_input(raw.handle()))
        .map_err(|e| log::warn!("cannot read key presses: {e}"))
        .ok();
        // Tray menu choices go through the same request path as the GUI's.
        let tray_client = Client::new();
        let launcher = Arc::new(GuiLauncher::new(exe));
        thread::Builder::new().name("lampkey-ipc".into()).spawn({
            let launcher = Arc::clone(&launcher);
            let engine = engine.clone();
            move || server::serve(listener, launcher, engine)
        })?;
        // Quit from the tray menu and the end of the Windows session share this; both may run, in any order.
        let quit = {
            let launcher = Arc::clone(&launcher);
            let engine = engine.clone();
            move || {
                launcher.begin_quit();
                engine.shutdown();
            }
        };
        // Kept alive until the tray loop ends: its window is what hears about USB changes and the end of the session.
        // Ending the session also ends the tray loop, or the process would outlive its session's shutdown.
        let _system_events = watch_system(&engine, {
            let quit = quit.clone();
            let tray = tray_handle.clone();
            move || {
                quit();
                tray.quit();
            }
        });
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
        let ran = tray::run(
            TrayConfig {
                tooltip: "Lampkey",
                autostart: initial,
            },
            &tray_handle,
            {
                let engine = engine.clone();
                move |command| match command {
                    TrayCommand::SelectProfile(id) => {
                        let Ok(id) = ProfileId::new(id) else {
                            return false;
                        };
                        match engine.request(&tray_client, Request::SetActiveProfile { id }) {
                            Response::Ok => true,
                            other => {
                                log::warn!("cannot switch the profile: {other:?}");
                                false
                            }
                        }
                    }
                    TrayCommand::SetLight(on) => {
                        match engine.request(&tray_client, Request::SetLight(on)) {
                            Response::Ok => true,
                            other => {
                                log::warn!("the light, {on}: {other:?}");
                                false
                            }
                        }
                    }
                    TrayCommand::Open => {
                        if let Err(e) = launcher.open() {
                            log::error!("cannot open the GUI: {e}");
                        }
                        true
                    }
                    TrayCommand::Install(provider) => {
                        if let Err(e) =
                            launcher.open_install(&provider, || engine.open_install(&provider))
                        {
                            log::error!("cannot open the install dialog: {e}");
                        }
                        true
                    }
                    TrayCommand::DontAskInstall => {
                        let stopped = dont_ask_sdk_install(&engine, &tray_client);
                        if let Err(e) = &stopped {
                            log::warn!("cannot store \"don't ask again\": {e}");
                        }
                        stopped.is_ok()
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
                        quit();
                        true
                    }
                }
            },
        );
        // Also covers a tray that failed: the boards must not stay on our lighting.
        engine.shutdown();
        ran?;
        log::info!("daemon quit");
        Ok(())
    }
}

/// The autostart switch of this daemon. A labelled test instance (`LAMPKEY_INSTANCE`) has none: the one Run entry
/// belongs to the real install, and a test daemon must neither rewrite nor toggle it.
fn autostart_for(label: Option<&str>, exe: &Path) -> Option<Autostart> {
    if label.is_some() {
        return None;
    }
    autostart::entry(exe)
        .map_err(|e| log::warn!("autostart is unavailable: {e}"))
        .ok()
}

/// The tray's "Don't ask again": keeps every other setting and sets the flag.
fn dont_ask_sdk_install(engine: &EngineHandle, client: &Client) -> Result<(), String> {
    let Response::Settings(mut settings) = engine.request(client, Request::GetSettings) else {
        return Err("cannot read the settings".into());
    };
    settings.dont_ask_sdk_install = true;
    match engine.request(client, Request::SetSettings(settings)) {
        Response::Ok => Ok(()),
        Response::Error(e) => Err(e),
        other => Err(format!("unexpected reply {other:?}")),
    }
}

/// Feeds USB, lock and display changes to the engine (the key window hears of the last two itself), and runs
/// `on_end_session` when Windows ends the session. Without it the daemon still works, only without hotplug.
fn watch_system(
    engine: &EngineHandle,
    on_end_session: impl Fn() + 'static,
) -> Option<SystemEvents> {
    let usb = engine.clone();
    let power = engine.clone();
    let installed = system_events::install(Handlers {
        // The list is read anew after every event, so the engine's board count never drifts.
        on_usb: Box::new(move |event| usb.usb(event, system_events::present_usb().ok())),
        on_power: Box::new(move |event| power.power(event)),
        on_end_session: Box::new(on_end_session),
    })
    .map_err(|e| log::warn!("cannot watch USB changes: {e}"))
    .ok()?;
    // The engine starts out unlocked: an unknown state pauses nothing.
    if installed.session_locked() == Some(true) {
        engine.power(PowerEvent::SessionLocked);
    }
    // After the window exists, so a board plugged in between is not missed; events queue until the loop runs.
    match system_events::present_usb() {
        Ok(present) => engine.usb_snapshot(present),
        Err(e) => log::warn!("cannot list the USB devices: {e}"),
    }
    Some(installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_labelled_test_instance_has_no_autostart() {
        let exe = Path::new(r"C:\lampkey-test\lampkey.exe");
        assert!(autostart_for(Some("m3fix"), exe).is_none());
        // Building the switch writes nothing; only `set_enabled` and `refresh` touch the Run key.
        assert!(autostart_for(None, exe).is_some());
    }
}
