//! Keyboard key presses from Windows Raw Input (architecture section 5, "Keypress input source").
//!
//! A message-only window on the calling thread (the main thread, which already pumps messages for the tray) receives
//! `WM_INPUT`. The registration (`RIDEV_INPUTSINK`, so keys arrive while another window has focus) exists only while
//! some effect or the GUI's live preview needs key events; [`should_register`] is that rule. Scan codes become
//! [`KeyId`]s here and key repeat is dropped; nothing is logged or stored.

use std::{collections::BTreeMap, io};

use led_core::{KeyId, KeyState};

/// Raw Input is registered only while a reactive layer is active or a GUI shows the live preview.
pub fn should_register(needs_input: bool, preview_subscribed: bool) -> bool {
    needs_input || preview_subscribed
}

const VK_PAUSE: u16 = 0x13;
const VK_NUMLOCK: u16 = 0x90;
/// "Escape sequence" marker Windows puts on the fake shift events around some keys.
const VK_FAKE: u16 = 0xFF;

/// The key for a Raw Input keyboard event: `make_code` is the set 1 scan code, `e0` and `e1` the `RI_KEY_E0` and
/// `RI_KEY_E1` flags. `None` for keys without a [`KeyId`] and for the fake shifts Windows injects.
pub fn key_from_scan(make_code: u16, e0: bool, e1: bool, vkey: u16) -> Option<KeyId> {
    // These two have scan codes that collide with others (Pause is E1 1D 45, NumLock 45 with or without E0).
    match vkey {
        VK_FAKE => return None,
        VK_PAUSE => return Some(KeyId::Pause),
        VK_NUMLOCK => return Some(KeyId::NumLock),
        _ => {}
    }
    if e1 {
        return None;
    }
    let code = u8::try_from(make_code).ok()?;
    if e0 { extended(code) } else { basic(code) }
}

fn basic(code: u8) -> Option<KeyId> {
    use KeyId::*;
    Some(match code {
        0x01 => Escape,
        0x02 => Digit1,
        0x03 => Digit2,
        0x04 => Digit3,
        0x05 => Digit4,
        0x06 => Digit5,
        0x07 => Digit6,
        0x08 => Digit7,
        0x09 => Digit8,
        0x0A => Digit9,
        0x0B => Digit0,
        0x0C => Minus,
        0x0D => Equal,
        0x0E => Backspace,
        0x0F => Tab,
        0x10 => KeyQ,
        0x11 => KeyW,
        0x12 => KeyE,
        0x13 => KeyR,
        0x14 => KeyT,
        0x15 => KeyY,
        0x16 => KeyU,
        0x17 => KeyI,
        0x18 => KeyO,
        0x19 => KeyP,
        0x1A => BracketLeft,
        0x1B => BracketRight,
        0x1C => Enter,
        0x1D => ControlLeft,
        0x1E => KeyA,
        0x1F => KeyS,
        0x20 => KeyD,
        0x21 => KeyF,
        0x22 => KeyG,
        0x23 => KeyH,
        0x24 => KeyJ,
        0x25 => KeyK,
        0x26 => KeyL,
        0x27 => Semicolon,
        0x28 => Quote,
        0x29 => Backquote,
        0x2A => ShiftLeft,
        0x2B => Backslash,
        0x2C => KeyZ,
        0x2D => KeyX,
        0x2E => KeyC,
        0x2F => KeyV,
        0x30 => KeyB,
        0x31 => KeyN,
        0x32 => KeyM,
        0x33 => Comma,
        0x34 => Period,
        0x35 => Slash,
        0x36 => ShiftRight,
        0x37 => NumpadMultiply,
        0x38 => AltLeft,
        0x39 => Space,
        0x3A => CapsLock,
        0x3B => F1,
        0x3C => F2,
        0x3D => F3,
        0x3E => F4,
        0x3F => F5,
        0x40 => F6,
        0x41 => F7,
        0x42 => F8,
        0x43 => F9,
        0x44 => F10,
        0x45 => NumLock,
        0x46 => ScrollLock,
        0x47 => Numpad7,
        0x48 => Numpad8,
        0x49 => Numpad9,
        0x4A => NumpadSubtract,
        0x4B => Numpad4,
        0x4C => Numpad5,
        0x4D => Numpad6,
        0x4E => NumpadAdd,
        0x4F => Numpad1,
        0x50 => Numpad2,
        0x51 => Numpad3,
        0x52 => Numpad0,
        0x53 => NumpadDecimal,
        0x56 => IntlBackslash,
        0x57 => F11,
        0x58 => F12,
        0x70 => KanaMode,
        0x73 => IntlRo,
        0x79 => Convert,
        0x7B => NonConvert,
        0x7D => IntlYen,
        _ => return None,
    })
}

/// Scan codes sent with the `E0` prefix.
fn extended(code: u8) -> Option<KeyId> {
    use KeyId::*;
    Some(match code {
        0x10 => MediaTrackPrevious,
        0x19 => MediaTrackNext,
        0x1C => NumpadEnter,
        0x1D => ControlRight,
        0x20 => AudioVolumeMute,
        0x22 => MediaPlayPause,
        0x24 => MediaStop,
        0x2E => AudioVolumeDown,
        0x30 => AudioVolumeUp,
        0x35 => NumpadDivide,
        0x37 => PrintScreen,
        0x38 => AltRight,
        0x47 => Home,
        0x48 => ArrowUp,
        0x49 => PageUp,
        0x4B => ArrowLeft,
        0x4D => ArrowRight,
        0x4F => End,
        0x50 => ArrowDown,
        0x51 => PageDown,
        0x52 => Insert,
        0x53 => Delete,
        0x5B => MetaLeft,
        0x5C => MetaRight,
        0x5D => ContextMenu,
        _ => return None,
    })
}

/// Raw Input names Shift, Ctrl and Alt without their side; asked as such, the other side would count as this one.
fn side_vkey(key: KeyId, vkey: u16) -> u16 {
    match key {
        KeyId::ShiftLeft => 0xA0,
        KeyId::ShiftRight => 0xA1,
        KeyId::ControlLeft => 0xA2,
        KeyId::ControlRight => 0xA3,
        KeyId::AltLeft => 0xA4,
        KeyId::AltRight => 0xA5,
        _ => vkey,
    }
}

/// Turns the raw make/break stream into one `Down` per press and one `Up` per release: a held key repeats `Down`
/// at the keyboard's repeat rate, and those repeats are dropped.
#[derive(Debug, Default)]
pub struct KeyTracker {
    /// The keys down, each with the virtual key Windows knows it by.
    down: BTreeMap<KeyId, u16>,
}

impl KeyTracker {
    /// `None` for a repeat, and for a release of a key never seen going down (held before the registration).
    pub fn update(&mut self, key: KeyId, vkey: u16, is_break: bool) -> Option<KeyState> {
        if is_break {
            self.down.remove(&key).map(|_| KeyState::Up)
        } else {
            let new = self.down.insert(key, side_vkey(key, vkey)).is_none();
            new.then_some(KeyState::Down)
        }
    }

    /// Releases the keys that `held` no longer knows as down: their release went to a window this process may not
    /// listen to (an elevated one). Only the keys seen going down are asked about.
    pub fn release_missing(&mut self, held: impl Fn(u16) -> bool) -> Vec<KeyId> {
        let up = self.down.iter().filter(|&(_, &vkey)| !held(vkey));
        let up: Vec<KeyId> = up.map(|(&key, _)| key).collect();
        for key in &up {
            self.down.remove(key);
        }
        up
    }

    /// Forgets every key: the registration changed or the session switched desktops (lock, Ctrl+Alt+Del, an
    /// elevated window), so releases in between were not seen.
    pub fn clear(&mut self) {
        self.down.clear();
    }
}

/// The message-only window that receives the keys. Dropping it unregisters and destroys the window.
pub struct RawInput {
    #[cfg(windows)]
    _window: imp::Window,
}

/// Sends the registration on or off to the window's thread. Usable from any thread.
#[derive(Debug, Clone)]
pub struct RawInputHandle {
    #[cfg(windows)]
    hwnd: isize,
}

impl RawInput {
    /// Creates the window on the calling thread, which must run a message loop. Nothing is registered until
    /// [`RawInputHandle::set_registered`]. `on_key` runs on that thread, inside the loop: keep it short.
    /// Only one may exist per thread.
    #[cfg(windows)]
    pub fn install(on_key: impl Fn(KeyId, KeyState) + 'static) -> io::Result<Self> {
        Ok(Self {
            _window: imp::Window::new(Box::new(on_key))?,
        })
    }

    #[cfg(not(windows))]
    pub fn install(_on_key: impl Fn(KeyId, KeyState) + 'static) -> io::Result<Self> {
        crate::unsupported()
    }

    pub fn handle(&self) -> RawInputHandle {
        RawInputHandle {
            #[cfg(windows)]
            hwnd: self._window.hwnd(),
        }
    }
}

impl RawInputHandle {
    /// Registers (`true`) or removes (`false`) the keyboard registration. Posted to the window, so it takes
    /// effect when its thread next runs the loop; a repeat of the current state does nothing.
    pub fn set_registered(&self, on: bool) {
        #[cfg(windows)]
        imp::post_registered(self.hwnd, on);
        #[cfg(not(windows))]
        let _ = on;
    }

    /// Makes the window ask Windows about each key it saw go down, and report `Up` for those no longer held (see
    /// [`KeyTracker::release_missing`]). Posted like `set_registered`.
    pub fn check_held(&self) {
        #[cfg(windows)]
        imp::post_check_held(self.hwnd);
    }

    /// Makes the window forget which keys are down (see [`KeyTracker::clear`]). Posted like `set_registered`.
    pub fn reset(&self) {
        #[cfg(windows)]
        imp::post_reset(self.hwnd);
    }
}

#[cfg(windows)]
mod imp {
    use std::{cell::RefCell, io, mem, ptr};

    use led_core::{KeyId, KeyState};
    use widestring::U16CString;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT, KeyboardAndMouse::GetAsyncKeyState, RAWINPUT,
                RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE,
                RIM_TYPEKEYBOARD, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, PostMessageW,
                RegisterClassExW, WM_APP, WM_INPUT, WNDCLASSEXW,
            },
        },
    };

    use super::{KeyTracker, key_from_scan};

    const CLASS_NAME: &str = "led-setter-raw-input";
    /// `wParam`: 1 registers, 0 removes.
    const WM_SET_REGISTERED: u32 = WM_APP + 1;
    /// Clears the key tracker.
    const WM_RESET_INPUT: u32 = WM_APP + 2;
    /// Releases the tracked keys that are no longer held.
    const WM_CHECK_HELD: u32 = WM_APP + 3;
    const USAGE_PAGE_GENERIC: u16 = 0x01;
    const USAGE_KEYBOARD: u16 = 0x06;
    const RI_KEY_BREAK: u16 = 1;
    const RI_KEY_E0: u16 = 2;
    const RI_KEY_E1: u16 = 4;

    type OnKey = Box<dyn Fn(KeyId, KeyState)>;

    struct State {
        on_key: OnKey,
        tracker: KeyTracker,
        registered: bool,
    }

    thread_local! {
        // The window procedure is a bare function; the state lives where it can find it, on the window's thread.
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    pub struct Window {
        hwnd: HWND,
    }

    impl Window {
        pub fn new(on_key: OnKey) -> io::Result<Self> {
            if STATE.with(|s| s.borrow().is_some()) {
                return Err(io::Error::other("raw input is already installed"));
            }
            let class = U16CString::from_str(crate::instance::scoped(CLASS_NAME))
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
            // SAFETY: `wc` is fully initialised and `class` outlives the call. Registering twice fails
            // harmlessly; CreateWindowExW then still finds the class.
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
                return Err(io::Error::last_os_error());
            }
            STATE.with(|s| {
                *s.borrow_mut() = Some(State {
                    on_key,
                    tracker: KeyTracker::default(),
                    registered: false,
                })
            });
            Ok(Self { hwnd })
        }

        pub fn hwnd(&self) -> isize {
            self.hwnd as isize
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            apply(self.hwnd, false);
            // SAFETY: the window was created by `new` on this thread and is destroyed once.
            unsafe { DestroyWindow(self.hwnd) };
            STATE.with(|s| *s.borrow_mut() = None);
        }
    }

    pub fn post_registered(hwnd: isize, on: bool) {
        // SAFETY: PostMessageW takes any handle value; a window that is gone makes it fail, which is ignored.
        unsafe { PostMessageW(hwnd as HWND, WM_SET_REGISTERED, usize::from(on), 0) };
    }

    pub fn post_reset(hwnd: isize) {
        // SAFETY: as in `post_registered`.
        unsafe { PostMessageW(hwnd as HWND, WM_RESET_INPUT, 0, 0) };
    }

    pub fn post_check_held(hwnd: isize) {
        // SAFETY: as in `post_registered`.
        unsafe { PostMessageW(hwnd as HWND, WM_CHECK_HELD, 0, 0) };
    }

    fn check_held() {
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                // SAFETY: takes any virtual key; negative (the high bit) means it is down now.
                let held = |vkey: u16| unsafe { GetAsyncKeyState(vkey.into()) } < 0;
                for key in state.tracker.release_missing(held) {
                    (state.on_key)(key, KeyState::Up);
                }
            }
        });
    }

    /// Registers or removes the keyboard on `hwnd`'s thread; does nothing when the state already holds.
    fn apply(hwnd: HWND, on: bool) {
        let changed = STATE.with(|s| match s.borrow_mut().as_mut() {
            Some(state) if state.registered != on => {
                state.tracker.clear();
                true
            }
            _ => false,
        });
        if !changed {
            return;
        }
        let device = RAWINPUTDEVICE {
            usUsagePage: USAGE_PAGE_GENERIC,
            usUsage: USAGE_KEYBOARD,
            dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            // RIDEV_REMOVE requires a null target.
            hwndTarget: if on { hwnd } else { ptr::null_mut() },
        };
        // SAFETY: one fully initialised RAWINPUTDEVICE, with its true size.
        let ok =
            unsafe { RegisterRawInputDevices(&device, 1, mem::size_of::<RAWINPUTDEVICE>() as u32) };
        if ok == 0 {
            log::warn!(
                "raw input registration failed: {}",
                io::Error::last_os_error()
            );
            return;
        }
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                state.registered = on;
            }
        });
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_SET_REGISTERED => {
                apply(hwnd, wparam != 0);
                0
            }
            WM_RESET_INPUT => {
                STATE.with(|s| {
                    if let Some(state) = s.borrow_mut().as_mut() {
                        state.tracker.clear();
                    }
                });
                0
            }
            WM_CHECK_HELD => {
                check_held();
                0
            }
            WM_INPUT => {
                on_input(lparam as HRAWINPUT);
                // SAFETY: forwards the arguments; the system cleans up the input record there.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
            // SAFETY: forwards the arguments this procedure received.
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn on_input(handle: HRAWINPUT) {
        // SAFETY: RAWINPUT is plain data; zero is a valid value.
        let mut raw: RAWINPUT = unsafe { mem::zeroed() };
        let mut size = mem::size_of::<RAWINPUT>() as u32;
        // SAFETY: `raw` has `size` bytes; a keyboard record is smaller than RAWINPUT.
        let copied = unsafe {
            GetRawInputData(
                handle,
                RID_INPUT,
                ptr::from_mut(&mut raw).cast(),
                &mut size,
                mem::size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if copied == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
            return;
        }
        // SAFETY: the header says this record is a keyboard one, so that union member is the valid one.
        let kb = unsafe { raw.data.keyboard };
        let Some(key) = key_from_scan(
            kb.MakeCode,
            kb.Flags & RI_KEY_E0 != 0,
            kb.Flags & RI_KEY_E1 != 0,
            kb.VKey,
        ) else {
            return;
        };
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut()
                && state.registered
                && let Some(event) =
                    state
                        .tracker
                        .update(key, kb.VKey, kb.Flags & RI_KEY_BREAK != 0)
            {
                (state.on_key)(key, event);
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use std::{cell::RefCell as Cell, rc::Rc};

        use windows_sys::Win32::UI::{
            Input::GetRegisteredRawInputDevices, WindowsAndMessaging::SendMessageW,
        };

        use super::*;

        fn registered() -> Vec<RAWINPUTDEVICE> {
            let mut count = 0u32;
            let size = mem::size_of::<RAWINPUTDEVICE>() as u32;
            // SAFETY: a null buffer asks for the count.
            unsafe { GetRegisteredRawInputDevices(ptr::null_mut(), &mut count, size) };
            let mut list = vec![unsafe { mem::zeroed::<RAWINPUTDEVICE>() }; count as usize];
            if count > 0 {
                // SAFETY: `list` has `count` entries.
                unsafe { GetRegisteredRawInputDevices(list.as_mut_ptr(), &mut count, size) };
            }
            list
        }

        fn keyboards() -> usize {
            registered()
                .iter()
                .filter(|d| d.usUsagePage == USAGE_PAGE_GENERIC && d.usUsage == USAGE_KEYBOARD)
                .count()
        }

        #[test]
        fn the_reset_message_clears_the_tracker() {
            let window = Window::new(Box::new(|_, _| {})).unwrap();
            let held = || STATE.with(|s| s.borrow().as_ref().unwrap().tracker.down.len());
            STATE.with(|s| {
                s.borrow_mut()
                    .as_mut()
                    .unwrap()
                    .tracker
                    .update(KeyId::KeyA, 0, false)
            });
            assert_eq!(held(), 1);
            // SAFETY: a window of this thread, so SendMessageW calls its procedure directly.
            unsafe { SendMessageW(window.hwnd, WM_RESET_INPUT, 0, 0) };
            assert_eq!(held(), 0);
        }

        #[test]
        fn the_registration_follows_the_posted_state() {
            let seen = Rc::new(Cell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let window = Window::new(Box::new(move |k, s| sink.borrow_mut().push((k, s)))).unwrap();
            assert_eq!(keyboards(), 0);

            // SAFETY: a window of this thread, so SendMessageW calls its procedure directly.
            let send = |on: usize| unsafe { SendMessageW(window.hwnd, WM_SET_REGISTERED, on, 0) };
            send(1);
            assert_eq!(keyboards(), 1);
            let device = registered()
                .into_iter()
                .find(|d| d.usUsage == USAGE_KEYBOARD)
                .unwrap();
            assert_eq!(device.dwFlags & RIDEV_INPUTSINK, RIDEV_INPUTSINK);
            assert_eq!(device.hwndTarget, window.hwnd);
            send(1); // a repeat changes nothing
            assert_eq!(keyboards(), 1);
            send(0);
            assert_eq!(keyboards(), 0);
            assert!(seen.borrow().is_empty());

            send(1);
            drop(window);
            assert_eq!(
                keyboards(),
                0,
                "dropping the window removes the registration"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_makes_the_next_press_count_again() {
        let mut tracker = KeyTracker::default();
        assert_eq!(tracker.update(KeyId::KeyA, 0, false), Some(KeyState::Down));
        assert_eq!(tracker.update(KeyId::KeyA, 0, false), None, "a repeat");
        // A release that went to an elevated window: the key Windows no longer holds is let go, the other stays.
        tracker.update(KeyId::ShiftLeft, 0x10, false);
        let held = |vkey| vkey == 0xA0;
        assert_eq!(tracker.release_missing(held), [KeyId::KeyA]);
        assert_eq!(tracker.release_missing(held), []);
        assert_eq!(tracker.update(KeyId::ShiftLeft, 0x10, false), None);
        assert_eq!(tracker.update(KeyId::KeyA, 0, false), Some(KeyState::Down));
        tracker.clear();
        assert_eq!(
            tracker.update(KeyId::KeyA, 0, true),
            None,
            "the release is forgotten"
        );
        assert_eq!(tracker.update(KeyId::KeyA, 0, false), Some(KeyState::Down));
    }

    #[test]
    fn registered_only_while_something_listens() {
        assert!(!should_register(false, false));
        assert!(should_register(true, false));
        assert!(should_register(false, true));
        assert!(should_register(true, true));
    }

    #[test]
    fn common_scan_codes_map_to_their_keys() {
        let key = |code, e0| key_from_scan(code, e0, false, 0);
        assert_eq!(key(0x11, false), Some(KeyId::KeyW));
        assert_eq!(key(0x1C, false), Some(KeyId::Enter));
        assert_eq!(key(0x39, false), Some(KeyId::Space));
        assert_eq!(key(0x2A, false), Some(KeyId::ShiftLeft));
        assert_eq!(key(0x36, false), Some(KeyId::ShiftRight));
        assert_eq!(key(0x58, false), Some(KeyId::F12));
        assert_eq!(key(0x56, false), Some(KeyId::IntlBackslash));
        assert_eq!(key(0x7D, false), Some(KeyId::IntlYen));
    }

    #[test]
    fn the_e0_prefix_tells_extended_keys_from_the_numpad() {
        let key = |code, e0| key_from_scan(code, e0, false, 0);
        assert_eq!(key(0x48, false), Some(KeyId::Numpad8));
        assert_eq!(key(0x48, true), Some(KeyId::ArrowUp));
        assert_eq!(key(0x53, false), Some(KeyId::NumpadDecimal));
        assert_eq!(key(0x53, true), Some(KeyId::Delete));
        assert_eq!(key(0x1C, true), Some(KeyId::NumpadEnter));
        assert_eq!(key(0x1D, false), Some(KeyId::ControlLeft));
        assert_eq!(key(0x1D, true), Some(KeyId::ControlRight));
        assert_eq!(key(0x38, true), Some(KeyId::AltRight));
        assert_eq!(key(0x5B, true), Some(KeyId::MetaLeft));
        assert_eq!(key(0x22, true), Some(KeyId::MediaPlayPause));
        assert_eq!(key(0x37, true), Some(KeyId::PrintScreen));
        assert_eq!(key(0x37, false), Some(KeyId::NumpadMultiply));
    }

    #[test]
    fn pause_and_numlock_go_by_virtual_key() {
        // Pause arrives as E1 1D (45); NumLock as 45, sometimes with E0.
        assert_eq!(
            key_from_scan(0x1D, false, true, VK_PAUSE),
            Some(KeyId::Pause)
        );
        assert_eq!(
            key_from_scan(0x45, false, true, VK_PAUSE),
            Some(KeyId::Pause)
        );
        assert_eq!(
            key_from_scan(0x45, false, false, VK_NUMLOCK),
            Some(KeyId::NumLock)
        );
        assert_eq!(
            key_from_scan(0x45, true, false, VK_NUMLOCK),
            Some(KeyId::NumLock)
        );
        assert_eq!(
            key_from_scan(0x1D, false, true, 0),
            None,
            "E1 without Pause is nothing"
        );
    }

    #[test]
    fn fake_shifts_and_unknown_codes_are_ignored() {
        assert_eq!(key_from_scan(0x2A, true, false, VK_FAKE), None);
        assert_eq!(key_from_scan(0x7E, false, false, 0), None);
        assert_eq!(key_from_scan(0x100, false, false, 0), None);
        assert_eq!(key_from_scan(0x00, false, false, 0), None);
    }

    #[test]
    fn no_two_scan_codes_share_a_key() {
        let mut seen = std::collections::BTreeSet::new();
        for e0 in [false, true] {
            for code in 0..=0xFFu16 {
                if let Some(key) = key_from_scan(code, e0, false, 0) {
                    assert!(
                        seen.insert(key),
                        "{key} is mapped twice (code {code:#x}, e0 {e0})"
                    );
                }
            }
        }
    }

    #[test]
    fn repeats_are_dropped_and_each_press_and_release_counts_once() {
        let mut t = KeyTracker::default();
        assert_eq!(t.update(KeyId::KeyA, 0, false), Some(KeyState::Down));
        assert_eq!(t.update(KeyId::KeyA, 0, false), None);
        assert_eq!(t.update(KeyId::KeyA, 0, false), None);
        assert_eq!(t.update(KeyId::KeyB, 0, false), Some(KeyState::Down));
        assert_eq!(t.update(KeyId::KeyA, 0, true), Some(KeyState::Up));
        assert_eq!(
            t.update(KeyId::KeyA, 0, true),
            None,
            "a second release is nothing"
        );
        assert_eq!(t.update(KeyId::KeyA, 0, false), Some(KeyState::Down));
    }

    #[test]
    fn a_release_of_a_key_held_before_the_registration_is_dropped() {
        let mut t = KeyTracker::default();
        assert_eq!(t.update(KeyId::KeyW, 0, true), None);
        t.update(KeyId::KeyW, 0, false);
        t.clear();
        assert_eq!(t.update(KeyId::KeyW, 0, true), None);
    }
}
