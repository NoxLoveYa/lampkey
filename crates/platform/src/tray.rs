//! Tray icon and menu. Owns the main thread's message loop, which blocks in `GetMessageW` (no polling).
//!
//! The menu is: a disabled status line, `Profiles` (a submenu with one check item per profile, the active one
//! checked), `Open`, `Start with Windows`, `Quit`. The status line and the profile list come from a [`TrayModel`]
//! that any thread may replace through a [`TrayHandle`]; the main thread redraws when a message from a hidden
//! window tells it so.

use std::{
    io,
    sync::{Arc, Mutex, MutexGuard},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    /// Menu "Open" or a left click on the icon.
    Open,
    /// The "Start with Windows" check item was toggled to this state.
    SetAutostart(bool),
    /// A profile of the `Profiles` submenu was chosen (its id from [`TrayProfile::id`]).
    SelectProfile(String),
    /// "Quit" was chosen. Sent just before the message loop ends; the return value is ignored.
    Quit,
}

pub struct TrayConfig {
    /// Tooltip while the model has no status yet.
    pub tooltip: &'static str,
    /// Initial state of the autostart check item; `None` when autostart is unavailable (the item is then
    /// shown unchecked and disabled).
    pub autostart: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayProfile {
    pub id: String,
    pub name: String,
}

/// What the tray shows besides its fixed items.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayModel {
    /// First menu line (disabled) and the tooltip, such as "Wooting 60HE+ · Gaming". Empty: the config's tooltip.
    pub status: String,
    pub profiles: Vec<TrayProfile>,
    /// Id of the profile to check.
    pub active: Option<String>,
}

#[derive(Default)]
struct Shared {
    model: Mutex<TrayModel>,
    /// The hidden window that redraws on a post; 0 until [`run`] made it.
    #[cfg(windows)]
    control: std::sync::atomic::AtomicIsize,
}

impl Shared {
    fn model(&self) -> MutexGuard<'_, TrayModel> {
        self.model.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Changes the tray from any thread. Clones share one tray.
#[derive(Clone, Default)]
pub struct TrayHandle {
    shared: Arc<Shared>,
}

impl TrayHandle {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the model. Before [`run`] starts it is simply the first thing shown; a model equal to the
    /// current one does nothing.
    pub fn set(&self, model: TrayModel) {
        {
            let mut current = self.shared.model();
            if *current == model {
                return;
            }
            *current = model;
        }
        #[cfg(windows)]
        imp::post_refresh(&self.shared);
    }
}

/// Show the tray icon and run the message loop until "Quit" is chosen.
///
/// `on_command` runs on the calling thread. For `SetAutostart` it returns whether the change worked; on `false`
/// the check mark is put back. Errors: the tray icon can not be created, or the message loop fails.
#[cfg(windows)]
pub fn run(
    config: TrayConfig,
    handle: &TrayHandle,
    on_command: impl Fn(TrayCommand) -> bool + 'static,
) -> io::Result<()> {
    imp::run(config, Arc::clone(&handle.shared), Box::new(on_command))
}

#[cfg(not(windows))]
pub fn run(
    _config: TrayConfig,
    _handle: &TrayHandle,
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
    use std::{
        cell::RefCell,
        io, mem, ptr,
        sync::{Arc, atomic::Ordering},
    };

    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
        menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu},
    };
    use widestring::U16CString;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
            HWND_MESSAGE, MSG, PostMessageW, RegisterClassExW, TranslateMessage, WM_APP,
            WNDCLASSEXW,
        },
    };

    use super::{Shared, TrayCommand, TrayConfig, TrayModel};

    /// Icon resource id set by `winresource` in app/build.rs.
    const ICON_RESOURCE: u16 = 1;
    const CONTROL_CLASS: &str = "led-setter-tray-control";
    const WM_REFRESH: u32 = WM_APP + 1;
    /// Menu id prefix of the profile items; the rest is the profile id.
    const PROFILE_PREFIX: &str = "profile:";

    type OnCommand = Box<dyn Fn(TrayCommand) -> bool>;

    struct State {
        on_command: OnCommand,
        shared: Arc<Shared>,
        fallback_tooltip: &'static str,
        open: MenuId,
        quit: MenuId,
        autostart: CheckMenuItem,
        status: MenuItem,
        profiles: Submenu,
        items: Vec<(String, CheckMenuItem)>,
        icon: Option<TrayIcon>,
        /// The model on screen; the next refresh changes only the difference.
        shown: Option<TrayModel>,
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
        let mut reset = false;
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
            } else if let Some(profile) = id.0.strip_prefix(PROFILE_PREFIX) {
                (st.on_command)(TrayCommand::SelectProfile(profile.to_owned()));
                // muda flipped the clicked item; the real state arrives as a new model.
                reset = true;
            }
        });
        if reset {
            refresh(true);
        }
    }

    fn icon() -> Icon {
        Icon::from_resource(ICON_RESOURCE, None).unwrap_or_else(|e| {
            log::warn!("tray icon resource missing ({e}); using a plain icon");
            let rgba = [0x60, 0xb6, 0xfa, 0xff].repeat(16 * 16);
            Icon::from_rgba(rgba, 16, 16).expect("16x16 RGBA is a valid icon")
        })
    }

    /// Redraws from the shared model. `force`: also redo what looks unchanged (undoes a check mark muda flipped).
    fn refresh(force: bool) {
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                state.refresh(force);
            }
        });
    }

    impl State {
        fn refresh(&mut self, force: bool) {
            let model = self.shared.model().clone();
            if !force && self.shown.as_ref() == Some(&model) {
                return;
            }
            let status = if model.status.is_empty() {
                self.fallback_tooltip
            } else {
                &model.status
            };
            self.status.set_text(status);
            if let Some(icon) = &self.icon
                && let Err(e) = icon.set_tooltip(Some(status))
            {
                log::debug!("cannot set the tray tooltip: {e}");
            }
            let same_ids = self.items.len() == model.profiles.len()
                && self
                    .items
                    .iter()
                    .zip(&model.profiles)
                    .all(|((id, _), p)| *id == p.id);
            if !same_ids {
                for (_, item) in self.items.drain(..) {
                    if let Err(e) = self.profiles.remove(&item) {
                        log::debug!("cannot remove a profile menu item: {e}");
                    }
                }
                for p in &model.profiles {
                    let item = CheckMenuItem::with_id(
                        MenuId::new(format!("{PROFILE_PREFIX}{}", p.id)),
                        &p.name,
                        true,
                        false,
                        None,
                    );
                    if let Err(e) = self.profiles.append(&item) {
                        log::debug!("cannot add a profile menu item: {e}");
                    }
                    self.items.push((p.id.clone(), item));
                }
            }
            for ((id, item), p) in self.items.iter().zip(&model.profiles) {
                item.set_text(&p.name);
                item.set_checked(model.active.as_deref() == Some(id.as_str()));
            }
            self.profiles.set_enabled(!self.items.is_empty());
            self.shown = Some(model);
        }
    }

    unsafe extern "system" fn control_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_REFRESH {
            refresh(false);
            return 0;
        }
        // SAFETY: forwards the arguments this procedure received.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// A message-only window whose only job is to be posted to from other threads.
    fn control_window() -> io::Result<HWND> {
        let class = U16CString::from_str(CONTROL_CLASS).expect("no NUL in the class name");
        // SAFETY: a null module name gives this exe's handle.
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let wc = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(control_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        // SAFETY: `wc` is fully initialised and `class` outlives the call; a second registration fails harmlessly.
        unsafe { RegisterClassExW(&wc) };
        // SAFETY: the class is registered; HWND_MESSAGE as parent makes a message-only window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                instance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(hwnd)
        }
    }

    pub fn post_refresh(shared: &Shared) {
        let hwnd = shared.control.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: PostMessageW takes any handle value; a destroyed window makes it fail, which is ignored.
            unsafe { PostMessageW(hwnd as HWND, WM_REFRESH, 0, 0) };
        }
    }

    pub fn run(config: TrayConfig, shared: Arc<Shared>, on_command: OnCommand) -> io::Result<()> {
        let status = MenuItem::new(config.tooltip, false, None);
        let profiles = Submenu::new("Profiles", false);
        let open = MenuItem::new("Open", true, None);
        let autostart = CheckMenuItem::new(
            "Start with Windows",
            config.autostart.is_some(),
            config.autostart.unwrap_or(false),
            None,
        );
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &profiles,
            &open,
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(io::Error::other)?;

        let control = control_window()?;
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                on_command,
                shared: Arc::clone(&shared),
                fallback_tooltip: config.tooltip,
                open: open.id().clone(),
                quit: quit.id().clone(),
                autostart,
                status,
                profiles,
                items: Vec::new(),
                icon: None,
                shown: None,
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

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(config.tooltip)
            .with_icon(icon())
            .build()
            .map_err(io::Error::other)?;
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                state.icon = Some(tray);
            }
        });
        // Whatever the model was before the loop ran, then every later change by post.
        refresh(true);
        shared.control.store(control as isize, Ordering::Release);
        refresh(false); // a model set between the two lines above

        // SAFETY: MSG is plain data; the loop is the standard Win32 pump. GetMessageW returns 0 on WM_QUIT and
        // -1 on error.
        let result = unsafe {
            let mut msg: MSG = mem::zeroed();
            loop {
                match GetMessageW(&mut msg, ptr::null_mut(), 0, 0) {
                    0 => break Ok(()),
                    -1 => break Err(io::Error::last_os_error()),
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        };
        shared.control.store(0, Ordering::Release);
        // SAFETY: created above on this thread.
        unsafe { DestroyWindow(control) };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_an_equal_model_changes_nothing() {
        let handle = TrayHandle::new();
        let model = TrayModel {
            status: "Board · Default".into(),
            profiles: vec![TrayProfile {
                id: "a".into(),
                name: "Default".into(),
            }],
            active: Some("a".into()),
        };
        handle.set(model.clone());
        handle.set(model.clone());
        assert_eq!(*handle.shared.model(), model);
    }
}
