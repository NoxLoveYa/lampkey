//! The GUI process: connects to the daemon, shows the window, and ends when the window closes.

use std::{cell::RefCell, error::Error, rc::Rc, time::Duration};

use led_core::{
    APP_VERSION,
    ipc::{PROTOCOL, handshake},
};
use platform::ipc;
use slint::winit_030::winit;

pub mod app;
mod author;
pub mod client;
mod color_list;
mod devices;
pub mod draft;
pub mod draw;
pub mod effect_list;
mod geometry;
pub mod host;
mod hue;
mod keymap;
mod layer_view;
mod legend;
pub mod look;
pub mod online;
mod picker;
pub mod preset_list;
mod presets;
pub mod preview;
pub use presets::{ReadYours, Yours};
pub mod roles;
pub mod sample;
pub mod sdk;
mod selection;
mod stack;
mod switches;
mod thumbs;
pub mod update;
mod worker;

pub use app::CoverGroup;
/// What `ui/` makes: the window, its globals and its structs.
pub use window::*;

use app::{App, Tag};
use client::{Client, Incoming};
pub use switches::online::{Fetched, Fetcher, SwitchSetup};

const REPO_URL: &str = "https://github.com/NoxLoveYa/lampkey";
/// Where a newer Lampkey is.
const NEWEST_URL: &str = "https://github.com/NoxLoveYa/lampkey/releases/latest";
const LICENSE: &str = "MIT OR Apache-2.0";
const RESTART: &str = "Restart Lampkey: the running tray app is a different version";
/// How long the end of the GUI waits for the daemon to answer the last edits.
const LAST_ANSWER: Duration = Duration::from_secs(1);

thread_local! {
    /// The controller, reachable from the closures `invoke_from_event_loop` runs on the UI thread.
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// Runs `f` with the controller on the UI thread. Called from a worker thread.
fn on_app(f: impl FnOnce(&App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        APP.with(|app| {
            if let Some(app) = app.borrow().clone() {
                f(&app);
            }
        });
    });
}

/// How the daemon (or the command line) started this GUI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    /// `--gui --install <provider-id>`: open on that vendor SDK's install dialog.
    pub install: Option<String>,
}

/// Runs until the window closes or the daemon goes away. Fails if no daemon answers; `answered` runs once one has
/// replied to `Hello`, before anything else is done.
pub fn run(launch: Launch, answered: impl FnOnce()) -> Result<(), Box<dyn Error>> {
    let mut stream = ipc::connect().map_err(|e| format!("cannot reach the Lampkey daemon: {e}"))?;
    let daemon = handshake(&mut stream, APP_VERSION)?;
    answered();
    let (reader, writer) = client::split(stream)?;

    // Without the frameless window the native frame stays.
    let _ = nuk::install_backend();
    let window = MainWindow::new()?;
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
    }
    about.on_open_repo(|| {
        if let Err(e) = platform::url::open(REPO_URL) {
            log::error!("cannot open {REPO_URL}: {e}");
        }
    });

    // A tray app of another protocol refuses what this window would ask, and an older one could not read it. So
    // there is no `App`, which is what asks: the window shows the restart notice alone and waits to be closed.
    if daemon.protocol != PROTOCOL {
        // It still ends when the pipe does: the installer counts on that.
        let _client = Client::start(reader, writer, |incoming: Incoming<()>| {
            if let Incoming::Closed(why) = incoming {
                log::info!("daemon closed the pipe ({why}), closing the window");
                let _ = slint::invoke_from_event_loop(|| {
                    let _ = slint::quit_event_loop();
                });
            }
        })?;
        let _kit = nuk::attach(&window);
        app::only_restart(&window, RESTART);
        window.run()?;
        return Ok(());
    }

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
    let client = Rc::new(client);
    let sender = client.clone();
    let app = App::new(
        &window,
        Rc::new(move |request, tag| sender.send(request, tag)),
        Rc::new(host::Native),
    );
    // The same protocol, another version of the app: everything works, and a restart is still worth a line.
    if !daemon.is_compatible(APP_VERSION) {
        app.notice_restart(RESTART);
    }
    hook_window_events(&app);
    APP.with(|slot| *slot.borrow_mut() = Some(app.clone()));

    // The GUI owns every download: the daemon code path never builds `Http`. Workers report back to the UI thread.
    match sdk::Backend::native() {
        Some(backend) => {
            let post: sdk::Post = std::sync::Arc::new(|msg| on_app(move |app| app.sdk_msg(msg)));
            app.enable_sdk(sdk::Env::native(backend, post));
        }
        None => log::warn!("no data folder: vendor SDKs can't be installed"),
    }
    let post: update::Post = std::sync::Arc::new(|msg| on_app(move |app| app.update_msg(msg)));
    let settled = client.clone();
    let settled = Box::new(move || settled.flush(LAST_ANSWER));
    match update::Env::native(post, settled) {
        Some(env) => app.enable_update(env),
        None => log::warn!("no data folder: Lampkey can't update itself"),
    }
    // The online presets: nothing is fetched here, only when the Presets screen opens.
    match online::Backend::native() {
        Some(backend) => {
            let post: online::Post =
                std::sync::Arc::new(|msg| on_app(move |app| app.online_msg(msg)));
            app.enable_online(online::Env::native(backend, post));
        }
        None => log::warn!("no data folder: online presets are off"),
    }
    match platform::paths::Paths::discover() {
        Some(paths) => {
            // The list of switches comes from GitHub once per run, on the first open of the picker.
            let post: switches::online::Post =
                std::sync::Arc::new(|fetched| on_app(move |app| app.switch_list_fetched(fetched)));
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
    let last = client.clone();
    let _end_session = platform::system_events::install_end_session(Box::new(move || {
        if let Some(app) = weak.upgrade() {
            keep_edits(&app, &last);
        }
    }))
    .inspect_err(|e| log::warn!("the last edits may be lost at log off: {e}"));

    let ran = window.run();
    // The window is closed, or the daemon went away: what was typed last is written before the process ends.
    keep_edits(&app, &client);
    APP.with(|slot| slot.borrow_mut().take());
    ran?;
    Ok(())
}

/// The last edits, out of the app and to the daemon. At log off Windows ends this process before the daemon's
/// (`platform::system_events::end_after_other_programs`), so the daemon is there to answer.
fn keep_edits(app: &App, client: &Client<Tag>) {
    app.keep_edits();
    if !client.flush(LAST_ANSWER) {
        log::warn!("the tray app may not have got the last edits");
    }
}

/// The layout check needs the key a person pressed by its position, not by what it types: winit reports
/// that as the physical key code (see `keymap`). A minimised window needs no frames, and a press closes the note of the
/// bar's bulb.
fn hook_window_events(app: &Rc<App>) {
    use winit::{
        event::{ElementState, WindowEvent},
        keyboard::PhysicalKey,
    };

    let weak = Rc::downgrade(app);
    app.kit().on_window_event(move |event| {
        let Some(app) = weak.upgrade() else { return };
        app.close_note_on_press(event);
        if let WindowEvent::KeyboardInput { event, .. } = event
            && event.state == ElementState::Pressed
            && !event.repeat
        {
            let key = match event.physical_key {
                PhysicalKey::Code(code) => keymap::from_physical(code),
                PhysicalKey::Unidentified(_) => None,
            };
            app.check_physical_key(key);
        }
        if let WindowEvent::Focused(true) = event {
            app.refresh_reduced_motion();
            app.window_focused();
        }
    });
    let weak = Rc::downgrade(app);
    app.kit().on_visible(move |visible| {
        if let Some(app) = weak.upgrade() {
            app.set_window_visible(visible);
        }
    });
    app.use_physical_keys();
}
