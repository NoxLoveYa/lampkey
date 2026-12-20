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

/// Callbacks run on the thread that calls [`install`], inside its message loop: keep them short.
pub struct Handlers {
    pub on_usb: Box<dyn Fn(UsbEvent)>,
    /// The session is really ending (log off, shut down, restart); Windows may kill the process right after this
    /// returns, so finish all cleanup inside it.
    pub on_end_session: Box<dyn Fn()>,
}

/// Keeps the notification window alive; dropping it stops the callbacks.
pub struct SystemEvents {
    #[cfg(windows)]
    _window: imp::Window,
}

/// Creates a hidden window on the calling thread. The thread must run a message loop for callbacks to arrive.
/// Only one may exist per thread.
#[cfg(windows)]
pub fn install(handlers: Handlers) -> io::Result<SystemEvents> {
    Ok(SystemEvents {
        _window: imp::Window::new(handlers)?,
    })
}

#[cfg(not(windows))]
pub fn install(_handlers: Handlers) -> io::Result<SystemEvents> {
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

/// Reads the ids out of a USB device interface path such as
/// `\\?\USB#VID_31E3&PID_1400#6&2a1d3b0&0&3#{a5dcbf10-6530-11d2-901f-00c04fb951ed}`.
/// `None` for any other bus or a malformed path.
pub fn parse_usb_path(path: &str) -> Option<UsbId> {
    let mut parts = path.split('#');
    if !parts.next()?.eq_ignore_ascii_case(r"\\?\USB") {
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
    use std::{cell::RefCell, io, mem, ptr};

    use widestring::{U16CStr, U16CString};
    use windows_sys::{
        Win32::{
            Devices::DeviceAndDriverInstallation::{
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
                CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
            },
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::{
                CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE,
                DBT_DEVTYP_DEVICEINTERFACE, DEV_BROADCAST_DEVICEINTERFACE_W, DEV_BROADCAST_HDR,
                DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow, HDEVNOTIFY,
                RegisterClassExW, RegisterDeviceNotificationW, UnregisterDeviceNotification,
                WM_DEVICECHANGE, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSEXW, WS_OVERLAPPED,
            },
        },
        core::GUID,
    };

    use super::{Handlers, UsbEvent, UsbId, parse_usb_path};

    /// `GUID_DEVINTERFACE_USB_DEVICE`: one interface per USB device (not per function of a composite device).
    const USB_DEVICE: GUID = GUID::from_u128(0xA5DCBF10_6530_11D2_901F_00C04FB951ED);
    const CLASS_NAME: &str = "led-setter-system-events";

    thread_local! {
        // The window procedure is a bare function, so the handlers live where it can find them. They run on
        // the thread that created the window, the one pumping its messages.
        static HANDLERS: RefCell<Option<Handlers>> = const { RefCell::new(None) };
    }

    pub struct Window {
        hwnd: HWND,
        notification: HDEVNOTIFY,
    }

    impl Window {
        pub fn new(handlers: Handlers) -> io::Result<Self> {
            if HANDLERS.with(|h| h.borrow().is_some()) {
                return Err(io::Error::other("system events are already installed"));
            }
            let class = U16CString::from_str(CLASS_NAME).expect("no NUL in the class name");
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
            let filter = DEV_BROADCAST_DEVICEINTERFACE_W {
                dbcc_size: mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32,
                dbcc_devicetype: DBT_DEVTYP_DEVICEINTERFACE,
                dbcc_reserved: 0,
                dbcc_classguid: USB_DEVICE,
                dbcc_name: [0],
            };
            // SAFETY: `hwnd` is our window; `filter` is a valid DEV_BROADCAST_DEVICEINTERFACE_W.
            let notification = unsafe {
                RegisterDeviceNotificationW(
                    hwnd,
                    ptr::from_ref(&filter).cast(),
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                )
            };
            if notification.is_null() {
                let error = io::Error::last_os_error();
                // SAFETY: the window was created above on this thread.
                unsafe { DestroyWindow(hwnd) };
                return Err(error);
            }
            HANDLERS.with(|h| *h.borrow_mut() = Some(handlers));
            Ok(Self { hwnd, notification })
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: both handles came from `new` and are released once, on its thread.
            unsafe {
                UnregisterDeviceNotification(self.notification);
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

    /// The USB event in a `WM_DEVICECHANGE`, if it is an arrival or removal of a USB device interface.
    fn usb_event(kind: u32, lparam: LPARAM) -> Option<UsbEvent> {
        if kind != DBT_DEVICEARRIVAL && kind != DBT_DEVICEREMOVECOMPLETE {
            return None;
        }
        let header = lparam as *const DEV_BROADCAST_HDR;
        if header.is_null() {
            return None;
        }
        // SAFETY: for these two events Windows passes a DEV_BROADCAST_HDR; when it says "device interface",
        // the block is a DEV_BROADCAST_DEVICEINTERFACE_W whose name is NUL-terminated inside `dbch_size`.
        let path = unsafe {
            if (*header).dbch_devicetype != DBT_DEVTYP_DEVICEINTERFACE {
                return None;
            }
            let info = lparam as *const DEV_BROADCAST_DEVICEINTERFACE_W;
            U16CStr::from_ptr_str(ptr::addr_of!((*info).dbcc_name).cast::<u16>()).to_string_lossy()
        };
        let id = parse_usb_path(&path)?;
        Some(if kind == DBT_DEVICEARRIVAL {
            UsbEvent::Arrived(id)
        } else {
            UsbEvent::Removed(id)
        })
    }

    pub fn present_usb() -> io::Result<Vec<UsbId>> {
        // The list can grow between the size query and the read: ask again when the buffer was too small.
        for _ in 0..3 {
            let mut len = 0u32;
            // SAFETY: `len` is a valid out pointer; a null device id means every device.
            let cr = unsafe {
                CM_Get_Device_Interface_List_SizeW(
                    &mut len,
                    &USB_DEVICE,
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
                    &USB_DEVICE,
                    ptr::null(),
                    buffer.as_mut_ptr(),
                    len,
                    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
                )
            };
            match cr {
                CR_SUCCESS => return Ok(parse_list(&buffer)),
                CR_BUFFER_SMALL => continue,
                _ => {
                    return Err(io::Error::other(format!(
                        "CM_Get_Device_Interface_List: {cr:#x}"
                    )));
                }
            }
        }
        Err(io::Error::other("the USB device list kept changing"))
    }

    /// A multi-string: paths separated by NUL, ended by an empty one.
    fn parse_list(buffer: &[u16]) -> Vec<UsbId> {
        buffer
            .split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .filter_map(|s| parse_usb_path(&String::from_utf16_lossy(s)))
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn multi_string_is_split_and_foreign_paths_are_skipped() {
            let text = "\\\\?\\USB#VID_31E3&PID_1400#a#{x}\0\\\\?\\HID#VID_0001&PID_0002#b#{x}\0\\\\?\\USB#VID_03EB&PID_FF01#c#{x}\0\0";
            let buffer: Vec<u16> = text.encode_utf16().collect();
            assert_eq!(
                parse_list(&buffer),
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
