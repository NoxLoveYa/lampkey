//! System notifications for the daemon, event-driven on the thread's message loop (the tray's `GetMessageW`):
//! USB arrival and removal, and the end of the Windows session. Nothing polls.

use std::io;

/// Vendor and product id of a USB device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UsbId {
    pub vid: u16,
    pub pid: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbEvent {
    Arrived(UsbId),
    Removed(UsbId),
}

/// Session lock and display power: the daemon stops animating while either holds. And the end of a system sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    SessionLocked,
    SessionUnlocked,
    DisplayOff,
    /// Also as Windows dims a lit display, with no `DisplayOff` before.
    DisplayOn,
    /// The PC slept and is awake again.
    Resumed,
}

/// `WTS_SESSION_LOCK` and `WTS_SESSION_UNLOCK` in the `wParam` of `WM_WTSSESSION_CHANGE`.
#[cfg(any(windows, test))]
fn session_event(wparam: usize) -> Option<PowerEvent> {
    match wparam {
        7 => Some(PowerEvent::SessionLocked),
        8 => Some(PowerEvent::SessionUnlocked),
        _ => None,
    }
}

/// Data of `GUID_CONSOLE_DISPLAY_STATE`: 0 off, 1 on, 2 dimmed (still lit).
#[cfg(any(windows, test))]
fn display_event(state: u32) -> Option<PowerEvent> {
    match state {
        0 => Some(PowerEvent::DisplayOff),
        1 | 2 => Some(PowerEvent::DisplayOn),
        _ => None,
    }
}

/// `PBT_APMRESUMEAUTOMATIC` in the `wParam` of `WM_POWERBROADCAST`: sent once after every system sleep.
#[cfg(any(windows, test))]
fn resume_event(wparam: usize) -> Option<PowerEvent> {
    (wparam == 18).then_some(PowerEvent::Resumed)
}

/// Callbacks run on the thread that calls [`install`], inside its message loop: keep them short.
pub struct Handlers {
    pub on_usb: Box<dyn Fn(UsbEvent)>,
    pub on_power: Box<dyn Fn(PowerEvent)>,
    /// The session is really ending (log off, shut down, restart); Windows may kill the process right after this
    /// returns, so finish all cleanup inside it.
    pub on_end_session: Box<dyn Fn()>,
}

/// Keeps the notification window alive; dropping it stops the callbacks.
pub struct SystemEvents {
    #[cfg(windows)]
    window: imp::Window,
}

impl SystemEvents {
    /// Whether the session is locked right now. `None` when nobody can say: Windows would not send lock
    /// notifications, or does not answer. Asked after those are registered, so no change in between is lost.
    #[cfg(windows)]
    pub fn session_locked(&self) -> Option<bool> {
        self.window.session_locked()
    }

    #[cfg(not(windows))]
    pub fn session_locked(&self) -> Option<bool> {
        None
    }
}

/// Creates a hidden window on the calling thread. The thread must run a message loop for callbacks to arrive.
/// Only one may exist per thread.
#[cfg(windows)]
pub fn install(handlers: Handlers) -> io::Result<SystemEvents> {
    Ok(SystemEvents {
        window: imp::Window::new(handlers)?,
    })
}

#[cfg(not(windows))]
pub fn install(_handlers: Handlers) -> io::Result<SystemEvents> {
    crate::unsupported()
}

/// Only the end of the session, for a process that watches nothing else: the GUI. Otherwise as [`install`], in a
/// window class of its own: the installer finds the daemon by the daemon's.
#[cfg(windows)]
pub fn install_end_session(on_end_session: Box<dyn Fn()>) -> io::Result<SystemEvents> {
    Ok(SystemEvents {
        window: imp::Window::end_session(on_end_session)?,
    })
}

#[cfg(not(windows))]
pub fn install_end_session(_on_end_session: Box<dyn Fn()>) -> io::Result<SystemEvents> {
    crate::unsupported()
}

/// Has Windows end this process after the programs started at the usual level, when the session ends: the daemon, so
/// that its window can still hand it the last edits. Windows ends one program at a time, from the highest shutdown
/// level down (`SetProcessShutdownParameters`), and a process starts at 0x280.
#[cfg(windows)]
pub fn end_after_other_programs() -> io::Result<()> {
    imp::end_after_other_programs()
}

#[cfg(not(windows))]
pub fn end_after_other_programs() -> io::Result<()> {
    crate::unsupported()
}

/// USB devices plugged in right now.
#[cfg(windows)]
pub fn present_usb() -> io::Result<Vec<UsbId>> {
    imp::present_usb()
}

#[cfg(not(windows))]
pub fn present_usb() -> io::Result<Vec<UsbId>> {
    crate::unsupported()
}

#[cfg(windows)]
pub(crate) use imp::{
    display_change, interface_path, on_console, present_interfaces, session_locked,
    unwatch_display, unwatch_session, watch_display, watch_interfaces, watch_session,
};

/// Whether `own`, the session of this process, is `console`, the one attached to the PC's own screen and keyboard
/// (`u32::MAX`: none is right now). A session nobody can name is not.
#[cfg(any(windows, test))]
fn is_console(own: Option<u32>, console: u32) -> bool {
    console != u32::MAX && own == Some(console)
}

/// Reads the ids out of a USB device interface path such as
/// `\\?\USB#VID_31E3&PID_1400#6&2a1d3b0&0&3#{a5dcbf10-6530-11d2-901f-00c04fb951ed}`.
/// `None` for any other bus or a malformed path.
pub fn parse_usb_path(path: &str) -> Option<UsbId> {
    parse_path(path, r"\\?\USB")
}

/// The same for a HID interface path, such as `\\?\HID#VID_31E3&PID_1322&MI_02#8&1f2e3d4&0&0000#{...}`.
pub fn parse_hid_path(path: &str) -> Option<UsbId> {
    parse_path(path, r"\\?\HID")
}

fn parse_path(path: &str, bus: &str) -> Option<UsbId> {
    let mut parts = path.split('#');
    if !parts.next()?.eq_ignore_ascii_case(bus) {
        return None;
    }
    let mut ids = parts.next()?.split('&');
    let vid = hex4(ids.next()?.strip_prefix_ignore_case("VID_")?)?;
    let pid = hex4(ids.next()?.strip_prefix_ignore_case("PID_")?)?;
    Some(UsbId { vid, pid })
}

trait StripPrefixIgnoreCase {
    fn strip_prefix_ignore_case(&self, prefix: &str) -> Option<&str>;
}

impl StripPrefixIgnoreCase for str {
    fn strip_prefix_ignore_case(&self, prefix: &str) -> Option<&str> {
        let head = self.get(..prefix.len())?;
        head.eq_ignore_ascii_case(prefix)
            .then(|| &self[prefix.len()..])
    }
}

fn hex4(text: &str) -> Option<u16> {
    (text.len() == 4 && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u16::from_str_radix(text, 16).ok())
        .flatten()
}

#[cfg(windows)]
mod imp {
    use std::{cell::RefCell, io, mem, ptr, sync::OnceLock};

    use widestring::{U16CStr, U16CString};
    use windows_sys::{
        Win32::{
            Devices::DeviceAndDriverInstallation::{
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
                CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
            },
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            System::{
                Power::{
                    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
                    UnregisterPowerSettingNotification,
                },
                RemoteDesktop::{
                    NOTIFY_FOR_THIS_SESSION, ProcessIdToSessionId, WTS_CURRENT_SERVER_HANDLE,
                    WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTS_SESSIONSTATE_UNLOCK,
                    WTSFreeMemory, WTSGetActiveConsoleSessionId, WTSINFOEXW,
                    WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
                    WTSUnRegisterSessionNotification,
                },
                Threading::{GetCurrentProcessId, SetProcessShutdownParameters},
            },
            UI::WindowsAndMessaging::{
                CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE,
                DBT_DEVTYP_DEVICEINTERFACE, DEV_BROADCAST_DEVICEINTERFACE_W, DEV_BROADCAST_HDR,
                DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow, HDEVNOTIFY,
                PBT_POWERSETTINGCHANGE, RegisterClassExW, RegisterDeviceNotificationW,
                UnregisterDeviceNotification, WM_DEVICECHANGE, WM_ENDSESSION, WM_POWERBROADCAST,
                WM_QUERYENDSESSION, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_OVERLAPPED,
            },
        },
        core::GUID,
    };

    use super::{
        Handlers, PowerEvent, UsbEvent, UsbId, display_event, is_console, parse_usb_path,
        resume_event, session_event,
    };

    /// `GUID_DEVINTERFACE_USB_DEVICE`: one interface per USB device (not per function of a composite device).
    const USB_DEVICE: GUID = GUID::from_u128(0xA5DCBF10_6530_11D2_901F_00C04FB951ED);
    /// `GUID_CONSOLE_DISPLAY_STATE`: sent when the display turns off or on (and once on registering).
    const DISPLAY_STATE: GUID = GUID::from_u128(0x6FE69556_704A_47A0_8F24_C28D936FDA47);
    /// The installer finds the real daemon by this class (unlabelled name); a labelled test daemon gets a suffix.
    /// Both classes keep the old name on purpose: old and new versions and installers must find each other.
    const CLASS_NAME: &str = "led-setter-system-events";
    const GUI_CLASS_NAME: &str = "led-setter-gui-end-session";

    thread_local! {
        // The window procedure is a bare function, so the handlers live where it can find them. They run on
        // the thread that created the window, the one pumping its messages.
        static HANDLERS: RefCell<Option<Handlers>> = const { RefCell::new(None) };
    }

    /// Just under the level every process starts at.
    const LAST_LEVEL: u32 = 0x27F;

    pub fn end_after_other_programs() -> io::Result<()> {
        // SAFETY: takes no pointer.
        if unsafe { SetProcessShutdownParameters(LAST_LEVEL, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub struct Window {
        hwnd: HWND,
        notification: HDEVNOTIFY,
        /// Whether Windows accepted the lock and display registrations. If it refused, the daemon never
        /// pauses, but still works.
        session: bool,
        power: Option<HPOWERNOTIFY>,
    }

    impl Window {
        /// The window alone, with no notification registered: it gets what Windows sends every top-level window.
        fn hidden(name: &str, handlers: Handlers) -> io::Result<Self> {
            if HANDLERS.with(|h| h.borrow().is_some()) {
                return Err(io::Error::other("system events are already installed"));
            }
            let class = U16CString::from_str(crate::instance::scoped(name))
                .expect("no NUL in the class name");
            // SAFETY: a null module name gives this exe's handle.
            let instance = unsafe { GetModuleHandleW(ptr::null()) };
            let wc = WNDCLASSEXW {
                cbSize: mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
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
            // SAFETY: `wc` is fully initialised and `class` outlives the call. Registering twice (after a
            // failed install) fails harmlessly; the CreateWindowExW below then still finds the class.
            unsafe { RegisterClassExW(&wc) };
            // A hidden top-level window, never shown: message-only windows get no WM_ENDSESSION.
            // SAFETY: the class is registered; all other arguments are null or plain values.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    instance,
                    ptr::null(),
                )
            };
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            HANDLERS.with(|h| *h.borrow_mut() = Some(handlers));
            Ok(Self {
                hwnd,
                notification: ptr::null_mut(),
                session: false,
                power: None,
            })
        }

        pub fn end_session(on_end_session: Box<dyn Fn()>) -> io::Result<Self> {
            Self::hidden(
                GUI_CLASS_NAME,
                Handlers {
                    on_usb: Box::new(|_| {}),
                    on_power: Box::new(|_| {}),
                    on_end_session,
                },
            )
        }

        pub fn new(handlers: Handlers) -> io::Result<Self> {
            let mut window = Self::hidden(CLASS_NAME, handlers)?;
            let hwnd = window.hwnd;
            let notification = watch_interfaces(hwnd, USB_DEVICE);
            if notification.is_null() {
                return Err(io::Error::last_os_error());
            }
            // Both registrations may fail (a remote session, an old system): not fatal.
            let session = watch_session(hwnd);
            let power = watch_display(hwnd)
                .inspect_err(|e| log::warn!("no display power notifications: {e}"))
                .ok();
            window.notification = notification;
            window.session = session;
            window.power = power;
            Ok(window)
        }

        pub fn session_locked(&self) -> Option<bool> {
            if self.session { session_locked() } else { None }
        }
    }

    /// Asks for `WM_WTSSESSION_CHANGE` on `hwnd` about this session. `false` when Windows refuses; else the caller
    /// ends it with [`unwatch_session`].
    pub(crate) fn watch_session(hwnd: HWND) -> bool {
        // SAFETY: `hwnd` is the caller's window.
        let ok = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } != 0;
        if !ok {
            log::warn!(
                "no session lock notifications: {}",
                io::Error::last_os_error()
            );
        }
        ok
    }

    pub(crate) fn unwatch_session(hwnd: HWND) {
        // SAFETY: `hwnd` is the caller's window, registered by `watch_session`.
        unsafe { WTSUnRegisterSessionNotification(hwnd) };
    }

    /// Asks for `WM_POWERBROADCAST` on `hwnd` when the display turns off or on; Windows sends the current state right
    /// away. The caller ends it with [`unwatch_display`].
    pub(crate) fn watch_display(hwnd: HWND) -> io::Result<HPOWERNOTIFY> {
        // SAFETY: `hwnd` is the caller's window and `DISPLAY_STATE` a valid GUID; the handle is a window recipient.
        let power = unsafe {
            RegisterPowerSettingNotification(hwnd, &DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE)
        };
        if power == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(power)
    }

    pub(crate) fn unwatch_display(power: HPOWERNOTIFY) {
        // SAFETY: a registration made by `watch_display`, ended once.
        unsafe { UnregisterPowerSettingNotification(power) };
    }

    /// Whether this session is locked right now; `None` when Windows does not say.
    pub(crate) fn session_locked() -> Option<bool> {
        match session_flags() {
            Ok(flags) => locked_by(flags),
            Err(e) => {
                log::warn!("cannot ask whether the session is locked: {e}");
                None
            }
        }
    }

    /// Whether this process's session is the one at the PC's own screen and keyboard: not switched away from, not a
    /// remote one. Unknown: no.
    pub(crate) fn on_console() -> bool {
        // SAFETY: takes no argument.
        let console = unsafe { WTSGetActiveConsoleSessionId() };
        is_console(own_session(), console)
    }

    /// The session of this process. A process never changes its session, so it is asked until Windows has said it.
    fn own_session() -> Option<u32> {
        static OWN: OnceLock<u32> = OnceLock::new();
        if let Some(&own) = OWN.get() {
            return Some(own);
        }
        let mut own = 0;
        // SAFETY: the id of this process and a valid out pointer.
        let known = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut own) } != 0;
        known.then(|| *OWN.get_or_init(|| own))
    }

    /// Asks for `WM_DEVICECHANGE` on `hwnd` about the interfaces of `class`. Null when Windows refuses (the last
    /// OS error says why); else the caller ends it with `UnregisterDeviceNotification`.
    pub(crate) fn watch_interfaces(hwnd: HWND, class: GUID) -> HDEVNOTIFY {
        let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
            dbcc_size: mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
            dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE,
            dbcc_reserved: 0,
            dbcc_classguid: class,
            dbcc_name: [0],
        };
        // SAFETY: `hwnd` is the caller's window; `filter` is a valid DEV_BROADCAST_DEVICEINTERFACE_W.
        unsafe {
            RegisterDeviceNotificationW(
                hwnd,
                ptr::from_ref(&filter).cast(),
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
        }
    }

    /// The `SessionFlags` of this process's session.
    fn session_flags() -> io::Result<i32> {
        let mut buffer = ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: valid out pointers; on success `buffer` holds `len` bytes, freed below.
        let ok = unsafe {
            WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfoEx,
                &mut buffer,
                &mut len,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let info = buffer.cast::<WTSINFOEXW>();
        // SAFETY: the length is checked first; level 1 says the union holds `WTSInfoExLevel1`.
        let flags = unsafe {
            (len as usize >= mem::size_of::<WTSINFOEXW>() && (*info).Level == 1)
                .then(|| (*info).Data.WTSInfoExLevel1.SessionFlags)
        };
        // SAFETY: `buffer` came from WTSQuerySessionInformationW and is freed once.
        unsafe { WTSFreeMemory(buffer.cast()) };
        flags.ok_or_else(|| io::Error::other("unknown session information"))
    }

    fn locked_by(flags: i32) -> Option<bool> {
        match flags as u32 {
            WTS_SESSIONSTATE_LOCK => Some(true),
            WTS_SESSIONSTATE_UNLOCK => Some(false),
            _ => None,
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: every handle came from `new` and is released once, on its thread.
            unsafe {
                if let Some(power) = self.power {
                    unwatch_display(power);
                }
                if self.session {
                    unwatch_session(self.hwnd);
                }
                if !self.notification.is_null() {
                    UnregisterDeviceNotification(self.notification);
                }
                DestroyWindow(self.hwnd);
            }
            HANDLERS.with(|h| *h.borrow_mut() = None);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_DEVICECHANGE => {
                if let Some(event) = usb_event(wparam as u32, lparam) {
                    HANDLERS.with(|h| {
                        if let Some(h) = h.borrow().as_ref() {
                            (h.on_usb)(event);
                        }
                    });
                }
                1 // TRUE: grant the request
            }
            WM_WTSSESSION_CHANGE => {
                if let Some(event) = session_event(wparam) {
                    emit_power(event);
                }
                0
            }
            WM_POWERBROADCAST => {
                if let Some(event) = resume_event(wparam).or_else(|| display_change(wparam, lparam))
                {
                    emit_power(event);
                }
                1 // TRUE
            }
            WM_QUERYENDSESSION => 1, // TRUE: never hold the session up
            WM_ENDSESSION => {
                // wParam FALSE: the shutdown was cancelled after all.
                if wparam != 0 {
                    HANDLERS.with(|h| {
                        if let Some(h) = h.borrow().as_ref() {
                            (h.on_end_session)();
                        }
                    });
                }
                0
            }
            // SAFETY: forwards the arguments this procedure received.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn emit_power(event: PowerEvent) {
        HANDLERS.with(|h| {
            if let Some(h) = h.borrow().as_ref() {
                (h.on_power)(event);
            }
        });
    }

    /// The display event in a `WM_POWERBROADCAST`: the `POWERBROADCAST_SETTING` a `PBT_POWERSETTINGCHANGE` points
    /// to.
    pub(crate) fn display_change(wparam: WPARAM, lparam: LPARAM) -> Option<PowerEvent> {
        let setting = lparam as *const POWERBROADCAST_SETTING;
        if wparam != PBT_POWERSETTINGCHANGE as usize || setting.is_null() {
            return None;
        }
        // SAFETY: for this message Windows passes a POWERBROADCAST_SETTING followed by `DataLength` bytes of
        // data, valid for the call. Read unaligned: the data follows a packed header.
        unsafe {
            let guid = (*setting).PowerSetting;
            let same = guid.data1 == DISPLAY_STATE.data1
                && guid.data2 == DISPLAY_STATE.data2
                && guid.data3 == DISPLAY_STATE.data3
                && guid.data4 == DISPLAY_STATE.data4;
            if !same || (*setting).DataLength != 4 {
                return None;
            }
            let data = ptr::addr_of!((*setting).Data).cast::<u32>();
            display_event(data.read_unaligned())
        }
    }

    /// The USB event in a `WM_DEVICECHANGE`, if it is an arrival or removal of a USB device interface.
    fn usb_event(kind: u32, lparam: LPARAM) -> Option<UsbEvent> {
        let id = parse_usb_path(&interface_path(kind, lparam)?)?;
        Some(if kind == DBT_DEVICEARRIVAL {
            UsbEvent::Arrived(id)
        } else {
            UsbEvent::Removed(id)
        })
    }

    /// The path in a `WM_DEVICECHANGE` for the arrival or removal of a device interface.
    pub(crate) fn interface_path(kind: u32, lparam: LPARAM) -> Option<String> {
        if kind != DBT_DEVICEARRIVAL && kind != DBT_DEVICEREMOVECOMPLETE {
            return None;
        }
        let header = lparam as *const DEV_BROADCAST_HDR;
        if header.is_null() {
            return None;
        }
        // SAFETY: for these two events Windows passes a DEV_BROADCAST_HDR; when it says "device interface",
        // the block is a DEV_BROADCAST_DEVICEINTERFACE_W whose name is NUL-terminated inside `dbch_size`.
        unsafe {
            if (*header).dbch_devicetype != DBT_DEVTYP_DEVICEINTERFACE {
                return None;
            }
            let info = lparam as *const DEV_BROADCAST_DEVICEINTERFACE_W;
            let name = ptr::addr_of!((*info).dbcc_name).cast::<u16>();
            Some(U16CStr::from_ptr_str(name).to_string_lossy())
        }
    }

    pub fn present_usb() -> io::Result<Vec<UsbId>> {
        let paths = present_interfaces(&USB_DEVICE)?;
        Ok(paths.iter().filter_map(|p| parse_usb_path(p)).collect())
    }

    /// The paths of the device interfaces of `class` that are present.
    pub(crate) fn present_interfaces(class: &GUID) -> io::Result<Vec<String>> {
        // The list can grow between the size query and the read: ask again when the buffer was too small.
        for _ in 0..3 {
            let mut len = 0u32;
            // SAFETY: `len` is a valid out pointer; a null device id means every device.
            let cr = unsafe {
                CM_Get_Device_Interface_List_SizeW(
                    &mut len,
                    class,
                    ptr::null(),
                    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
                )
            };
            if cr != CR_SUCCESS {
                return Err(io::Error::other(format!(
                    "CM_Get_Device_Interface_List_Size: {cr:#x}"
                )));
            }
            let mut buffer = vec![0u16; len as usize];
            // SAFETY: `buffer` has `len` u16 slots, as passed.
            let cr = unsafe {
                CM_Get_Device_Interface_ListW(
                    class,
                    ptr::null(),
                    buffer.as_mut_ptr(),
                    len,
                    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
                )
            };
            match cr {
                CR_SUCCESS => return Ok(split_list(&buffer)),
                CR_BUFFER_SMALL => continue,
                _ => {
                    return Err(io::Error::other(format!(
                        "CM_Get_Device_Interface_List: {cr:#x}"
                    )));
                }
            }
        }
        Err(io::Error::other("the device list kept changing"))
    }

    /// A multi-string: paths separated by NUL, ended by an empty one.
    fn split_list(buffer: &[u16]) -> Vec<String> {
        buffer
            .split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn multi_string_is_split_and_foreign_paths_are_skipped() {
            let text = "\\\\?\\USB#VID_31E3&PID_1400#a#{x}\0\\\\?\\HID#VID_0001&PID_0002#b#{x}\0\\\\?\\USB#VID_03EB&PID_FF01#c#{x}\0\0";
            let buffer: Vec<u16> = text.encode_utf16().collect();
            let ids: Vec<UsbId> = split_list(&buffer)
                .iter()
                .filter_map(|p| parse_usb_path(p))
                .collect();
            assert_eq!(
                ids,
                [
                    UsbId {
                        vid: 0x31E3,
                        pid: 0x1400
                    },
                    UsbId {
                        vid: 0x03EB,
                        pid: 0xFF01
                    }
                ]
            );
        }

        #[test]
        fn end_session_runs_its_handler_only_when_the_session_really_ends() {
            use std::{cell::Cell, rc::Rc};
            use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;

            let ended = Rc::new(Cell::new(0));
            let counter = Rc::clone(&ended);
            let window = Window::new(Handlers {
                on_usb: Box::new(|_| {}),
                on_power: Box::new(|_| {}),
                on_end_session: Box::new(move || counter.set(counter.get() + 1)),
            })
            .unwrap();
            // SAFETY: a window of this thread, so the call goes straight to its procedure.
            let send = |msg, wparam| unsafe { SendMessageW(window.hwnd, msg, wparam, 0) };

            assert_eq!(send(WM_QUERYENDSESSION, 0), 1);
            assert_eq!(ended.get(), 0);
            send(WM_ENDSESSION, 0);
            assert_eq!(ended.get(), 0);
            send(WM_ENDSESSION, 1);
            assert_eq!(ended.get(), 1);
        }

        #[test]
        fn the_window_of_the_end_of_the_session_alone_is_not_taken_for_the_daemon() {
            use std::{cell::Cell, rc::Rc};
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, SendMessageW};

            let ended = Rc::new(Cell::new(0));
            let counter = Rc::clone(&ended);
            let window =
                Window::end_session(Box::new(move || counter.set(counter.get() + 1))).unwrap();
            let mut name = [0u16; 128];
            // SAFETY: a window of this thread and a buffer of the length passed.
            let len = unsafe { GetClassNameW(window.hwnd, name.as_mut_ptr(), name.len() as i32) };
            let name = String::from_utf16_lossy(&name[..len as usize]);
            assert!(name.starts_with(GUI_CLASS_NAME) && !name.starts_with(CLASS_NAME));
            // SAFETY: a window of this thread.
            unsafe { SendMessageW(window.hwnd, WM_ENDSESSION, 1, 0) };
            assert_eq!(ended.get(), 1);
        }

        #[test]
        fn only_a_session_said_to_be_unlocked_counts_as_unlocked() {
            assert_eq!(locked_by(1), Some(false));
            assert_eq!(locked_by(0), Some(true));
            assert_eq!(locked_by(-1), None, "unknown");
            // Whatever the runner's session is, the question itself is answered.
            session_flags().unwrap();
        }

        #[test]
        fn the_usb_list_can_be_read() {
            // Any machine has at least a root hub; the point is that the call chain works.
            present_usb().unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_and_display_codes_map_to_power_events() {
        assert_eq!(session_event(7), Some(PowerEvent::SessionLocked));
        assert_eq!(session_event(8), Some(PowerEvent::SessionUnlocked));
        assert_eq!(session_event(1), None, "console connect is not a lock");
        assert_eq!(display_event(0), Some(PowerEvent::DisplayOff));
        assert_eq!(display_event(1), Some(PowerEvent::DisplayOn));
        assert_eq!(
            display_event(2),
            Some(PowerEvent::DisplayOn),
            "dimmed is lit"
        );
        assert_eq!(display_event(3), None);
        assert_eq!(resume_event(18), Some(PowerEvent::Resumed));
        assert_eq!(
            resume_event(7),
            None,
            "the second notice of the same resume"
        );
    }

    #[test]
    fn only_a_session_known_to_be_the_consoles_counts() {
        assert!(is_console(Some(1), 1));
        assert!(!is_console(Some(1), 2), "switched away, or a remote one");
        assert!(!is_console(None, 1), "own session unknown");
        assert!(!is_console(None, u32::MAX));
        assert!(!is_console(Some(u32::MAX), u32::MAX), "no console");
    }

    #[test]
    fn usb_path_gives_vid_and_pid() {
        let id = parse_usb_path(
            r"\\?\USB#VID_31E3&PID_1400#6&2a1d3b0&0&3#{a5dcbf10-6530-11d2-901f-00c04fb951ed}",
        );
        assert_eq!(
            id,
            Some(UsbId {
                vid: 0x31E3,
                pid: 0x1400
            })
        );
    }

    #[test]
    fn case_and_extra_fields_do_not_matter() {
        let id = parse_usb_path(r"\\?\usb#vid_03eb&pid_ff01&mi_00#x#{g}");
        assert_eq!(
            id,
            Some(UsbId {
                vid: 0x03EB,
                pid: 0xFF01
            })
        );
    }

    #[test]
    fn a_hid_path_gives_the_ids_of_its_board() {
        let id = UsbId {
            vid: 0x31E3,
            pid: 0x1322,
        };
        let path = r"\\?\HID#VID_31E3&PID_1322&MI_02&Col01#8&1f2e&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(parse_hid_path(path), Some(id));
        assert_eq!(parse_usb_path(path), None);
        assert_eq!(parse_hid_path(r"\\?\HID#{00001812}_Dev_VID&02046d#x"), None);
    }

    #[test]
    fn other_buses_and_malformed_paths_are_refused() {
        for bad in [
            r"\\?\HID#VID_31E3&PID_1400#x#{g}",
            r"\\?\USB#ROOT_HUB30#x#{g}",
            r"\\?\USB#VID_31E&PID_1400#x#{g}",
            r"\\?\USB#VID_31E3&PIDX_1400#x#{g}",
            r"\\?\USB#VID_ZZZZ&PID_1400#x#{g}",
            r"\\?\USB#VID_31E3",
            "",
            "USB",
            "\u{e9}\u{e9}\u{e9}\u{e9}#VID_31E3&PID_1400",
        ] {
            assert_eq!(parse_usb_path(bad), None, "{bad:?}");
        }
    }
}
