//! Tray icon and menu. Owns the main thread's message loop, which blocks in `GetMessageW` (no polling).

use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// Menu "Open" or a left click on the icon.
    Open,
    /// The "Start with Windows" check item was toggled to this state.
    SetAutostart(bool),
    /// "Quit" was chosen. Sent just before the message loop ends; the return value is ignored.
    Quit,
}

pub struct TrayConfig {
    pub tooltip: &'static str,
    /// Initial state of the autostart check item; `None` when autostart is unavailable (the item is then
    /// shown unchecked and disabled).
    pub autostart: Option<bool>,
}

/// Show the tray icon and run the message loop until "Quit" is chosen.
///
/// `on_command` runs on the calling thread. For `SetAutostart` it returns whether the change worked; on `false`
/// the check mark is put back. Errors: the tray icon can not be created, or the message loop fails.
#[cfg(windows)]
pub fn run(
    config: TrayConfig,
    on_command: impl Fn(TrayCommand) -> bool + 'static,
) -> io::Result<()> {
    imp::run(config, Box::new(on_command))
}

#[cfg(not(windows))]
pub fn run(
    _config: TrayConfig,
    _on_command: impl Fn(TrayCommand) -> bool + 'static,
) -> io::Result<()> {
    crate::unsupported()
}

/// Ends the message loop of [`run`], as "Quit" does. Call it on the thread that runs the loop (from a callback
/// there, such as the end-of-session handler); the loop returns once the messages queued before it are handled.
pub fn request_quit() {
    #[cfg(windows)]
    // SAFETY: always sound to call; posts WM_QUIT to the calling thread's queue.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage(0)
    };
}

#[cfg(windows)]
mod imp {
    use std::{cell::RefCell, io, mem, ptr, sync::Arc};

    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
        menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, TranslateMessage,
    };

    use super::{TrayCommand, TrayConfig};

    /// Icon resource id set by `winresource` in app/build.rs.
    const ICON_RESOURCE: u16 = 1;

    type OnCommand = Box<dyn Fn(TrayCommand) -> bool>;

    struct State {
        on_command: OnCommand,
        open: MenuId,
        quit: MenuId,
        autostart: CheckMenuItem,
    }

    thread_local! {
        // The event handlers must be `Send + Sync`, but they run on the thread that pumps messages, so the
        // non-Send menu items live in a thread-local instead of being captured.
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    fn with_state(f: impl FnOnce(&State)) {
        STATE.with(|s| {
            if let Some(state) = s.borrow().as_ref() {
                f(state);
            }
        });
    }

    fn on_menu(id: &MenuId) {
        with_state(|st| {
            if *id == st.open {
                (st.on_command)(TrayCommand::Open);
            } else if *id == *st.autostart.id() {
                // muda has already flipped the check mark.
                let want = st.autostart.is_checked();
                if !(st.on_command)(TrayCommand::SetAutostart(want)) {
                    st.autostart.set_checked(!want);
                }
            } else if *id == st.quit {
                (st.on_command)(TrayCommand::Quit);
                super::request_quit();
            }
        });
    }

    fn icon() -> Icon {
        Icon::from_resource(ICON_RESOURCE, None).unwrap_or_else(|e| {
            log::warn!("tray icon resource missing ({e}); using a plain icon");
            let rgba = [0x60, 0xb6, 0xfa, 0xff].repeat(16 * 16);
            Icon::from_rgba(rgba, 16, 16).expect("16x16 RGBA is a valid icon")
        })
    }

    pub fn run(config: TrayConfig, on_command: OnCommand) -> io::Result<()> {
        let open = MenuItem::new("Open", true, None);
        let autostart = CheckMenuItem::new(
            "Start with Windows",
            config.autostart.is_some(),
            config.autostart.unwrap_or(false),
            None,
        );
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &autostart, &PredefinedMenuItem::separator(), &quit])
            .map_err(io::Error::other)?;

        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                on_command,
                open: open.id().clone(),
                quit: quit.id().clone(),
                autostart,
            });
        });
        MenuEvent::set_event_handler(Some(Arc::new(|e: MenuEvent| on_menu(&e.id))));
        TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                with_state(|st| {
                    (st.on_command)(TrayCommand::Open);
                });
            }
        }));

        let _tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(config.tooltip)
            .with_icon(icon())
            .build()
            .map_err(io::Error::other)?;

        // SAFETY: MSG is plain data; the loop is the standard Win32 pump. GetMessageW returns 0 on WM_QUIT and
        // -1 on error.
        unsafe {
            let mut msg: MSG = mem::zeroed();
            loop {
                match GetMessageW(&mut msg, ptr::null_mut(), 0, 0) {
                    0 => return Ok(()),
                    -1 => return Err(io::Error::last_os_error()),
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
}
