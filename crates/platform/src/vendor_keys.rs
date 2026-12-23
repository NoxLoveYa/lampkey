//! The keys a keyboard reports on a HID interface of its vendor (`led_core::KeyInterface`). UIPI does not cover it,
//! so they arrive while a window with administrator rights has the focus, when Raw Input brings nothing.
//!
//! The interface is opened to read only and shared, so the vendor's own programs keep working, and **nothing is ever
//! written to it**. One thread per open board waits for reports (no polling: it sleeps while no key moves) and passes
//! on only the keys that went down or up.

use led_core::{KeyId, KeyInterface, provider::UsbMatch};

/// The boards with a key interface, and how each is read.
pub type Interfaces = Vec<(&'static [UsbMatch], KeyInterface)>;

/// The key for a usage of the HID keyboard page: what Raw Input reports for it, by way of Windows' scan codes.
pub fn key_from_usage(usage: u8) -> Option<KeyId> {
    use KeyId::*;
    const LETTERS: [KeyId; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyId; 10] = [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    ];
    const FUNCTION: [KeyId; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    const NUMPAD: [KeyId; 10] = [
        Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9, Numpad0,
    ];
    Some(match usage {
        0x04..=0x1D => LETTERS[usize::from(usage - 0x04)],
        0x1E..=0x27 => DIGITS[usize::from(usage - 0x1E)],
        0x28 => Enter,
        0x29 => Escape,
        0x2A => Backspace,
        0x2B => Tab,
        0x2C => Space,
        0x2D => Minus,
        0x2E => Equal,
        0x2F => BracketLeft,
        0x30 => BracketRight,
        // `0x32` is the ISO key next to Enter.
        0x31 | 0x32 => Backslash,
        0x33 => Semicolon,
        0x34 => Quote,
        0x35 => Backquote,
        0x36 => Comma,
        0x37 => Period,
        0x38 => Slash,
        0x39 => CapsLock,
        0x3A..=0x45 => FUNCTION[usize::from(usage - 0x3A)],
        0x46 => PrintScreen,
        0x47 => ScrollLock,
        0x48 => Pause,
        0x49 => Insert,
        0x4A => Home,
        0x4B => PageUp,
        0x4C => Delete,
        0x4D => End,
        0x4E => PageDown,
        0x4F => ArrowRight,
        0x50 => ArrowLeft,
        0x51 => ArrowDown,
        0x52 => ArrowUp,
        0x53 => NumLock,
        0x54 => NumpadDivide,
        0x55 => NumpadMultiply,
        0x56 => NumpadSubtract,
        0x57 => NumpadAdd,
        0x58 => NumpadEnter,
        0x59..=0x62 => NUMPAD[usize::from(usage - 0x59)],
        0x63 => NumpadDecimal,
        0x64 => IntlBackslash,
        0x65 => ContextMenu,
        0x87 => IntlRo,
        0x88 => KanaMode,
        0x89 => IntlYen,
        0x8A => Convert,
        0x8B => NonConvert,
        0xE0 => ControlLeft,
        0xE1 => ShiftLeft,
        0xE2 => AltLeft,
        0xE3 => MetaLeft,
        0xE4 => ControlRight,
        0xE5 => ShiftRight,
        0xE6 => AltRight,
        0xE7 => MetaRight,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::raw_input::key_from_scan;

    #[test]
    fn usages_give_the_keys_raw_input_gives() {
        let by_scan = |code, e0| key_from_scan(code, e0, false, 0);
        // `(usage, scan code, E0)` as Windows translates them.
        for (usage, code, e0) in [
            (0x04, 0x1E, false),
            (0x1D, 0x2C, false),
            (0x27, 0x0B, false),
            (0x31, 0x2B, false),
            (0x32, 0x2B, false),
            (0x45, 0x58, false),
            (0x4F, 0x4D, true),
            (0x52, 0x48, true),
            (0x58, 0x1C, true),
            (0x59, 0x4F, false),
            (0x60, 0x48, false),
            (0x62, 0x52, false),
            (0x64, 0x56, false),
            (0x89, 0x7D, false),
            (0xE4, 0x1D, true),
            (0xE7, 0x5C, true),
        ] {
            assert_eq!(key_from_usage(usage), by_scan(code, e0), "usage {usage:#x}");
        }
        // And over all of them: the same set of keys, but for the media keys, which are no usages of this page.
        let mut scanned: BTreeSet<KeyId> = (0..=0xFF)
            .flat_map(|code| [by_scan(code, false), by_scan(code, true)])
            .flatten()
            .collect();
        scanned.insert(KeyId::Pause);
        let used: BTreeSet<KeyId> = (0..=u8::MAX).filter_map(key_from_usage).collect();
        assert!(used.is_subset(&scanned));
        use KeyId::*;
        assert_eq!(
            scanned.difference(&used).copied().collect::<BTreeSet<_>>(),
            BTreeSet::from([
                MediaPlayPause,
                MediaStop,
                MediaTrackNext,
                MediaTrackPrevious,
                AudioVolumeMute,
                AudioVolumeUp,
                AudioVolumeDown,
            ])
        );
    }
}

#[cfg(windows)]
pub(crate) mod imp {
    use std::{
        io, mem,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr,
        sync::Arc,
        thread::{self, JoinHandle},
    };

    use led_core::Usages;
    use widestring::U16CString;
    use windows_sys::Win32::{
        Devices::HumanInterfaceDevice::{
            GUID_DEVINTERFACE_HID, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData,
            HidD_GetPreparsedData, HidP_GetCaps,
        },
        Foundation::{ERROR_IO_PENDING, GENERIC_READ, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            ReadFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
        },
    };

    use super::Interfaces;
    use crate::system_events::{self, UsbId, parse_hid_path};

    /// What a reader tells its owner, on the reader's thread.
    pub enum Report {
        Key {
            usage: u8,
            down: bool,
        },
        /// The read failed with this OS error; the thread ends.
        Lost(i32),
    }

    /// The open interfaces.
    #[derive(Default)]
    pub struct Boards {
        interfaces: Interfaces,
        open: Vec<Open>,
        /// Paths not to try again until they are plugged in anew or all were closed: no retry loop.
        failed: Vec<String>,
        next_id: u32,
    }

    struct Open {
        id: u32,
        path: String,
        _reader: Reader,
    }

    /// What [`Boards::sync`] changed.
    #[derive(Default)]
    pub struct Changes {
        pub opened: Vec<(u32, UsbId)>,
        pub closed: Vec<u32>,
    }

    impl Boards {
        pub fn new(interfaces: Interfaces) -> Self {
            Self {
                interfaces,
                ..Self::default()
            }
        }

        /// The path was plugged in: it is worth a new try.
        pub fn arrived(&mut self, path: &str) {
            self.failed.retain(|p| !p.eq_ignore_ascii_case(path));
        }

        /// The read of `id` failed. `false`: it was closed already.
        pub fn lost(&mut self, id: u32) -> bool {
            let Some(at) = self.open.iter().position(|o| o.id == id) else {
                return false;
            };
            self.failed.push(self.open.remove(at).path);
            true
        }

        /// Ends every reader.
        pub fn close(&mut self) {
            self.open.clear();
            self.failed.clear();
        }

        /// Makes what is open match what is plugged in. `report` makes the callback of a new reader from its id.
        pub fn sync<F: Fn(Report) + Send + 'static>(
            &mut self,
            report: impl Fn(u32) -> F,
        ) -> Changes {
            let mut changes = Changes::default();
            if self.interfaces.is_empty() {
                return changes;
            }
            let present = match system_events::present_interfaces(&GUID_DEVINTERFACE_HID) {
                Ok(present) => present,
                Err(e) => {
                    log::warn!("cannot list the HID devices: {e}");
                    return changes;
                }
            };
            let there = |path: &str| present.iter().any(|p| p.eq_ignore_ascii_case(path));
            self.open.retain(|o| {
                let keep = there(&o.path);
                if !keep {
                    changes.closed.push(o.id);
                }
                keep
            });
            self.failed.retain(|p| there(p));
            for path in &present {
                let known = self.open.iter().any(|o| o.path.eq_ignore_ascii_case(path))
                    || self.failed.iter().any(|p| p.eq_ignore_ascii_case(path));
                let Some(usb) = parse_hid_path(path).filter(|_| !known) else {
                    continue;
                };
                let Some(&(_, interface)) = self
                    .interfaces
                    .iter()
                    .find(|(ids, _)| ids.iter().any(|m| m.matches(usb.vid, usb.pid)))
                else {
                    continue;
                };
                let id = self.next_id;
                let started = open(path, interface.usage_page).and_then(|found| match found {
                    Some((file, len)) => {
                        Reader::start(file, len, interface.keys_down, report(id)).map(Some)
                    }
                    None => Ok(None), // another collection of the board
                });
                match started {
                    Ok(Some(reader)) => {
                        log::debug!(
                            "reading the key interface of {:04x}:{:04x}",
                            usb.vid,
                            usb.pid
                        );
                        self.next_id = self.next_id.wrapping_add(1);
                        changes.opened.push((id, usb));
                        self.open.push(Open {
                            id,
                            path: path.clone(),
                            _reader: reader,
                        });
                    }
                    Ok(None) => {}
                    Err(e) => {
                        log::warn!(
                            "cannot open a HID interface of {:04x}:{:04x}, its keys come from Raw Input: {e}",
                            usb.vid,
                            usb.pid
                        );
                        self.failed.push(path.clone());
                    }
                }
            }
            changes
        }
    }

    fn create_file(path: &U16CString, access: u32, flags: u32) -> io::Result<OwnedHandle> {
        // SAFETY: `path` is NUL-terminated; null security attributes and template are allowed.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                flags,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a new handle that nothing else owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// Opens `path` to read, with the length of its input reports, when its usage page is `usage_page`.
    fn open(path: &str, usage_page: u16) -> io::Result<Option<(OwnedHandle, usize)>> {
        let path = U16CString::from_str(path).map_err(io::Error::other)?;
        // No access rights: enough to ask what the collection is, also for a keyboard one.
        let query = create_file(&path, 0, 0)?;
        let mut data = 0;
        // SAFETY: an open HID handle and a valid out pointer.
        if unsafe { HidD_GetPreparsedData(query.as_raw_handle(), &mut data) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: HIDP_CAPS is plain numbers; zero is a valid value.
        let mut caps: HIDP_CAPS = unsafe { mem::zeroed() };
        // SAFETY: `data` came from HidD_GetPreparsedData and is freed once, after its last use.
        let status = unsafe {
            let status = HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
            status
        };
        if status != HIDP_STATUS_SUCCESS {
            return Err(io::Error::other("cannot read the HID capabilities"));
        }
        if caps.UsagePage != usage_page || caps.InputReportByteLength == 0 {
            return Ok(None);
        }
        let file = create_file(&path, GENERIC_READ, FILE_FLAG_OVERLAPPED)?;
        Ok(Some((file, usize::from(caps.InputReportByteLength))))
    }

    fn event() -> io::Result<OwnedHandle> {
        // SAFETY: a manual-reset, unsignalled, unnamed event with default security.
        let handle = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a new handle that nothing else owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    /// The thread that reads one interface. Dropping it ends the thread at once and closes the device.
    pub struct Reader {
        stop: Arc<OwnedHandle>,
        thread: Option<JoinHandle<()>>,
    }

    impl Reader {
        /// `file` must be open for overlapped reads; `len` is the longest report.
        pub fn start(
            file: OwnedHandle,
            len: usize,
            keys_down: fn(&[u8], Usages) -> Option<Usages>,
            report: impl Fn(Report) + Send + 'static,
        ) -> io::Result<Self> {
            let stop = Arc::new(event()?);
            let ready = event()?;
            let thread = thread::Builder::new()
                .name("led-setter-keys".into())
                .spawn({
                    let stop = Arc::clone(&stop);
                    move || {
                        if let Err(e) = read(&file, &stop, &ready, len, keys_down, &report) {
                            report(Report::Lost(e.raw_os_error().unwrap_or(0)));
                        }
                    }
                })?;
            Ok(Self {
                stop,
                thread: Some(thread),
            })
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            // SAFETY: the event is open as long as `self.stop`.
            unsafe { SetEvent(self.stop.as_raw_handle()) };
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// Reads until `stop` is signalled (`Ok`) or a read fails.
    fn read(
        file: &OwnedHandle,
        stop: &OwnedHandle,
        ready: &OwnedHandle,
        len: usize,
        keys_down: fn(&[u8], Usages) -> Option<Usages>,
        report: &impl Fn(Report),
    ) -> io::Result<()> {
        let mut buffer = vec![0u8; len];
        let mut last = Usages::default();
        let file = file.as_raw_handle();
        // `stop` first: it wins when both are signalled.
        let handles = [stop.as_raw_handle(), ready.as_raw_handle()];
        loop {
            // SAFETY: OVERLAPPED is plain data; zero is a valid value.
            let mut overlapped: OVERLAPPED = unsafe { mem::zeroed() };
            overlapped.hEvent = ready.as_raw_handle();
            let mut read = 0u32;
            // SAFETY: `buffer` and `overlapped` live until the read is over: both ways out of the wait below end it
            // with GetOverlappedResult. ReadFile resets the event first.
            let done = unsafe {
                ReadFile(
                    file,
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                    ptr::null_mut(),
                    &mut overlapped,
                )
            };
            if done == 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(error);
                }
            }
            // SAFETY: two open event handles.
            let woke = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
            if woke != WAIT_OBJECT_0 + 1 {
                let failed = io::Error::last_os_error();
                // SAFETY: as above; waits until the cancelled read has let go of the buffer.
                unsafe {
                    CancelIoEx(file, &overlapped);
                    GetOverlappedResult(file, &overlapped, &mut read, 1);
                }
                return if woke == WAIT_OBJECT_0 {
                    Ok(())
                } else {
                    Err(failed)
                };
            }
            // SAFETY: the event says the read is over.
            if unsafe { GetOverlappedResult(file, &overlapped, &mut read, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let report_read = buffer.get(..read as usize);
            let Some(keys) = report_read.and_then(|bytes| keys_down(bytes, last)) else {
                continue;
            };
            // Most reports differ only in travel.
            if keys != last {
                for (usage, down) in last.changes(keys) {
                    report(Report::Key { usage, down });
                }
                last = keys;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::{fs::File, io::Write, sync::mpsc, time::Duration};

        use windows_sys::Win32::{
            Storage::FileSystem::PIPE_ACCESS_OUTBOUND,
            System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT},
        };

        use super::*;

        /// Byte 1 is the usage that is down, 0 for none.
        fn one_key(report: &[u8], _: Usages) -> Option<Usages> {
            let mut keys = Usages::default();
            if report[1] != 0 {
                keys.insert(report[1]);
            }
            Some(keys)
        }

        /// A pipe stands in for the device: an overlapped read end and a write end.
        fn pipe(name: &str) -> (File, OwnedHandle) {
            let path = format!(r"\\.\pipe\led-setter-test-{name}-{}", std::process::id());
            let path = U16CString::from_str(path).unwrap();
            // SAFETY: `path` is NUL-terminated; default security.
            let server = unsafe {
                CreateNamedPipeW(
                    path.as_ptr(),
                    PIPE_ACCESS_OUTBOUND,
                    PIPE_TYPE_BYTE | PIPE_WAIT,
                    1,
                    64,
                    64,
                    0,
                    ptr::null(),
                )
            };
            assert_ne!(server, INVALID_HANDLE_VALUE);
            let client = create_file(&path, GENERIC_READ, FILE_FLAG_OVERLAPPED).unwrap();
            // SAFETY: a new handle that nothing else owns.
            (unsafe { File::from_raw_handle(server) }, client)
        }

        #[test]
        fn changes_are_reported_a_drop_ends_a_waiting_read_and_a_failed_one_is_told() {
            let wait = Duration::from_secs(30);
            let start = |name: &str| {
                let (server, client) = pipe(name);
                let (tx, rx) = mpsc::channel();
                let reader = Reader::start(client, 2, one_key, move |r| {
                    let _ = tx.send(match r {
                        Report::Key { usage, down } => Some((usage, down)),
                        Report::Lost(_) => None,
                    });
                })
                .unwrap();
                (server, reader, rx)
            };

            let (mut device, reader, seen) = start("stop");
            device.write_all(&[0, 4]).unwrap();
            assert_eq!(seen.recv_timeout(wait), Ok(Some((4, true))));
            device.write_all(&[0, 4]).unwrap(); // the same keys: nothing
            device.write_all(&[0, 0]).unwrap();
            assert_eq!(seen.recv_timeout(wait), Ok(Some((4, false))));
            drop(reader); // joins the thread, which waits in a read
            assert!(seen.recv_timeout(wait).is_err(), "no loss is told");

            let (device, _reader, seen) = start("lost");
            drop(device);
            assert_eq!(seen.recv_timeout(wait), Ok(None));
        }
    }
}
