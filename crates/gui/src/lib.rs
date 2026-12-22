//! The GUI process: connects to the daemon, shows the window, and ends when the window closes.

use std::{cell::RefCell, error::Error, rc::Rc, time::Duration};

use led_core::{APP_VERSION, ipc::handshake};
use platform::ipc;
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};

pub mod app;
mod author;
pub mod client;
mod color_list;
mod devices;
pub mod draft;
pub mod draw;
pub mod effect_list;
mod frame;
mod geometry;
pub mod host;
mod keymap;
mod layer_view;
mod legend;
pub mod look;
pub mod online;
mod picker;
pub mod preset_list;
mod presets;
mod press;
pub mod preview;
mod reference_layout;
pub mod sample;
pub mod sdk;
mod selection;
mod stack;
mod switches;
mod thumbs;
mod worker;

slint::include_modules!();

use app::{App, Tag};
use client::{Client, Incoming};
pub use switches::online::{Fetched, Fetcher, SwitchSetup};

const REPO_URL: &str = "https://github.com/NoxLoveYa/led-setter";
const LICENSE: &str = "MIT OR Apache-2.0";

thread_local! {
    /// The controller, reachable from the closures `invoke_from_event_loop` runs on the UI thread.
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// How the daemon (or the command line) started this GUI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    /// `--gui --install <provider-id>`: open on that vendor SDK's install dialog.
    pub install: Option<String>,
}

/// Runs until the window closes or the daemon goes away. Fails if no daemon answers.
pub fn run(launch: Launch) -> Result<(), Box<dyn Error>> {
    let mut stream =
        ipc::connect().map_err(|e| format!("cannot reach the led-setter daemon: {e}"))?;
    let daemon = handshake(&mut stream, APP_VERSION)?;
    let (reader, writer) = client::split(stream)?;

    let custom_frame = frame::install_backend();
    let window = MainWindow::new()?;
    if custom_frame {
        frame::connect(&window);
    }
    let about = window.global::<SettingsUi>();
    about.set_version(APP_VERSION.into());
    about.set_licence(LICENSE.into());
    about.set_repo_url(REPO_URL.into());
    if !daemon.is_compatible(APP_VERSION) {
        log::warn!(
            "daemon is version {} protocol {}",
            daemon.app_version,
            daemon.protocol
        );
        window.set_notice("Restart led-setter: the running tray app is a different version".into());
    }
    about.on_open_repo(|| {
        if let Err(e) = platform::url::open(REPO_URL) {
            log::error!("cannot open {REPO_URL}: {e}");
        }
    });

    // Two threads own the pipe (src/client.rs); whatever they read lands on the UI thread.
    let client = Client::start(reader, writer, |incoming: Incoming<Tag>| {
        let _ = slint::invoke_from_event_loop(move || {
            APP.with(|app| {
                if let Some(app) = app.borrow().clone() {
                    app.handle(incoming);
                }
            });
        });
    })?;
    let app = App::new(
        &window,
        Rc::new(move |request, tag| client.send(request, tag)),
        Rc::new(host::Native),
    );
    hook_physical_keys(&window, &app);
    APP.with(|slot| *slot.borrow_mut() = Some(app.clone()));

    // The GUI owns every download: the daemon code path never builds `Http`. Workers report back to the UI thread.
    match sdk::Backend::native() {
        Some(backend) => {
            let post: sdk::Post = std::sync::Arc::new(|msg| {
                let _ = slint::invoke_from_event_loop(move || {
                    APP.with(|app| {
                        if let Some(app) = app.borrow().clone() {
                            app.sdk_msg(msg);
                        }
                    });
                });
            });
            app.enable_sdk(sdk::Env::native(backend, post));
        }
        None => log::warn!("no data folder: vendor SDKs can't be installed"),
    }
    // The online presets: nothing is fetched here, only when the Presets view opens.
    match online::Backend::native() {
        Some(backend) => {
            let post: online::Post = std::sync::Arc::new(|msg| {
                let _ = slint::invoke_from_event_loop(move || {
                    APP.with(|app| {
                        if let Some(app) = app.borrow().clone() {
                            app.online_msg(msg);
                        }
                    });
                });
            });
            app.enable_online(online::Env::native(backend, post));
        }
        None => log::warn!("no data folder: online presets are off"),
    }
    match platform::paths::Paths::discover() {
        Some(paths) => {
            // The list of switches comes from GitHub once per run, on the first open of the picker.
            let post: switches::online::Post = std::sync::Arc::new(|fetched| {
                let _ = slint::invoke_from_event_loop(move || {
                    APP.with(|app| {
                        if let Some(app) = app.borrow().clone() {
                            app.switch_list_fetched(fetched);
                        }
                    });
                });
            });
            app.enable_switches(SwitchSetup {
                yours: paths.switches_dir(),
                cache: paths.switches_cache_file(),
                builtin: led_core::switches::builtin_index(),
                online: Some(Fetcher::native(post)),
            });
        }
        None => log::warn!("no data folder: switches of your own can't be saved"),
    }
    if let Some(provider) = &launch.install {
        app.open_install(provider);
    }

    // Logging off or shutting down, Windows may end the process without the event loop ever returning.
    let weak = Rc::downgrade(&app);
    let _end_session = platform::system_events::install_end_session(Box::new(move || {
        if let Some(app) = weak.upgrade() {
            app.keep_edits();
        }
    }))
    .inspect_err(|e| log::warn!("the last edits may be lost at log off: {e}"));

    let ran = window.run();
    // The window is closed, or the daemon went away: what was typed last is written before the process ends.
    app.keep_edits();
    APP.with(|slot| slot.borrow_mut().take());
    ran?;
    Ok(())
}

/// The layout check needs the key a person pressed by its position, not by what it types: winit reports
/// that as the physical key code (see `keymap`).
fn hook_physical_keys(window: &MainWindow, app: &Rc<App>) {
    use winit::{
        event::{ElementState, WindowEvent},
        keyboard::PhysicalKey,
    };

    let weak = Rc::downgrade(app);
    let main = window.as_weak();
    window.window().on_winit_window_event(move |_, event| {
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state == ElementState::Pressed
            && !event.repeat
            && let Some(app) = weak.upgrade()
        {
            let key = match event.physical_key {
                PhysicalKey::Code(code) => keymap::from_physical(code),
                PhysicalKey::Unidentified(_) => None,
            };
            app.check_physical_key(key);
        }
        if let WindowEvent::Focused(true) = event
            && let Some(app) = weak.upgrade()
        {
            app.refresh_reduced_motion();
        }
        // Windows does not shrink a minimized window to zero: it moves it off screen and sizes it to its icon.
        // Slint learns that from this same event, after this hook, so the check waits for the next loop turn.
        if let WindowEvent::Resized(_) = event {
            let (weak, main) = (weak.clone(), main.clone());
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let (Some(app), Some(main)) = (weak.upgrade(), main.upgrade()) {
                    let size = main.window().size();
                    app.set_window_visible(
                        size.width > 0 && size.height > 0 && !main.window().is_minimized(),
                    );
                }
            });
        }
        EventResult::Propagate
    });
    app.use_physical_keys();
}
