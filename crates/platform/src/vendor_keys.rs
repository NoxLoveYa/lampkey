//! The keys a keyboard reports on a HID interface of its vendor (`led_core::KeyInterface`). UIPI does not cover it,
//! so they arrive while a window with administrator rights has the focus, when Raw Input brings nothing.
//!
//! The interface is opened to read only and shared, so the vendor's own programs keep working, and **nothing is ever
//! written to it** (`vendor_ask` asks its questions on another one). One thread per open board waits for reports (no
//! polling: it sleeps while no key moves) and passes on only the keys that went down or up, each with its matrix place,
//! and, while the owner wants them, the places where the key lock or a plain key was newly pressed. A change its owner
//! could not take is told again until it is.
//!
//! The reader asks, as soon as it has a report with a change, whether its owner may use it: one made at a UAC prompt
//! or a lock screen must not be handled later, when the user is back. A reader that was told no is done.
//!
//! A new reader passes on no press before the board has said that no key is down: a key still held from a password
//! typed where nothing may listen would be taken for a new press. Once it has, it tells its owner that it is ready: the
//! next press is one it passes on. A press of the key lock waits in the same way, on its own, for the board to say that
//! no lock key is held.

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

    /// `(usage, scan code, E0)` of every key, as Windows translates them. Pause has no scan code of its own.
    #[rustfmt::skip]
    const SCANS: &[(u8, u16, bool)] = &[
        // A to Z
        (0x04, 0x1E, false), (0x05, 0x30, false), (0x06, 0x2E, false), (0x07, 0x20, false), (0x08, 0x12, false),
        (0x09, 0x21, false), (0x0A, 0x22, false), (0x0B, 0x23, false), (0x0C, 0x17, false), (0x0D, 0x24, false),
        (0x0E, 0x25, false), (0x0F, 0x26, false), (0x10, 0x32, false), (0x11, 0x31, false), (0x12, 0x18, false),
        (0x13, 0x19, false), (0x14, 0x10, false), (0x15, 0x13, false), (0x16, 0x1F, false), (0x17, 0x14, false),
        (0x18, 0x16, false), (0x19, 0x2F, false), (0x1A, 0x11, false), (0x1B, 0x2D, false), (0x1C, 0x15, false),
        (0x1D, 0x2C, false),
        // 1 to 9 and 0
        (0x1E, 0x02, false), (0x1F, 0x03, false), (0x20, 0x04, false), (0x21, 0x05, false), (0x22, 0x06, false),
        (0x23, 0x07, false), (0x24, 0x08, false), (0x25, 0x09, false), (0x26, 0x0A, false), (0x27, 0x0B, false),
        // Enter, Escape, Backspace, Tab, Space and the punctuation
        (0x28, 0x1C, false), (0x29, 0x01, false), (0x2A, 0x0E, false), (0x2B, 0x0F, false), (0x2C, 0x39, false),
        (0x2D, 0x0C, false), (0x2E, 0x0D, false), (0x2F, 0x1A, false), (0x30, 0x1B, false), (0x31, 0x2B, false),
        (0x32, 0x2B, false), (0x33, 0x27, false), (0x34, 0x28, false), (0x35, 0x29, false), (0x36, 0x33, false),
        (0x37, 0x34, false), (0x38, 0x35, false), (0x39, 0x3A, false),
        // F1 to F12
        (0x3A, 0x3B, false), (0x3B, 0x3C, false), (0x3C, 0x3D, false), (0x3D, 0x3E, false), (0x3E, 0x3F, false),
        (0x3F, 0x40, false), (0x40, 0x41, false), (0x41, 0x42, false), (0x42, 0x43, false), (0x43, 0x44, false),
        (0x44, 0x57, false), (0x45, 0x58, false),
        // PrintScreen, ScrollLock, the navigation block and the arrows
        (0x46, 0x37, true), (0x47, 0x46, false), (0x49, 0x52, true), (0x4A, 0x47, true), (0x4B, 0x49, true),
        (0x4C, 0x53, true), (0x4D, 0x4F, true), (0x4E, 0x51, true), (0x4F, 0x4D, true), (0x50, 0x4B, true),
        (0x51, 0x50, true), (0x52, 0x48, true),
        // The numpad
        (0x53, 0x45, false), (0x54, 0x35, true), (0x55, 0x37, false), (0x56, 0x4A, false), (0x57, 0x4E, false),
        (0x58, 0x1C, true), (0x59, 0x4F, false), (0x5A, 0x50, false), (0x5B, 0x51, false), (0x5C, 0x4B, false),
        (0x5D, 0x4C, false), (0x5E, 0x4D, false), (0x5F, 0x47, false), (0x60, 0x48, false), (0x61, 0x49, false),
        (0x62, 0x52, false), (0x63, 0x53, false),
        // The ISO and menu keys, the Japanese ones
        (0x64, 0x56, false), (0x65, 0x5D, true), (0x87, 0x73, false), (0x88, 0x70, false), (0x89, 0x7D, false),
        (0x8A, 0x79, false), (0x8B, 0x7B, false),
        // The modifiers
        (0xE0, 0x1D, false), (0xE1, 0x2A, false), (0xE2, 0x38, false), (0xE3, 0x5B, true), (0xE4, 0x1D, true),
        (0xE5, 0x36, false), (0xE6, 0x38, true), (0xE7, 0x5C, true),
    ];

    #[test]
    fn usages_give_the_keys_raw_input_gives() {
        let by_scan = |code, e0| key_from_scan(code, e0, false, 0);
        const PAUSE: u8 = 0x48;
        for usage in 0..=u8::MAX {
            let expected = if usage == PAUSE {
                Some(KeyId::Pause)
            } else {
                let scan = SCANS.iter().find(|s| s.0 == usage);
                scan.map(|&(_, code, e0)| by_scan(code, e0).expect("a key"))
            };
            assert_eq!(key_from_usage(usage), expected, "usage {usage:#x}");
        }
        // No key of a scan code lacks a usage, but for the media keys, which are no usages of this page.
        let mut scanned: BTreeSet<KeyId> = (0..=0xFF)
            .flat_map(|code| [by_scan(code, false), by_scan(code, true)])
            .flatten()
            .collect();
        scanned.insert(KeyId::Pause);
        let used: BTreeSet<KeyId> = (0..=u8::MAX).filter_map(key_from_usage).collect();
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
        sync::{
            Arc, OnceLock,
            atomic::{AtomicBool, AtomicU64, Ordering},
        },
        thread::{self, JoinHandle},
    };

    use led_core::{Cells, KeyInterface, Usages};
    use widestring::U16CString;
    use windows_sys::Win32::{
        Devices::HumanInterfaceDevice::{
            GUID_DEVINTERFACE_HID, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FlushQueue,
            HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps,
        },
        Foundation::{
            ERROR_DEVICE_NOT_CONNECTED, ERROR_IO_PENDING, GENERIC_READ, INVALID_HANDLE_VALUE,
            WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            ReadFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::{
                CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
            },
        },
    };

    use super::Interfaces;
    use crate::{
        key_locks::KeyLocks,
        system_events::{self, UsbId, parse_hid_path},
    };

    /// The wait before a change nobody took is told again.
    const RETRY_MS: u32 = 20;

    /// How often a path is opened or read without success before it is left alone until it is plugged in again.
    pub const MAX_TRIES: u32 = 5;

    /// The paths of the HID interfaces present right now.
    pub fn present_hid() -> io::Result<Vec<String>> {
        system_events::present_interfaces(&GUID_DEVINTERFACE_HID)
    }

    /// [`open_device`], or a test's stand-in.
    pub type Opener = fn(&str, u16) -> io::Result<Option<(OwnedHandle, usize)>>;

    /// A device that is just being unplugged is no news.
    pub fn failure_level(error: &io::Error) -> log::Level {
        if error.raw_os_error() == Some(ERROR_DEVICE_NOT_CONNECTED as i32) {
            log::Level::Debug
        } else {
            log::Level::Warn
        }
    }

    /// The log line for a read that failed; `first`: the first failure of its path, the one worth reading.
    pub fn log_lost(first: bool, error: i32) {
        let error = io::Error::from_raw_os_error(error);
        let level = if first {
            failure_level(&error)
        } else {
            log::Level::Debug
        };
        log::log!(
            level,
            "cannot read the key interface of a keyboard, its keys come from Raw Input: {error}"
        );
    }

    /// A press on a board, by its matrix place.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Stroke {
        /// The board's key lock turned the key there off, or on again.
        Lock((u8, u8)),
        /// The key there went down as a plain key.
        Typed((u8, u8)),
    }

    /// Which time round the presses that say something of the key locks are wanted, if they are: the owner sets it, and
    /// its readers gather none otherwise.
    #[derive(Debug, Clone, Default)]
    pub struct LockRound(Arc<AtomicU64>);

    impl LockRound {
        pub fn set(&self, round: Option<u32>) {
            let stored = round.map_or(0, |round| u64::from(round) + 1);
            self.0.store(stored, Ordering::SeqCst);
        }

        fn get(&self) -> Option<u32> {
            let stored = self.0.load(Ordering::SeqCst);
            stored.checked_sub(1).map(|round| round as u32)
        }
    }

    /// What the owner asks its readers to tell besides the plain keys. They drop the rest as they read it.
    #[derive(Debug, Clone, Default)]
    pub struct Wanted {
        pub locks: LockRound,
        /// A held `Fn`, told as the usage [`Usages::FN`].
        pub fn_held: Arc<AtomicBool>,
        /// That a key which switches the profile was let go.
        pub profile: Arc<AtomicBool>,
    }

    /// What a reader tells its owner, on the reader's thread. The owner answers whether it took it.
    #[derive(Debug, Clone, Copy)]
    pub enum Report {
        /// A plain key at the matrix place `at` went down or up; the usage [`Usages::FN`] is `Fn`, which has no place
        /// here.
        Key { usage: u8, at: (u8, u8), down: bool },
        /// A press that says something of the board's key lock, and the [`LockRound`] it was made in.
        Board(Stroke, u32),
        /// A key that switches the board's profile was let go. Which one is not said.
        Profile,
        /// The board has said that no plain key is down: from now on each press is told. Told once, before any.
        Ready,
        /// The read failed with this OS error; the thread ends.
        Lost(i32),
        /// A change was read while it may not be used. It is dropped and the thread ends.
        Refused,
    }

    /// What each board has locked, by its USB ids.
    pub type Locked = Vec<((u16, u16), Cells)>;

    /// The open interfaces.
    #[derive(Default)]
    pub struct Boards {
        interfaces: Interfaces,
        open: Vec<Open>,
        /// Paths that did not work, until they are plugged in anew or a reader of theirs that had not failed is
        /// closed.
        failed: Vec<Failed>,
        next_id: u32,
        /// What the boards' key locks have off. It stays while a board's reader is shut, not once it is unplugged.
        pub locks: KeyLocks,
        /// What the readers are asked to tell.
        pub wanted: Wanted,
    }

    struct Failed {
        path: String,
        tries: u32,
        /// Not to be tried: until [`Boards::retry`], and for good after [`MAX_TRIES`].
        waiting: bool,
    }

    struct Open {
        id: u32,
        path: String,
        reader: Reader,
        /// Whether its `Fn` is held, as the owner last took it. It ends with the reader.
        fn_held: bool,
    }

    /// What [`Boards::sync`] changed.
    #[derive(Default)]
    pub struct Changes {
        /// Each new reader's id and the path it reads.
        pub opened: Vec<(u32, String)>,
        pub closed: Vec<u32>,
    }

    impl Boards {
        pub fn new(interfaces: Interfaces) -> Self {
            Self {
                interfaces,
                ..Self::default()
            }
        }

        /// Whether `path` is a HID interface of one of these boards.
        pub fn concerns(&self, path: &str) -> bool {
            parse_hid_path(path).is_some_and(|usb| self.interface_of(usb).is_some())
        }

        fn interface_of(&self, usb: UsbId) -> Option<KeyInterface> {
            self.interfaces
                .iter()
                .find(|(ids, _)| ids.iter().any(|m| m.matches(usb.vid, usb.pid)))
                .map(|&(_, interface)| interface)
        }

        /// The path was plugged in: it is worth a new try.
        pub fn arrived(&mut self, path: &str) {
            self.failed.retain(|f| !f.path.eq_ignore_ascii_case(path));
        }

        /// The interfaces are about to be opened again after having been shut (resume, unlock, the desktop is
        /// back): what did not work gets one more try. No retry loop: only this asks for one.
        pub fn retry(&mut self) {
            for failed in &mut self.failed {
                failed.waiting = failed.tries >= MAX_TRIES;
            }
        }

        /// `path` did not work. `true` the first time, the one worth a log line.
        fn fail(&mut self, path: String) -> bool {
            let known = |f: &&mut Failed| f.path.eq_ignore_ascii_case(&path);
            if let Some(failed) = self.failed.iter_mut().find(known) {
                failed.tries += 1;
                failed.waiting = true;
                return false;
            }
            self.failed.push(Failed {
                path,
                tries: 1,
                waiting: true,
            });
            true
        }

        /// The path was unplugged, also when it is back already: its reader is dead. Returns that reader's id.
        pub fn removed(&mut self, path: &str) -> Option<u32> {
            self.arrived(path);
            self.locks.retain(|p| !p.eq_ignore_ascii_case(path));
            let at = self
                .open
                .iter()
                .position(|o| o.path.eq_ignore_ascii_case(path))?;
            Some(self.open.remove(at).id)
        }

        /// The read of `id` failed. `None`: it was closed already. `Some(true)`: the first failure of its path.
        pub fn lost(&mut self, id: u32) -> Option<bool> {
            let at = self.open.iter().position(|o| o.id == id)?;
            let path = self.open.remove(at).path;
            Some(self.fail(path))
        }

        /// Takes `stroke` of the reader `id`. When it changes what its board has locked: the board's USB ids and the
        /// place.
        pub fn stroke(&mut self, id: u32, stroke: Stroke) -> Option<((u16, u16), (u8, u8))> {
            let path = &self.open.iter().find(|o| o.id == id)?.path;
            let usb = parse_hid_path(path)?;
            let (at, changed) = match stroke {
                Stroke::Lock(at) => {
                    self.locks.turn(path, at);
                    (at, true)
                }
                Stroke::Typed(at) => (at, self.locks.typed(path, at)),
            };
            changed.then_some(((usb.vid, usb.pid), at))
        }

        /// Each board that is there, by its USB ids, with what it has locked.
        pub fn locked(&self) -> Locked {
            let board = |(path, cells)| {
                let usb = parse_hid_path(path)?;
                Some(((usb.vid, usb.pid), cells))
            };
            self.locks.iter().filter_map(board).collect()
        }

        /// The reader `id` says whether `Fn` is held on its board.
        pub fn hold_fn(&mut self, id: u32, held: bool) {
            if let Some(open) = self.open.iter_mut().find(|o| o.id == id) {
                open.fn_held = held;
            }
        }

        /// No board's `Fn` counts as held any more.
        pub fn release_fn(&mut self) {
            self.open.iter_mut().for_each(|o| o.fn_held = false);
        }

        /// The boards whose `Fn` is held, by their USB ids.
        pub fn fn_held(&self) -> Vec<(u16, u16)> {
            let held = self.open.iter().filter(|o| o.fn_held);
            held.filter_map(|o| parse_hid_path(&o.path))
                .map(|usb| (usb.vid, usb.pid))
                .collect()
        }

        /// Forgets the locks of boards that are gone, for a removal that no notice may tell of.
        pub fn forget_gone(&mut self, present: fn() -> io::Result<Vec<String>>) {
            if let Ok(present) = present() {
                let there = |path: &str| present.iter().any(|p| p.eq_ignore_ascii_case(path));
                self.locks.retain(there);
            }
        }

        /// The USB ids of the board whose reader `id` is, while that is open.
        pub fn usb_of(&self, id: u32) -> Option<(u16, u16)> {
            let open = self.open.iter().find(|o| o.id == id)?;
            parse_hid_path(&open.path).map(|usb| (usb.vid, usb.pid))
        }

        /// Whether `id` is open.
        pub fn holds(&self, id: u32) -> bool {
            self.open.iter().any(|o| o.id == id)
        }

        /// Ends every reader. Returns their ids. A path whose read had not failed has worked: its failures are
        /// forgotten. A failed one counts, also while its [`Report::Lost`] is still on the way.
        pub fn close(&mut self) -> Vec<u32> {
            let mut closed = Vec::new();
            for Open {
                id, path, reader, ..
            } in mem::take(&mut self.open)
            {
                match reader.end() {
                    Some(error) => log_lost(self.fail(path), error),
                    None => self.arrived(&path),
                }
                closed.push(id);
            }
            closed
        }

        #[cfg(test)]
        pub fn ids(&self) -> Vec<u32> {
            self.open.iter().map(|o| o.id).collect()
        }

        /// Makes what is open match what `present` says is plugged in. A new reader uses what it reads only while
        /// `allowed` says so, asked on its thread; `report` makes its callback from its id.
        pub fn sync<F: Fn(Report) -> bool + Send + 'static>(
            &mut self,
            present: fn() -> io::Result<Vec<String>>,
            open: Opener,
            allowed: impl Fn() -> bool + Clone + Send + 'static,
            report: impl Fn(u32) -> F,
        ) -> Changes {
            let mut changes = Changes::default();
            if self.interfaces.is_empty() {
                return changes;
            }
            let present = match present() {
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
            self.failed.retain(|f| there(&f.path));
            self.locks.retain(there);
            for path in &present {
                let waits = |f: &Failed| f.waiting && f.path.eq_ignore_ascii_case(path);
                let known = self.open.iter().any(|o| o.path.eq_ignore_ascii_case(path))
                    || self.failed.iter().any(waits);
                let Some(usb) = parse_hid_path(path).filter(|_| !known) else {
                    continue;
                };
                let Some(interface) = self.interface_of(usb) else {
                    continue;
                };
                let id = self.next_id;
                let started = open(path, interface.usage_page).and_then(|found| match found {
                    Some((file, len)) => {
                        let (keys_down, allowed) = (interface.keys_down, allowed.clone());
                        let wanted = self.wanted.clone();
                        Reader::start(file, len, keys_down, allowed, wanted, report(id)).map(Some)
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
                        self.locks.add(path);
                        changes.opened.push((id, path.clone()));
                        self.open.push(Open {
                            id,
                            path: path.clone(),
                            reader,
                            fn_held: false,
                        });
                    }
                    Ok(None) => {}
                    Err(e) => {
                        let level = if self.fail(path.clone()) {
                            failure_level(&e)
                        } else {
                            log::Level::Debug
                        };
                        log::log!(
                            level,
                            "cannot open the key interface of {:04x}:{:04x}, its keys come from Raw Input: {e}",
                            usb.vid,
                            usb.pid
                        );
                    }
                }
            }
            changes
        }
    }

    pub fn create_file(path: &U16CString, access: u32, flags: u32) -> io::Result<OwnedHandle> {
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

    /// Opens `path` to read, with the length of its input reports, when its usage page is `usage_page`. An error
    /// is one of that collection; what cannot even be asked about is taken for another one.
    pub fn open_device(path: &str, usage_page: u16) -> io::Result<Option<(OwnedHandle, usize)>> {
        let path = U16CString::from_str(path).map_err(io::Error::other)?;
        let len = match report_length(&path, usage_page) {
            Ok(Some(len)) => len,
            Ok(None) => return Ok(None),
            Err(e) => {
                log::debug!("cannot ask what a HID collection is: {e}");
                return Ok(None);
            }
        };
        let file = create_file(&path, GENERIC_READ, FILE_FLAG_OVERLAPPED)?;
        // Nothing the driver may hold from before now is read: it could be from a time when nobody may listen. This
        // empties the queue of this handle in Windows; nothing goes to the keyboard.
        // SAFETY: an open HID handle.
        if unsafe { HidD_FlushQueue(file.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some((file, len)))
    }

    /// The length of the input reports of the collection at `path`, when its usage page is `usage_page`.
    fn report_length(path: &U16CString, usage_page: u16) -> io::Result<Option<usize>> {
        let caps = capabilities(path)?;
        let found = caps.UsagePage == usage_page && caps.InputReportByteLength != 0;
        Ok(found.then(|| usize::from(caps.InputReportByteLength)))
    }

    /// What the HID collection at `path` is.
    pub fn capabilities(path: &U16CString) -> io::Result<HIDP_CAPS> {
        // No access rights: enough to ask what the collection is, also for a keyboard one.
        let query = create_file(path, 0, 0)?;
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
        Ok(caps)
    }

    pub fn event() -> io::Result<OwnedHandle> {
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
        /// The OS error of its read, once one has failed.
        failed: Arc<OnceLock<i32>>,
    }

    impl Reader {
        /// `file` must be open for overlapped reads; `len` is the longest report. `allowed` is asked on the new
        /// thread about each change as soon as it is read. `wanted`: what is told besides the plain keys.
        pub fn start(
            file: OwnedHandle,
            len: usize,
            keys_down: fn(&[u8], Usages) -> Option<Usages>,
            allowed: impl Fn() -> bool + Send + 'static,
            wanted: Wanted,
            report: impl Fn(Report) -> bool + Send + 'static,
        ) -> io::Result<Self> {
            let stop = Arc::new(event()?);
            let ready = event()?;
            let failed = Arc::new(OnceLock::new());
            let thread = thread::Builder::new().name("lampkey-keys".into()).spawn({
                let stop = Arc::clone(&stop);
                let failed = Arc::clone(&failed);
                move || {
                    let events = [&*stop, &ready];
                    let ended = read(&file, events, len, keys_down, &allowed, &wanted, &report);
                    let end = match ended {
                        Ok(End::Stopped) => return,
                        Ok(End::Refused) => Report::Refused,
                        Err(e) => {
                            let error = e.raw_os_error().unwrap_or(0);
                            // Kept before it is told: the owner may close the reader before it has heard.
                            let _ = failed.set(error);
                            Report::Lost(error)
                        }
                    };
                    // Untold, the keys of this board would stay down.
                    // SAFETY: the event is open as long as `stop`.
                    while !report(end)
                        && unsafe { WaitForSingleObject(stop.as_raw_handle(), RETRY_MS) }
                            == WAIT_TIMEOUT
                    {}
                }
            })?;
            Ok(Self {
                stop,
                thread: Some(thread),
                failed,
            })
        }

        /// Ends the reader and gives the OS error its read had failed with, if it had.
        pub fn end(mut self) -> Option<i32> {
            self.join();
            self.failed.get().copied()
        }

        fn join(&mut self) {
            // SAFETY: the event is open as long as `self.stop`.
            unsafe { SetEvent(self.stop.as_raw_handle()) };
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            self.join();
        }
    }

    /// The presses of the key lock and of keys that the owner has not taken yet, by place: apart from the keys down,
    /// which are told as they are now, as these must arrive although their key is up again. For each place, in this
    /// order: that a plain key typed there, so it was not locked then, and that the lock has turned it since.
    #[derive(Default)]
    struct Untold {
        /// The [`LockRound`] they were made in.
        round: u32,
        typed: Cells,
        /// The places turned an odd number of times: twice is as it was.
        turns: Cells,
    }

    impl Untold {
        /// Adds the presses of one report: of the key lock (`turns`) and of plain keys (`typed`).
        fn add(&mut self, round: u32, turns: Cells, typed: Cells) {
            if round != self.round {
                *self = Self {
                    round,
                    ..Self::default()
                };
            }
            self.typed = self.typed.union(typed);
            self.turns = self.turns.xor(turns).minus(typed);
        }
    }

    /// Tells the owner what differs between `told`, what it has taken so far, and `now`, then what is `untold`, unless
    /// that is no longer `wanted`, and that the profile was `switched`. `false`: it did not take a change, which stays
    /// to be told, as do the ones after it.
    fn tell(
        told: &mut Usages,
        now: Usages,
        untold: &mut Untold,
        switched: &mut bool,
        wanted: Option<u32>,
        report: &impl Fn(Report) -> bool,
    ) -> bool {
        for (at, usage, down) in told.changes(now) {
            if !report(Report::Key { usage, at, down }) {
                return false;
            }
            if down {
                told.press(at, usage);
            } else {
                told.release(at);
            }
        }
        if told.fn_held != now.fn_held {
            let (usage, at, down) = (Usages::FN, (0, 0), now.fn_held);
            if !report(Report::Key { usage, at, down }) {
                return false;
            }
            told.fn_held = down;
        }
        if wanted != Some(untold.round) {
            *untold = Untold::default();
        }
        for at in untold.typed.iter() {
            if !report(Report::Board(Stroke::Typed(at), untold.round)) {
                return false;
            }
            untold.typed.remove(at);
        }
        for at in untold.turns.iter() {
            if !report(Report::Board(Stroke::Lock(at), untold.round)) {
                return false;
            }
            untold.turns.remove(at);
        }
        if *switched {
            if !report(Report::Profile) {
                return false;
            }
            *switched = false;
        }
        true
    }

    /// Why [`read`] ended, short of a failed read.
    enum End {
        /// `stop` was signalled.
        Stopped,
        /// A change may not be used.
        Refused,
    }

    /// Whether `report` says that no key is down, that `Fn` is not and that no lock key is, each whatever was down
    /// before it and each on its own. One with no room for more keys does not say so: what it does not name stays down.
    fn says_up(
        report: &[u8],
        keys_down: fn(&[u8], Usages) -> Option<Usages>,
    ) -> (bool, bool, bool) {
        let mut all = Usages::default();
        all.fn_held = true;
        for at in (0..8).flat_map(|row| (0..32).map(move |col| (row, col))) {
            all.press(at, 1);
            all.locks.insert(at);
        }
        let Some(after) = keys_down(report, all) else {
            return (false, false, false);
        };
        (
            after.cells().is_empty(),
            !after.fn_held,
            after.locks.is_empty(),
        )
    }

    /// Reads until `stop` is signalled, a change is not `allowed` or a read fails.
    fn read(
        file: &OwnedHandle,
        [stop, ready]: [&OwnedHandle; 2],
        len: usize,
        keys_down: fn(&[u8], Usages) -> Option<Usages>,
        allowed: &impl Fn() -> bool,
        wanted: &Wanted,
        report: &impl Fn(Report) -> bool,
    ) -> io::Result<End> {
        let round = &wanted.locks;
        let mut buffer = vec![0u8; len];
        // The keys and lock keys down as the board last said, and the keys as the owner has taken them.
        let mut last = Usages::default();
        let mut told = Usages::default();
        let mut untold = Untold::default();
        // A profile key was let go and the owner has yet to hear it.
        let mut switched = false;
        // Whether the board has said that no key is down, that `Fn` is not and that no lock key is. Until then one it
        // names may be held since before the reader was there: it is not passed on, and no press of the lock counted.
        // Each waits for its own, so a held `Fn` or lock key holds back no plain key.
        let (mut keys_ready, mut fn_ready, mut locks_ready) = (false, false, false);
        // Whether the owner has taken the word of the first.
        let mut said_ready = false;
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
            // Most reports differ only in travel: then nothing is told. While the owner is behind, it is told again,
            // whether or not another report comes.
            let woke = loop {
                if keys_ready && !said_ready {
                    said_ready = report(Report::Ready);
                }
                // No press goes before that word.
                let all_told = (said_ready || !keys_ready)
                    && tell(
                        &mut told,
                        last,
                        &mut untold,
                        &mut switched,
                        round.get(),
                        report,
                    );
                let wait = if all_told { INFINITE } else { RETRY_MS };
                // SAFETY: two open event handles.
                let woke = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait) };
                if woke != WAIT_TIMEOUT {
                    break woke;
                }
            };
            if woke != WAIT_OBJECT_0 + 1 {
                let failed = io::Error::last_os_error();
                // SAFETY: as above; waits until the cancelled read has let go of the buffer.
                unsafe {
                    CancelIoEx(file, &overlapped);
                    GetOverlappedResult(file, &overlapped, &mut read, 1);
                }
                return if woke == WAIT_OBJECT_0 {
                    Ok(End::Stopped)
                } else {
                    Err(failed)
                };
            }
            // SAFETY: the event says the read is over.
            if unsafe { GetOverlappedResult(file, &overlapped, &mut read, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let Some(bytes) = buffer.get(..read as usize) else {
                continue;
            };
            let Some(mut keys) = keys_down(bytes, last) else {
                continue;
            };
            if !(keys_ready && fn_ready && locks_ready) {
                let (keys_up, fn_up, locks_up) = says_up(bytes, keys_down);
                keys_ready |= keys_up;
                fn_ready |= fn_up;
                locks_ready |= locks_up;
            }
            // A held `Fn` that nobody wants is no key: it is told to none and wakes nothing.
            let fn_held = fn_ready && keys.fn_held && wanted.fn_held.load(Ordering::SeqCst);
            if !keys_ready {
                // The lock keys held are still noted, or letting `Fn` go would make one look like a plain key; the
                // profile keys, as one let go says the profile may have changed whenever it went down.
                let (locks, profiles) = (keys.locks, keys.profiles);
                keys = Usages::default();
                (keys.locks, keys.profiles) = (locks, profiles);
            }
            keys.fn_held = fn_held;
            let pressed = round.get().map(|round| {
                let turns = if locks_ready {
                    keys.locks.minus(last.locks)
                } else {
                    Cells::default()
                };
                // The lock's own key, still down once `Fn` was let go, is no new press.
                let typed = keys.cells().minus(last.cells()).minus(last.locks);
                (round, turns, typed)
            });
            // A profile is taken as its key comes up, also while others are still held.
            let let_go = wanted.profile.load(Ordering::SeqCst)
                && !last.profiles.minus(keys.profiles).is_empty();
            // Asked now, not only when it is handled. Reports that change nothing are never used, so for them (a
            // key's travel, many times a second) Windows is not asked.
            let used = last.changes(keys).next().is_some()
                || last.fn_held != keys.fn_held
                || let_go
                || pressed.is_some_and(|(_, turns, typed)| !turns.union(typed).is_empty());
            if used && !allowed() {
                return Ok(End::Refused);
            }
            if let Some((round, turns, typed)) = pressed {
                untold.add(round, turns, typed);
            }
            switched |= let_go;
            last = keys;
        }
    }

    #[cfg(test)]
    pub(crate) mod tests {
        use std::{
            fs::File,
            io::Write,
            sync::{
                atomic::{AtomicBool, AtomicU32, Ordering},
                mpsc,
            },
            time::Duration,
        };

        use windows_sys::Win32::{
            Storage::FileSystem::PIPE_ACCESS_OUTBOUND,
            System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT},
        };

        use super::*;

        /// The key locks are wanted, for the first time round.
        fn wanted() -> Wanted {
            let wanted = Wanted::default();
            wanted.locks.set(Some(1));
            wanted
        }

        /// The key with `usage` is down, at the place that has its number; `Fn` has none.
        fn put(keys: &mut Usages, usage: u8) {
            if usage == Usages::FN {
                keys.fn_held = true;
            } else if usage != 0 {
                keys.press((usage >> 5, usage & 0x1F), usage);
            }
        }

        /// Byte 1 is the usage that is down, 0 for none.
        pub(crate) fn one_key(report: &[u8], _: Usages) -> Option<Usages> {
            let mut keys = Usages::default();
            put(&mut keys, report[1]);
            Some(keys)
        }

        /// A pipe stands in for the device: an overlapped read end and a write end.
        pub(crate) fn pipe() -> (File, OwnedHandle) {
            static PIPES: AtomicU32 = AtomicU32::new(0);
            let n = PIPES.fetch_add(1, Ordering::Relaxed);
            let path = format!(r"\\.\pipe\lampkey-test-{}-{n}", std::process::id());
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
            let start = || {
                let (server, client) = pipe();
                let (tx, rx) = mpsc::channel();
                let reader = Reader::start(
                    client,
                    2,
                    one_key,
                    || true,
                    wanted(),
                    move |r| match r {
                        Report::Key { usage, down, .. } => tx.send(Some((usage, down))).is_ok(),
                        // That a plain key typed at its place, for the key locks.
                        Report::Board(..) | Report::Profile | Report::Ready => true,
                        Report::Lost(_) | Report::Refused => tx.send(None).is_ok(),
                    },
                )
                .unwrap();
                (server, reader, rx)
            };

            let (mut device, reader, seen) = start();
            device.write_all(&[0, 0]).unwrap(); // no key is down
            device.write_all(&[0, 4]).unwrap();
            assert_eq!(seen.recv_timeout(wait), Ok(Some((4, true))));
            device.write_all(&[0, 4]).unwrap(); // the same keys: nothing
            device.write_all(&[0, 0]).unwrap();
            assert_eq!(seen.recv_timeout(wait), Ok(Some((4, false))));
            drop(reader); // joins the thread, which waits in a read
            assert!(seen.recv_timeout(wait).is_err(), "no loss is told");

            let (device, _reader, seen) = start();
            drop(device);
            assert_eq!(seen.recv_timeout(wait), Ok(None));
        }

        #[test]
        fn a_release_or_a_loss_the_owner_could_not_take_is_told_again() {
            let wait = Duration::from_secs(30);
            let (mut device, client) = pipe();
            let (tx, rx) = mpsc::channel();
            let (releases, losses) = (AtomicU32::new(0), AtomicU32::new(0));
            // The first release and the first loss are not taken, as when a message queue is full.
            let _reader = Reader::start(
                client,
                2,
                one_key,
                || true,
                wanted(),
                move |r| {
                    let (told, tries) = match r {
                        Report::Key {
                            usage, down: true, ..
                        } => return tx.send(Some(usage)).is_ok(),
                        Report::Key { .. } => (Some(0), &releases),
                        Report::Board(..) | Report::Profile | Report::Ready => return true,
                        Report::Lost(_) | Report::Refused => (None, &losses),
                    };
                    tries.fetch_add(1, Ordering::Relaxed) > 0 && tx.send(told).is_ok()
                },
            )
            .unwrap();
            device.write_all(&[0, 0]).unwrap();
            device.write_all(&[0, 4]).unwrap();
            assert_eq!(rx.recv_timeout(wait), Ok(Some(4)));
            device.write_all(&[0, 0]).unwrap(); // the board says no more
            assert_eq!(rx.recv_timeout(wait), Ok(Some(0)), "the release");
            drop(device);
            assert_eq!(rx.recv_timeout(wait), Ok(None), "the loss");
        }

        /// Where the keys of [`lock_keys`] sit that no lock is about.
        const ELSEWHERE: (u8, u8) = (7, 31);

        /// Byte 1 holds the lock keys down, one bit for each of the places `(0, 0)` to `(0, 7)`; a usage in byte 0.
        /// The plain key with usage 1 sits at `(0, 0)`, the one with usage 2 at `(0, 1)`, the others at
        /// [`ELSEWHERE`].
        fn lock_keys(report: &[u8], _: Usages) -> Option<Usages> {
            let mut keys = Usages::default();
            match report[0] {
                0 => {}
                usage @ (1 | 2) => keys.press((0, usage - 1), usage),
                usage => keys.press(ELSEWHERE, usage),
            }
            (0..8)
                .filter(|col| report[1] & (1 << col) != 0)
                .for_each(|col| keys.locks.insert((0, col)));
            Some(keys)
        }

        #[test]
        fn two_lock_keys_held_are_each_told_once_also_when_both_are_up_again_before_they_could_be()
        {
            let wait = Duration::from_secs(30);
            let (mut device, client) = pipe();
            let (tx, rx) = mpsc::channel();
            // As when the owner's queue is full: presses of the lock are not taken while this is closed.
            let open = Arc::new(AtomicBool::new(false));
            let taken = Arc::clone(&open);
            let _reader = Reader::start(
                client,
                2,
                lock_keys,
                || true,
                wanted(),
                move |r| match r {
                    Report::Board(Stroke::Typed(ELSEWHERE), _) => true,
                    Report::Board(stroke, _) => {
                        taken.load(Ordering::SeqCst) && tx.send(Ok(stroke)).is_ok()
                    }
                    Report::Key { usage, down, .. } => tx.send(Err((usage, down))).is_ok(),
                    Report::Profile | Report::Ready | Report::Lost(_) | Report::Refused => true,
                },
            )
            .unwrap();
            device.write_all(&[0, 0]).unwrap(); // all up
            device.write_all(&[0, 0b001]).unwrap();
            device.write_all(&[0, 0b101]).unwrap(); // a second one while the first is held
            device.write_all(&[0, 0b100]).unwrap(); // the first let go: no new press
            device.write_all(&[0, 0]).unwrap();
            // A key's change is taken: once it is here, all before it has been read.
            device.write_all(&[4, 0]).unwrap();
            assert_eq!(rx.recv_timeout(wait), Ok(Err((4, true))));
            open.store(true, Ordering::SeqCst);
            assert_eq!(rx.recv_timeout(wait), Ok(Ok(Stroke::Lock((0, 0)))));
            assert_eq!(rx.recv_timeout(wait), Ok(Ok(Stroke::Lock((0, 2)))));
            // Nothing more of them: the next word is of the next report.
            device.write_all(&[0, 0]).unwrap();
            assert_eq!(rx.recv_timeout(wait), Ok(Err((4, false))));

            // Unlocked, typed on and locked again while nothing could be taken: the key was on when it typed, so it
            // is off now, whatever the owner thought of it before.
            open.store(false, Ordering::SeqCst);
            for report in [[0, 0b001], [0, 0], [1, 0], [0, 0], [0, 0b001], [0, 0]] {
                device.write_all(&report).unwrap();
            }
            device.write_all(&[4, 0]).unwrap();
            for key in [(1, true), (1, false), (4, true)] {
                assert_eq!(rx.recv_timeout(wait), Ok(Err(key)));
            }
            open.store(true, Ordering::SeqCst);
            assert_eq!(rx.recv_timeout(wait), Ok(Ok(Stroke::Typed((0, 0)))));
            assert_eq!(rx.recv_timeout(wait), Ok(Ok(Stroke::Lock((0, 0)))));
        }

        #[test]
        fn a_held_lock_key_holds_back_no_plain_key_and_no_press_is_gathered_unless_wanted() {
            let wait = Duration::from_secs(30);
            let (mut device, client) = pipe();
            let (tx, rx) = mpsc::channel();
            let wanted = wanted();
            let _reader = Reader::start(
                client,
                2,
                lock_keys,
                || true,
                wanted.clone(),
                move |r| match r {
                    Report::Board(stroke, _) => tx.send(Ok(stroke)).is_ok(),
                    Report::Key { usage, down, .. } => tx.send(Err((usage, down))).is_ok(),
                    Report::Profile | Report::Ready | Report::Lost(_) | Report::Refused => true,
                },
            )
            .unwrap();
            let mut write = |report: [u8; 2]| device.write_all(&report).unwrap();
            let next = || rx.recv_timeout(wait).expect("a report");
            write([0, 0b100]); // a lock key held since before the reader was there
            write([2, 0b100]);
            assert_eq!(next(), Err((2, true)), "the plain key is not held back");
            // The held lock key was not counted: the next word is of the key alone.
            assert_eq!(next(), Ok(Stroke::Typed((0, 1))));
            write([0, 0]);
            assert_eq!(next(), Err((2, false)));
            write([0, 0b100]); // pressed anew
            assert_eq!(next(), Ok(Stroke::Lock((0, 2))));

            wanted.locks.set(None);
            write([0, 0]);
            write([0, 0b001]);
            write([2, 0]);
            assert_eq!(next(), Err((2, true)));
            write([0, 0]);
            assert_eq!(next(), Err((2, false)), "no press is told in between");
        }

        /// Byte 1 holds the profile keys down, one bit for each of the places `(0, 0)` to `(0, 7)`; a usage in byte 0.
        fn profile_keys(report: &[u8], _: Usages) -> Option<Usages> {
            let mut keys = Usages::default();
            put(&mut keys, report[0]);
            (0..8)
                .filter(|col| report[1] & (1 << col) != 0)
                .for_each(|col| keys.profiles.insert((1, col)));
            Some(keys)
        }

        #[test]
        fn each_profile_key_let_go_is_told_once_while_it_is_wanted() {
            let wait = Duration::from_secs(30);
            let (mut device, client) = pipe();
            let (tx, rx) = mpsc::channel();
            let wanted = wanted();
            wanted.profile.store(true, Ordering::SeqCst);
            let _reader = Reader::start(
                client,
                2,
                profile_keys,
                || true,
                wanted.clone(),
                move |r| match r {
                    Report::Profile => tx.send(None).is_ok(),
                    Report::Key { usage, .. } => tx.send(Some(usage)).is_ok(),
                    Report::Board(..) | Report::Ready | Report::Lost(_) | Report::Refused => true,
                },
            )
            .unwrap();
            let mut write = |report: [u8; 2]| device.write_all(&report).unwrap();
            let next = || rx.recv_timeout(wait).expect("a report");
            write([0, 0]);
            // Two held at once, let go one after the other.
            write([0, 0b01]);
            write([0, 0b11]);
            write([4, 0b11]);
            assert_eq!(next(), Some(4), "nothing is told of a press");
            write([4, 0b10]);
            assert_eq!(next(), None);
            write([4, 0]);
            assert_eq!(next(), None);

            wanted.profile.store(false, Ordering::SeqCst);
            write([4, 0b01]);
            write([4, 0]);
            write([0, 0]);
            assert_eq!(next(), Some(4), "only the release of the plain key");
        }

        /// [`one_key`], but a report with 1 in byte 0 is a full one: the keys before it stay down.
        fn some_full(report: &[u8], before: Usages) -> Option<Usages> {
            let mut keys = if report[0] == 1 {
                before
            } else {
                Usages::default()
            };
            put(&mut keys, report[1]);
            Some(keys)
        }

        /// Bytes 0 and 1 are the usages down, 0 for none.
        fn two_keys(report: &[u8], _: Usages) -> Option<Usages> {
            let mut keys = Usages::default();
            report[..2].iter().for_each(|&usage| put(&mut keys, usage));
            Some(keys)
        }

        #[test]
        fn a_held_fn_holds_back_no_plain_key_and_is_told_once_it_was_up() {
            let (mut device, client) = pipe();
            let (tx, rx) = mpsc::channel();
            let wanted = wanted();
            wanted.fn_held.store(true, Ordering::SeqCst);
            let _reader = Reader::start(
                client,
                2,
                two_keys,
                || true,
                wanted,
                move |r| match r {
                    Report::Key { usage, down, .. } => tx.send((usage, down)).is_ok(),
                    Report::Board(..)
                    | Report::Profile
                    | Report::Ready
                    | Report::Lost(_)
                    | Report::Refused => true,
                },
            )
            .unwrap();
            let next = || rx.recv_timeout(Duration::from_secs(30)).expect("a report");
            let fnk = Usages::FN;
            device.write_all(&[fnk, 0]).unwrap(); // held since before the reader was there
            device.write_all(&[fnk, 4]).unwrap();
            assert_eq!(next(), (4, true));
            device.write_all(&[fnk, 0]).unwrap();
            assert_eq!(next(), (4, false));
            device.write_all(&[0, 0]).unwrap();
            device.write_all(&[fnk, 0]).unwrap(); // pressed anew
            assert_eq!(next(), (fnk, true));
        }

        #[test]
        fn no_press_is_told_until_a_complete_report_has_no_key_down() {
            let (mut device, client) = pipe();
            let (tx, rx) = mpsc::channel();
            let _reader = Reader::start(
                client,
                2,
                some_full,
                || true,
                wanted(),
                move |r| match r {
                    Report::Key { usage, down, .. } => tx.send(Some((usage, down))).is_ok(),
                    Report::Ready => tx.send(None).is_ok(),
                    Report::Board(..) | Report::Profile | Report::Lost(_) | Report::Refused => true,
                },
            )
            .unwrap();
            device.write_all(&[0, 4]).unwrap(); // held since before the reader was there
            device.write_all(&[1, 0]).unwrap(); // full: the others may still be down
            device.write_all(&[0, 4]).unwrap();
            device.write_all(&[0, 0]).unwrap(); // all up
            // Ready as the board says all up, before it has named any key.
            let next = || rx.recv_timeout(Duration::from_secs(30));
            assert_eq!(next(), Ok(None));
            device.write_all(&[0, 5]).unwrap();
            assert_eq!(next(), Ok(Some((5, true))));
        }

        #[test]
        fn only_a_failure_of_the_matching_collection_is_one() {
            // What cannot be asked about may be any collection: no error to warn of.
            assert!(matches!(open_device(r"\\?\HID#nothing", 0xFF53), Ok(None)));
            let gone = io::Error::from_raw_os_error(ERROR_DEVICE_NOT_CONNECTED as i32);
            assert_eq!(failure_level(&gone), log::Level::Debug);
            let denied = io::Error::from_raw_os_error(5);
            assert_eq!(failure_level(&denied), log::Level::Warn);
        }
    }
}
