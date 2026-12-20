//! Tray icon and menu. Owns the main thread's message loop, which blocks in `GetMessageW` (no polling).
//!
//! The menu is: a disabled status line, one "Install <vendor> support…" item per keyboard SDK that is missing (and
//! "Don't ask again" beside them), `Profiles` (a submenu with one check item per profile, the active one checked),
//! `Open`, `Start with Windows`, `Quit`. The status line, the install items and the profile list come from a
//! [`TrayModel`] that any thread may replace through a [`TrayHandle`]; the main thread redraws when a message from a
//! hidden window tells it so. [`TrayHandle::notify`] shows a one-off notification the same way.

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
    /// An "Install <vendor> support…" item, or a click on its notification (the provider id from
    /// [`TrayInstall::provider`] or [`Notice::provider`]).
    Install(String),
    /// "Don't ask again" was chosen.
    DontAskInstall,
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

/// A menu item that starts the install of one vendor SDK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayInstall {
    /// Provider id, sent back in [`TrayCommand::Install`].
    pub provider: String,
    /// Item text, such as "Install Wooting support…".
    pub label: String,
}

/// What the tray shows besides its fixed items.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayModel {
    /// First menu line (disabled) and the tooltip, such as "Wooting 60HE+ · Gaming". Empty: the config's tooltip.
    pub status: String,
    pub profiles: Vec<TrayProfile>,
    /// Id of the profile to check.
    pub active: Option<String>,
    /// Install items, shown right under the status line.
    pub installs: Vec<TrayInstall>,
    /// Show the "Don't ask again" item next to the install items.
    pub dont_ask: bool,
}

/// A notification balloon. A click on it is [`TrayCommand::Install`] for `provider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub provider: String,
    pub title: String,
    pub text: String,
}

#[derive(Default)]
struct Shared {
    model: Mutex<TrayModel>,
    /// Notifications waiting for the tray thread to show them.
    notices: Mutex<Vec<Notice>>,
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

    /// Shows a notification balloon. Before [`run`] starts it waits and shows when the loop runs.
    pub fn notify(&self, notice: Notice) {
        self.shared
            .notices
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(notice);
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
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_STATE, NIIF_INFO, NIM_ADD, NIM_DELETE,
                NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NIS_HIDDEN,
                NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                HWND_MESSAGE, LoadIconW, MSG, PostMessageW, RegisterClassExW, TranslateMessage,
                WM_APP, WNDCLASSEXW,
            },
        },
    };

    use super::{Notice, Shared, TrayCommand, TrayConfig, TrayModel};

    /// Icon resource id set by `winresource` in app/build.rs.
    const ICON_RESOURCE: u16 = 1;
    const CONTROL_CLASS: &str = "led-setter-tray-control";
    const WM_REFRESH: u32 = WM_APP + 1;
    /// What the shell sends the control window about the notification icon.
    const WM_NOTICE: u32 = WM_APP + 2;
    /// `uID` of the notification icon, which is separate from (and hidden beside) the tray icon.
    const NOTICE_ICON_ID: u32 = 1;
    /// Menu id prefix of the profile items; the rest is the profile id.
    const PROFILE_PREFIX: &str = "profile:";
    /// Menu id prefix of the install items; the rest is the provider id.
    const INSTALL_PREFIX: &str = "install:";
    const DONT_ASK_ID: &str = "dont-ask-install";
    /// Where the install items start in the menu: right under the status line.
    const INSTALL_POSITION: usize = 1;

    type OnCommand = Box<dyn Fn(TrayCommand) -> bool>;

    struct State {
        on_command: OnCommand,
        shared: Arc<Shared>,
        fallback_tooltip: &'static str,
        menu: Menu,
        open: MenuId,
        quit: MenuId,
        autostart: CheckMenuItem,
        status: MenuItem,
        profiles: Submenu,
        items: Vec<(String, CheckMenuItem)>,
        /// The install items in the menu, and whether "Don't ask again" follows them.
        installs: Vec<(String, MenuItem)>,
        dont_ask: MenuItem,
        dont_ask_shown: bool,
        /// The provider of the notification on screen: what a click on it installs.
        notice_for: Option<String>,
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
            } else if let Some(provider) = id.0.strip_prefix(INSTALL_PREFIX) {
                (st.on_command)(TrayCommand::Install(provider.to_owned()));
            } else if id.0 == DONT_ASK_ID {
                (st.on_command)(TrayCommand::DontAskInstall);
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
            self.sync_installs(&model);
            self.shown = Some(model);
        }

        /// Puts the install items (and "Don't ask again") under the status line when they differ from the menu.
        fn sync_installs(&mut self, model: &TrayModel) {
            let same = self.installs.len() == model.installs.len()
                && self
                    .installs
                    .iter()
                    .zip(&model.installs)
                    .all(|((provider, _), i)| *provider == i.provider)
                && self.dont_ask_shown == model.dont_ask;
            if same {
                for ((_, item), i) in self.installs.iter().zip(&model.installs) {
                    item.set_text(&i.label);
                }
                return;
            }
            for (_, item) in self.installs.drain(..) {
                if let Err(e) = self.menu.remove(&item) {
                    log::debug!("cannot remove an install menu item: {e}");
                }
            }
            if self.dont_ask_shown
                && let Err(e) = self.menu.remove(&self.dont_ask)
            {
                log::debug!("cannot remove the don't-ask menu item: {e}");
            }
            let mut position = INSTALL_POSITION;
            for i in &model.installs {
                let item = MenuItem::with_id(
                    MenuId::new(format!("{INSTALL_PREFIX}{}", i.provider)),
                    &i.label,
                    true,
                    None,
                );
                if let Err(e) = self.menu.insert(&item, position) {
                    log::debug!("cannot add an install menu item: {e}");
                }
                position += 1;
                self.installs.push((i.provider.clone(), item));
            }
            self.dont_ask_shown = model.dont_ask;
            if model.dont_ask
                && let Err(e) = self.menu.insert(&self.dont_ask, position)
            {
                log::debug!("cannot add the don't-ask menu item: {e}");
            }
        }
    }

    /// Copies `text` into a fixed UTF-16 field of a `NOTIFYICONDATAW`, cut to fit with a closing NUL.
    fn fill(field: &mut [u16], text: &str) {
        let room = field.len() - 1;
        for (slot, unit) in field.iter_mut().zip(text.encode_utf16().take(room)) {
            *slot = unit;
        }
    }

    fn notice_icon(hwnd: HWND) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is plain data; all-zero is a valid empty value.
        let mut data: NOTIFYICONDATAW = unsafe { mem::zeroed() };
        data.cbSize = mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = NOTICE_ICON_ID;
        data
    }

    fn remove_notice_icon(hwnd: HWND) {
        let data = notice_icon(hwnd);
        // SAFETY: `data` is initialised; deleting an icon that is not there fails harmlessly.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
    }

    /// Shows `notice` as a balloon from a hidden notification icon of the control window, so the tray shows no
    /// second icon. The shell tells the control window about a click or the end of the balloon (`WM_NOTICE`).
    fn show_notice(hwnd: HWND, notice: &Notice) {
        remove_notice_icon(hwnd);
        let mut data = notice_icon(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_STATE | NIF_ICON | NIF_INFO;
        data.uCallbackMessage = WM_NOTICE;
        data.dwState = NIS_HIDDEN;
        data.dwStateMask = NIS_HIDDEN;
        data.dwInfoFlags = NIIF_INFO;
        // SAFETY: a null module name gives this exe's handle; the resource id is passed as a pointer value the way
        // `MAKEINTRESOURCE` does. A missing icon leaves a null handle, which the shell accepts.
        data.hIcon = unsafe {
            LoadIconW(
                GetModuleHandleW(ptr::null()),
                usize::from(ICON_RESOURCE) as *const u16,
            )
        };
        fill(&mut data.szInfoTitle, &notice.title);
        fill(&mut data.szInfo, &notice.text);
        // SAFETY: `data` is fully initialised and outlives the call.
        if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
            log::warn!("cannot show the notification {:?}", notice.title);
            return;
        }
        with_state_mut(|st| st.notice_for = Some(notice.provider.clone()));
    }

    fn with_state_mut(f: impl FnOnce(&mut State)) {
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                f(state);
            }
        });
    }

    /// Shows what [`super::TrayHandle::notify`] queued. Only the newest is shown: a balloon replaces the one before.
    fn show_notices(hwnd: HWND, shared: &Shared) {
        let notices =
            std::mem::take(&mut *shared.notices.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(last) = notices.last() {
            show_notice(hwnd, last);
        }
    }

    /// The shell's word about the notification: a click starts the install, the end of the balloon removes the icon.
    fn on_notice(hwnd: HWND, code: u32) {
        if code == NIN_BALLOONUSERCLICK {
            let provider =
                STATE.with(|s| s.borrow_mut().as_mut().and_then(|st| st.notice_for.take()));
            if let Some(provider) = provider {
                with_state(|st| {
                    (st.on_command)(TrayCommand::Install(provider));
                });
            }
        }
        if matches!(
            code,
            NIN_BALLOONUSERCLICK | NIN_BALLOONTIMEOUT | NIN_BALLOONHIDE
        ) {
            remove_notice_icon(hwnd);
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
            let shared = STATE.with(|s| s.borrow().as_ref().map(|st| Arc::clone(&st.shared)));
            if let Some(shared) = shared {
                show_notices(hwnd, &shared);
            }
            return 0;
        }
        if msg == WM_NOTICE {
            on_notice(hwnd, (lparam as u32) & 0xFFFF);
            return 0;
        }
        // SAFETY: forwards the arguments this procedure received.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    /// A message-only window whose only job is to be posted to from other threads.
    fn control_window() -> io::Result<HWND> {
        let class = U16CString::from_str(crate::instance::scoped(CONTROL_CLASS))
            .expect("no NUL in the class name");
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
                menu: menu.clone(),
                open: open.id().clone(),
                quit: quit.id().clone(),
                autostart,
                status,
                profiles,
                items: Vec::new(),
                installs: Vec::new(),
                dont_ask: MenuItem::with_id(
                    MenuId::new(DONT_ASK_ID),
                    "Don't ask again",
                    true,
                    None,
                ),
                dont_ask_shown: false,
                notice_for: None,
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
        show_notices(control, &shared);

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
        remove_notice_icon(control);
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
            installs: vec![TrayInstall {
                provider: "wooting-rgb".into(),
                label: "Install Wooting support\u{2026}".into(),
            }],
            dont_ask: true,
        };
        handle.set(model.clone());
        handle.set(model.clone());
        assert_eq!(*handle.shared.model(), model);
    }

    #[test]
    fn notices_wait_in_order_until_the_tray_shows_them() {
        let handle = TrayHandle::new();
        let notice = |provider: &str| Notice {
            provider: provider.into(),
            title: "t".into(),
            text: "x".into(),
        };
        handle.notify(notice("a"));
        handle.notify(notice("b"));
        let queued = std::mem::take(&mut *handle.shared.notices.lock().unwrap());
        assert_eq!(queued, [notice("a"), notice("b")]);
    }
}
