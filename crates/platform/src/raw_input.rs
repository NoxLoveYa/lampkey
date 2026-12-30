//! Keyboard key presses from Windows Raw Input (architecture section 5, "Keypress input source").
//!
//! A message-only window on a thread of its own receives `WM_INPUT`: nothing the rest of the process waits for holds
//! it up. The registration (`RIDEV_INPUTSINK`, so keys arrive while another window has focus) exists only while
//! something needs key events, and the window passes on no more of them than that: [`KeyNeeds`] is that rule. Scan
//! codes become [`KeyId`]s here and key repeat is dropped; nothing is logged or stored. A press read from a board's
//! own interface also says where on that board it was made, which leaves the window only while every key is wanted.
//!
//! Raw Input brings nothing while a window with administrator rights has the focus, so under the same rule the window
//! also has the keyboards' own key interfaces read (`vendor_keys`), and merges both (`key_merge`). Those interfaces
//! would also be heard at a lock screen, at a UAC prompt or while someone else is at the PC, so they are open, and
//! what they report is used, only while this session is unlocked and the one at the PC's own screen and keyboard, the
//! user's own desktop has the input and the display is on. All but the display is asked when a report is read, on its
//! reader's thread, and again when it is handled. The window hears of locks, session switches and the display itself.
//! When a refused report or such a notice leaves them shut, it asks a few times more, as no other may follow.

use std::{collections::BTreeMap, io, time::Duration};
#[cfg(any(windows, test))]
use std::{
    sync::{Mutex, PoisonError},
    time::Instant,
};

use led_core::{BoardEvent, KeyId, KeyPress, KeyState};

use crate::vendor_keys::Interfaces;

/// Whether Caps Lock is on. No documented call gives the session's state to a thread that reads no key messages
/// without a hook or polling. `GetKeyState` is documented for the thread's own state, as of the messages it has
/// read: this relies on Windows bringing it up to date for a thread that has read none. Seen to work (Wooting 60HE
/// V2, also when toggled on the lock screen), promised nowhere.
pub fn caps_lock_on() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
        // SAFETY: takes no pointer.
        (unsafe { GetKeyState(i32::from(VK_CAPITAL)) }) & 1 != 0
    }
    #[cfg(not(windows))]
    false
}

/// How long ago this session last had any input, from a keyboard or a mouse. It says neither what it was nor where.
pub fn idle() -> Option<Duration> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            System::SystemInformation::GetTickCount,
            UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        };
        let mut last = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: `last` lives through the call and says its size.
        if unsafe { GetLastInputInfo(&mut last) } == 0 {
            return None;
        }
        // SAFETY: takes nothing.
        let now = unsafe { GetTickCount() };
        static KNOWN: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        Some(since_input(&mut known, last.dwTime, now, Instant::now()))
    }
    #[cfg(not(windows))]
    None
}

/// The time since the input at `tick`. Both counts are milliseconds in 32 bits, which start over after 49.7 days, so
/// that an old input looks recent again: one that was `known` before is as old as it was then, and older since.
#[cfg(any(windows, test))]
fn since_input(
    known: &mut Option<(u32, Instant)>,
    tick: u32,
    now_tick: u32,
    now: Instant,
) -> Duration {
    if let Some((_, at)) = known.filter(|&(last, _)| last == tick) {
        return now.saturating_duration_since(at);
    }
    let idle = Duration::from_millis(now_tick.wrapping_sub(tick).into());
    *known = now.checked_sub(idle).map(|at| (tick, at));
    idle
}

/// What the window is asked for: the sum of what needs keys. Raw Input is registered while anything is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyNeeds {
    /// Every press and release with its key: reactive effects and the GUI's live preview.
    pub every_key: bool,
    /// The Caps Lock light: that key's presses and releases, and of any other only that one was pressed.
    pub caps_lock: bool,
    /// The sleep mode: that some key was pressed, that Windows says one is still held and that all are up again;
    /// which keys is not said.
    pub activity: bool,
    /// The light for locked keys: what a board's own key lock turns off and on, by matrix place. No key is named.
    pub locks: bool,
    /// Which time round the locks are wanted. Each time the light goes on is a round of its own, so nothing of an
    /// earlier one is taken: what was locked in between was not heard.
    pub lock_round: u32,
    /// The light for the `Fn` layer: on which boards `Fn` is held, as their own interfaces say. No key is named.
    pub fn_held: bool,
    /// A window shows this board, by the USB vendor and product ids Windows names it by: that a key which switches its
    /// profile was let go. Which key is not said, and of no other board.
    pub profile_of: Option<(u16, u16)>,
    /// The light for profiles: the same of every board.
    pub every_profile: bool,
}

impl KeyNeeds {
    pub const ALL: Self = Self {
        every_key: true,
        caps_lock: true,
        activity: true,
        locks: true,
        lock_round: 0,
        fn_held: true,
        profile_of: None,
        every_profile: false,
    };

    pub fn any(self) -> bool {
        self.every_key
            || self.caps_lock
            || self.activity
            || self.locks
            || self.fn_held
            || self.profile_of.is_some()
            || self.every_profile
    }

    /// What is passed on of a change of `press`. Which key it was, and where, goes no further unless something needs
    /// it.
    #[cfg(any(windows, test))]
    fn heard(self, press: KeyPress, state: KeyState) -> Option<Heard> {
        if self.every_key {
            Some(Heard::Key(press, state))
        } else if self.caps_lock && press.key == KeyId::CapsLock {
            Some(Heard::Key(press.key.into(), state))
        } else {
            ((self.caps_lock || self.activity) && state == KeyState::Down).then_some(Heard::Press)
        }
    }
}

/// What the window passes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    Key(KeyPress, KeyState),
    /// The window gives up a key it had named as down, as not every key was wanted for a moment: it is up for whoever
    /// took the press, but nobody did anything.
    LetGo(KeyPress),
    /// Some key was pressed; which one is not said.
    Press,
    /// Asked by [`RawInputHandle::check_held`], Windows says that a key is down.
    Held,
    /// No key is down any more.
    AllUp,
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
pub(crate) fn side_vkey(key: KeyId, vkey: u16) -> u16 {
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

    pub fn holds(&self, key: KeyId) -> bool {
        self.down.contains_key(&key)
    }

    /// The virtual keys Windows knows the keys down by.
    pub(crate) fn vkeys(&self) -> impl Iterator<Item = u16> {
        self.down.values().copied()
    }

    /// The keys down.
    pub fn keys(&self) -> impl Iterator<Item = KeyId> {
        self.down.keys().copied()
    }

    /// Forgets every key: the registration changed or the session switched desktops (lock, Ctrl+Alt+Del, an
    /// elevated window), so releases in between were not seen.
    pub fn clear(&mut self) {
        self.down.clear();
    }
}

/// The message-only window that receives the keys, and its thread. Dropping it unregisters, destroys the window and
/// ends the thread.
pub struct RawInput {
    #[cfg(windows)]
    window: imp::Thread,
}

/// Sends what is wanted of the keys to the window's thread. Usable from any thread.
#[derive(Debug, Clone)]
pub struct RawInputHandle {
    #[cfg(windows)]
    hwnd: isize,
    #[cfg(windows)]
    control: std::sync::Arc<imp::Control>,
}

impl RawInput {
    /// Creates the window on a new thread. Nothing is registered until [`RawInputHandle::set_needs`]. `on_key`
    /// runs on that thread, inside its message loop: keep it short. `interfaces`: the boards whose own key interface
    /// is read as well. `on_board` runs there too, with what is told of a board itself. The registration is the process's:
    /// only one may exist.
    #[cfg(windows)]
    pub fn install(
        interfaces: Interfaces,
        on_key: impl Fn(Heard) + Send + 'static,
        on_board: impl Fn(BoardEvent) + Send + 'static,
    ) -> io::Result<Self> {
        Ok(Self {
            window: imp::Thread::spawn(interfaces, Box::new(on_key), Box::new(on_board))?,
        })
    }

    #[cfg(not(windows))]
    pub fn install(
        _interfaces: Interfaces,
        _on_key: impl Fn(Heard) + Send + 'static,
        _on_board: impl Fn(BoardEvent) + Send + 'static,
    ) -> io::Result<Self> {
        crate::unsupported()
    }

    pub fn handle(&self) -> RawInputHandle {
        RawInputHandle {
            #[cfg(windows)]
            hwnd: self.window.hwnd(),
            #[cfg(windows)]
            control: self.window.control(),
        }
    }
}

impl RawInputHandle {
    /// Registers the keyboard while `needs` asks for anything and removes the registration when it does not. It
    /// takes effect when the window's thread next runs its loop, and the last call wins; a repeat of the current
    /// state does nothing.
    pub fn set_needs(&self, needs: KeyNeeds) {
        #[cfg(windows)]
        self.control.set_needs(needs);
        #[cfg(not(windows))]
        let _ = needs;
    }

    /// Makes the window say on which boards `Fn` is held, also when that is what it said last: for one that has
    /// dropped what it was told. It takes effect like [`Self::set_needs`].
    pub fn tell_fn_anew(&self) {
        #[cfg(windows)]
        self.control.tell_fn_anew();
    }

    /// Makes the window ask Windows about each key it saw go down, and report `Up` for those no longer held (see
    /// [`KeyTracker::release_missing`]). For the sleep mode it also says whether one is held or none is down. Posted
    /// to the window.
    pub fn check_held(&self) {
        #[cfg(windows)]
        imp::post_check_held(self.hwnd);
    }
}

#[cfg(windows)]
mod imp {
    use std::{
        cell::RefCell,
        collections::BTreeMap,
        io, mem,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr,
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicU64, Ordering},
            mpsc,
        },
        thread,
    };

    use led_core::{BoardEvent, KeyId, KeyPress, KeyState, Usages};
    use widestring::{U16CStr, U16CString};
    use windows_sys::Win32::{
        Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID,
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WAIT_FAILED, WAIT_OBJECT_0, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Power::HPOWERNOTIFY,
            StationsAndDesktops::{
                CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop,
                UOI_NAME,
            },
            Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForSingleObject},
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            Input::{
                GetRawInputData, GetRawInputDeviceInfoW, HRAWINPUT,
                KeyboardAndMouse::GetAsyncKeyState, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
                RID_INPUT, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_DEVICENAME,
                RIM_TYPEKEYBOARD, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DBT_DEVICEREMOVECOMPLETE, DefWindowProcW, DestroyWindow,
                DispatchMessageW, EVENT_SYSTEM_DESKTOPSWITCH, GIDC_REMOVAL, HDEVNOTIFY,
                HWND_MESSAGE, KillTimer, MSG, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW,
                PostMessageW, QS_ALLINPUT, RegisterClassExW, SetTimer,
                UnregisterDeviceNotification, WINEVENT_OUTOFCONTEXT, WM_APP, WM_DEVICECHANGE,
                WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_POWERBROADCAST, WM_TIMER,
                WM_WTSSESSION_CHANGE, WNDCLASSEXW, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT,
                WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
            },
        },
    };

    use super::{Heard, KeyNeeds, key_from_scan};
    use crate::{
        hid::interface::present_hid,
        key_merge::KeyMerge,
        physical_device::{self, PhysicalDevice},
        system_events::{self, PowerEvent, parse_hid_path},
        vendor_keys::{
            Interfaces,
            imp::{Boards, Locked, Opener, Report, Stroke, log_lost, open_device},
            key_from_usage,
        },
    };

    const CLASS_NAME: &str = "lampkey-raw-input";
    /// Releases the tracked keys that are no longer held.
    const WM_CHECK_HELD: u32 = WM_APP + 1;
    /// From a reader: `wParam` is its id, `lParam` the usage, plus `BOARD_DOWN` when it went down, and above that the
    /// matrix place: the column in 7 bits, then the row.
    const WM_BOARD_KEY: u32 = WM_APP + 2;
    /// From a reader that ends: `wParam` is its id, `lParam` the OS error.
    const WM_BOARD_LOST: u32 = WM_APP + 3;
    /// From a reader that ends because a change may not be used: `wParam` is its id.
    const WM_BOARD_REFUSED: u32 = WM_APP + 4;
    /// From a reader: `wParam` is its id, `lParam` the matrix place of a [`Stroke`]: the column, the row above it,
    /// above that 1 for a typed key, 0 for the key lock, and above that the low byte of its round.
    const WM_BOARD_STROKE: u32 = WM_APP + 5;
    /// From a reader that reports each press from now on: `wParam` is its id.
    const WM_BOARD_READY: u32 = WM_APP + 6;
    const WM_BOARD_PROFILE: u32 = WM_APP + 7;
    const BOARD_DOWN: LPARAM = 0x100;
    /// The waits before the key interfaces are tried again after a refused report left them shut: under 8 s in all.
    const RECHECK_MS: [u32; 5] = [250, 500, 1000, 2000, 4000];
    const RECHECK_TIMER: usize = 1;
    /// Asks about the keys down that the engine was not told of.
    const HELD_TIMER: usize = 2;
    const HELD_MS: u32 = 1000;
    /// Ticks while a Raw Input press waits for its board's report.
    const WAIT_TIMER: usize = 3;
    /// About one tick of the Windows clock, so a press waits for one to two.
    const WAIT_MS: u32 = 15;
    // The bits of `Control::needs`.
    const EVERY_KEY: u64 = 1;
    const CAPS_LOCK: u64 = 2;
    const ACTIVITY: u64 = 4;
    const LOCKS: u64 = 8;
    /// Every key stopped being wanted since the window last looked, if only for a moment.
    const LAPSED: u64 = 16;
    const FN_HELD: u64 = 32;
    const EVERY_PROFILE: u64 = 64;
    /// Where the lock round starts.
    const LOCK_ROUND: u32 = 32;
    const USAGE_PAGE_GENERIC: u16 = 0x01;
    const USAGE_KEYBOARD: u16 = 0x06;
    const RI_KEY_BREAK: u16 = 1;
    const RI_KEY_E0: u16 = 2;
    const RI_KEY_E1: u16 = 4;

    type OnKey = Box<dyn Fn(Heard)>;
    type OnBoard = Box<dyn Fn(BoardEvent)>;

    /// What tells whether the user is at their own desktop. It asks Windows, from the window's thread or a reader's;
    /// tests answer for it.
    #[derive(Clone, Copy)]
    struct Asks {
        session_locked: fn() -> Option<bool>,
        /// Whether this session is the one at the PC's own screen and keyboard.
        on_console: fn() -> bool,
        /// Whether the user's own desktop has the input: not at a UAC prompt or the Ctrl+Alt+Del screen.
        on_default: fn() -> bool,
    }

    impl Asks {
        /// What cannot be told counts against the user being there.
        fn at_desktop(self) -> bool {
            (self.on_console)() && (self.on_default)() && (self.session_locked)() == Some(false)
        }
    }

    struct State {
        hwnd: HWND,
        on_key: OnKey,
        on_board: OnBoard,
        /// The round and the locks last told, so the same is not told again.
        told: Option<(u32, Locked)>,
        /// The boards last told to hold `Fn`.
        told_fn: Vec<(u16, u16)>,
        /// They are to be told again, as whoever was told has dropped them.
        tell_fn_anew: bool,
        merge: KeyMerge,
        boards: Boards,
        registered: bool,
        /// What may leave the window.
        needs: KeyNeeds,
        /// The presses passed on as down and not yet as up: each as the merge knows it, with the form it was passed on
        /// in, which its release takes too.
        said: BTreeMap<KeyPress, KeyPress>,
        /// Whether `HELD_TIMER` runs.
        held_timer: bool,
        /// Whether `WAIT_TIMER` runs.
        wait_timer: bool,
        /// As the session notices say; until one comes, as Windows answered. Unknown is locked.
        locked: bool,
        /// Whether the display is on, as Windows told the window. Until it has, the key interfaces stay closed.
        lit: Option<bool>,
        /// The key interfaces were closed. No notice may say that the user is back, so the next key asks again.
        shut: bool,
        /// While the timer of a recheck runs: how many were made before it.
        recheck: Option<usize>,
        asks: Asks,
        /// The physical device of each Raw Input handle asked about, until a HID device comes or goes. `None`:
        /// nothing would say that one did, so each press asks.
        devices: Option<BTreeMap<usize, Option<PhysicalDevice>>>,
        // These ask Windows as well.
        device_path: fn(HANDLE) -> Option<String>,
        physical: fn(&str) -> Option<PhysicalDevice>,
        present: fn() -> io::Result<Vec<String>>,
        open: Opener,
    }

    impl State {
        /// The way out of the window for a key.
        fn pass(&mut self, press: KeyPress, state: KeyState) {
            let form = match state {
                KeyState::Down => press,
                KeyState::Up => self.said.get(&press).copied().unwrap_or(press),
            };
            if let Some(heard) = self.needs.heard(form, state) {
                if let Heard::Key(told, _) = heard {
                    match state {
                        KeyState::Down => self.said.insert(press, told),
                        KeyState::Up => self.said.remove(&press),
                    };
                }
                (self.on_key)(heard);
            }
            if state == KeyState::Up && self.needs.activity && !self.merge.any_down() {
                (self.on_key)(Heard::AllUp);
            }
        }

        /// Releases the keys that are no longer held, then says for the sleep mode what Windows says of the others.
        fn check_held(&mut self, held: impl Fn(u16) -> bool) {
            let up = self.merge.release_missing(&held);
            self.release(up);
            if !self.needs.activity {
                return;
            }
            if !self.merge.any_down() {
                (self.on_key)(Heard::AllUp);
            } else if self.merge.confirmed(held) {
                (self.on_key)(Heard::Held);
            }
        }

        /// For the sleep mode, when no key is down: the engine may still count one without a name, whose release was
        /// heard while this was not wanted, and it asks about none of those.
        fn say_if_all_up(&mut self) {
            if self.needs.activity && !self.merge.any_down() {
                (self.on_key)(Heard::AllUp);
            }
        }

        /// Gives up every key passed on as down, whatever is wanted by now. The engine forgot its keys when it
        /// stopped wanting them all, but may since want them again and have taken a press that was still on its way.
        fn let_go(&mut self) {
            for press in mem::take(&mut self.said).into_values() {
                (self.on_key)(Heard::LetGo(press));
            }
        }

        /// One of two asks Windows about the keys down, never both. The engine does while it has one by name
        /// ([`super::RawInputHandle::check_held`]). Else the window does, in every mode, for a key that waits for Raw
        /// Input's release, such as one pressed for the Caps Lock light or the sleep mode, or one let go on the board
        /// whose copy was dropped: on a timer that runs only while there is one. What the engine counts without a name
        /// decides nothing here: what is wanted may have changed since the press, so it may not count it at all.
        fn watch_held(&mut self) {
            let wanted = self.said.is_empty() && self.merge.raw_keys().next().is_some();
            if wanted == self.held_timer {
                return;
            }
            // SAFETY: a timer of a window of this thread, which gets the WM_TIMER.
            unsafe {
                if wanted {
                    self.held_timer = SetTimer(self.hwnd, HELD_TIMER, HELD_MS, None) != 0;
                } else {
                    KillTimer(self.hwnd, HELD_TIMER);
                    self.held_timer = false;
                }
            }
        }

        fn release(&mut self, keys: Vec<impl Into<KeyPress>>) {
            for key in keys {
                self.pass(key.into(), KeyState::Up);
            }
        }

        /// The tick runs while a Raw Input press waits for its board, and never otherwise.
        fn watch_waiting(&mut self) {
            let wanted = self.merge.waits();
            if wanted == self.wait_timer {
                return;
            }
            // SAFETY: a timer of a window of this thread, which gets the WM_TIMER.
            unsafe {
                if wanted {
                    self.wait_timer = SetTimer(self.hwnd, WAIT_TIMER, WAIT_MS, None) != 0;
                } else {
                    KillTimer(self.hwnd, WAIT_TIMER);
                    self.wait_timer = false;
                }
            }
        }

        /// `WM_TIMER`: what waited long enough for a board's report is passed on as it is.
        fn flush_waiting(&mut self) {
            for (press, state) in self.merge.flush() {
                self.pass(press, state);
            }
        }

        /// The key interface `id` is closed: its keys go up.
        fn closed(&mut self, id: u32) {
            let up = self.merge.close(id);
            self.release(up);
        }

        /// Closes the key interfaces, then releases and forgets every key. What their readers have posted is then
        /// of no open interface, and dropped.
        fn forget(&mut self) {
            self.boards.close();
            let down = self.merge.clear();
            self.release(down);
            self.shut = true;
        }

        /// Whether keys are wanted and the user is at their own unlocked desktop, at this PC's screen and keyboard,
        /// with the display on. What cannot be told counts against it.
        fn allowed(&self) -> bool {
            self.registered && !self.locked && self.lit == Some(true) && self.asks.at_desktop()
        }

        /// Opens and closes key interfaces to match what is plugged in. They are open only while [`Self::allowed`].
        fn sync(&mut self) {
            let was_shut = self.shut;
            self.shut = !self.allowed();
            if !self.shut || !self.worth_a_recheck() {
                self.stop_rechecks();
            }
            if self.shut {
                for id in self.boards.close() {
                    self.closed(id);
                }
                return;
            }
            if was_shut {
                self.boards.retry();
            }
            let (hwnd, asks) = (self.hwnd as isize, self.asks);
            let changes = self.boards.sync(
                self.present,
                self.open,
                move || asks.at_desktop(),
                |id| move |report| post_report(hwnd, id, report),
            );
            for id in changes.closed {
                self.closed(id);
            }
            for (id, path) in changes.opened {
                let usb = parse_hid_path(&path).map_or((0, 0), |u| (u.vid, u.pid));
                self.merge.open(id, (self.physical)(&path), usb);
            }
        }

        /// Whether keys are wanted, the display is known to be on and no notice says locked: what else keeps the
        /// interfaces shut may pass without a notice.
        fn worth_a_recheck(&self) -> bool {
            self.registered && !self.locked && self.lit == Some(true)
        }

        /// [`Self::sync`] for a notice of a session or desktop switch. It may come before Windows answers that the
        /// user is back, and be the last one.
        fn sync_after_notice(&mut self) {
            self.stop_rechecks();
            self.sync();
            self.recheck_later();
        }

        /// After a refused report or a notice: when the interfaces are shut and no other notice may say that they can
        /// open, asks a few times more, with growing waits. No timer runs otherwise.
        fn recheck_later(&mut self) {
            if self.shut && self.worth_a_recheck() && self.recheck.is_none() {
                self.start_recheck(0);
            }
        }

        /// Starts the timer of the recheck after `made` others; none after the last.
        fn start_recheck(&mut self, made: usize) {
            self.recheck = RECHECK_MS.get(made).and_then(|&wait| {
                // SAFETY: a window of this thread, which gets the WM_TIMER.
                let started = unsafe { SetTimer(self.hwnd, RECHECK_TIMER, wait, None) } != 0;
                started.then_some(made)
            });
        }

        fn stop_rechecks(&mut self) {
            if self.recheck.take().is_some() {
                // SAFETY: a timer of a window of this thread.
                unsafe { KillTimer(self.hwnd, RECHECK_TIMER) };
            }
        }

        /// `WM_TIMER`: a recheck is due.
        fn recheck(&mut self) {
            let Some(made) = self.recheck else {
                return;
            };
            self.stop_rechecks();
            self.sync();
            if self.shut && self.worth_a_recheck() {
                self.start_recheck(made + 1);
            }
        }

        /// `WM_WTSSESSION_CHANGE`: this session locked, unlocked, or moved to or from a screen. Whatever it was, the
        /// interfaces are closed, so nothing they reported before it is used after it.
        fn session_changed(&mut self, code: u32) {
            match code {
                WTS_SESSION_LOCK => self.locked = true,
                WTS_SESSION_UNLOCK => self.locked = false,
                _ => {}
            }
            self.forget();
            // After a disconnect Windows may still name this session: nothing is opened on this notice.
            if matches!(code, WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT) {
                self.stop_rechecks();
            } else {
                self.sync_after_notice();
            }
        }

        /// Whether what the reader `id` read may be used. Asked again here: the report may have waited while the user
        /// left.
        fn board_allowed(&mut self, id: u32) -> bool {
            if self.allowed() {
                return true;
            }
            // One of a reader closed since is old news: no reason to ask again.
            let open = self.boards.holds(id);
            self.forget();
            if open {
                self.recheck_later();
            }
            false
        }

        /// A key on a board's interface, at the matrix place `cell`.
        fn board_key(&mut self, id: u32, usage: u8, cell: (u8, u8), down: bool) {
            if !self.board_allowed(id) {
                return;
            }
            // `Fn` is no key to Windows: it is told of by board, apart from the keys.
            if usage == Usages::FN {
                self.boards.hold_fn(id, down && self.needs.fn_held);
                return;
            }
            if let Some(key) = key_from_usage(usage)
                && let Some((press, state)) = self.merge.board(id, cell, key, down)
            {
                self.pass(press, state);
            }
        }

        /// A press that says something of a board's key lock, made in the round whose low byte is `round`. Only what
        /// changes a lock of that board leaves the window, and without the light for locked keys nothing of it is kept
        /// either.
        fn board_stroke(&mut self, id: u32, stroke: Stroke, round: u8) {
            // One of another round was posted before the light went off.
            let current = self.needs.locks && round == self.needs.lock_round as u8;
            if !current || !self.board_allowed(id) {
                return;
            }
            if let Some(pressed) = self.boards.stroke(id, stroke) {
                self.tell_locks(Some(pressed));
            }
        }

        /// A key that switches the profile was let go on a board. Only that of the board a window shows leaves the
        /// window, or of any board for the light for profiles, and without its key or place.
        fn board_profile(&mut self, id: u32) {
            let shown = self
                .boards
                .usb_of(id)
                .filter(|&board| self.needs.every_profile || self.needs.profile_of == Some(board));
            if let Some(board) = shown
                && self.board_allowed(id)
            {
                (self.on_board)(BoardEvent::Profile { board });
            }
        }

        /// Takes what is wanted of the keys.
        fn set_needs(&mut self, needs: KeyNeeds) {
            if needs.lock_round != self.needs.lock_round {
                self.boards.locks.clear();
            }
            let wanted = &self.boards.wanted;
            wanted.locks.set(needs.locks.then_some(needs.lock_round));
            wanted.fn_held.store(needs.fn_held, Ordering::SeqCst);
            wanted.profile.store(
                needs.profile_of.is_some() || needs.every_profile,
                Ordering::SeqCst,
            );
            if !needs.fn_held {
                self.boards.release_fn();
            }
            self.needs = needs;
        }

        /// Says what is locked, all of it, while that is wanted: when it is not what was said last, or the press
        /// `pressed` (a board's ids and the place) changed it. The window alone keeps it.
        fn tell_locks(&mut self, pressed: Option<((u16, u16), (u8, u8))>) {
            if !self.needs.locks {
                return;
            }
            let now = (self.needs.lock_round, self.boards.locked());
            if pressed.is_none() && self.told.as_ref() == Some(&now) {
                return;
            }
            self.told = Some(now.clone());
            let (round, boards) = now;
            (self.on_board)(BoardEvent::Locks {
                round,
                boards,
                pressed,
            });
        }

        /// Says on which boards `Fn` is held, all of them, when that is not what was said last, or is asked for anew.
        /// The window alone keeps it, so whatever ends a reader ends its board's `Fn` too.
        fn tell_fn(&mut self) {
            // It runs after every message: nothing is looked up for a light that is off.
            if !self.needs.fn_held && self.told_fn.is_empty() {
                return;
            }
            let held = self.boards.fn_held();
            if mem::take(&mut self.tell_fn_anew) || held != self.told_fn {
                self.told_fn.clone_from(&held);
                (self.on_board)(BoardEvent::Fn { boards: held });
            }
        }

        /// The reader `id` read a change while it may not be used, and is done. Its release may be what it dropped,
        /// so every key goes up; the interfaces are opened anew where allowed.
        fn refused(&mut self, id: u32) {
            // One of a reader closed since is old news.
            if self.boards.holds(id) {
                self.forget();
                self.sync();
                self.recheck_later();
            }
        }

        /// The Raw Input keyboard with the handle `device` is gone, and Windows may give the handle to another: what
        /// is known of it is forgotten.
        fn raw_removed(&mut self, device: usize) {
            if let Some(devices) = &mut self.devices {
                devices.remove(&device);
            }
            let up = self.merge.remove(device);
            self.release(up);
        }

        /// A make or break from Raw Input, of the device with the handle `device`.
        fn raw_key(&mut self, key: KeyId, vkey: u16, is_break: bool, device: HANDLE) {
            if !self.registered {
                return;
            }
            // A key reaches us: the user may be back without any notice having said so.
            if self.shut {
                self.sync();
            }
            let (path_of, physical) = (self.device_path, self.physical);
            let devices = &mut self.devices;
            let from = move || {
                let ask = || physical(&path_of(device)?);
                match devices {
                    Some(known) => *known.entry(device as usize).or_insert_with(ask),
                    None => ask(),
                }
            };
            let (device, placing) = (device as usize, self.needs.every_key);
            let event = self.merge.raw(key, vkey, is_break, device, from, placing);
            if let Some((press, state)) = event {
                self.pass(press, state);
            }
        }
    }

    fn with_state(f: impl FnOnce(&mut State)) {
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                f(state);
                state.watch_held();
                state.watch_waiting();
                state.tell_locks(None);
                state.tell_fn();
            }
        });
    }

    /// On a reader's thread. `false`: not posted (the window's queue is full), so the reader has to say it again.
    fn post_report(hwnd: isize, id: u32, report: Report) -> bool {
        let (msg, lparam) = match report {
            Report::Key {
                usage,
                at: (row, col),
                down,
            } => {
                let down = if down { BOARD_DOWN } else { 0 };
                let at = LPARAM::from(row) << 16 | LPARAM::from(col & 0x7F) << 9;
                (WM_BOARD_KEY, at | LPARAM::from(usage) | down)
            }
            Report::Board(stroke, round) => {
                let ((row, col), typed) = match stroke {
                    Stroke::Lock(at) => (at, 0),
                    Stroke::Typed(at) => (at, 1),
                };
                let at = LPARAM::from(row) << 8 | LPARAM::from(col);
                let round = LPARAM::from(round as u8) << 24;
                (WM_BOARD_STROKE, round | typed << 16 | at)
            }
            Report::Lost(error) => (WM_BOARD_LOST, error as LPARAM),
            Report::Refused => (WM_BOARD_REFUSED, 0),
            Report::Ready => (WM_BOARD_READY, 0),
            Report::Profile => (WM_BOARD_PROFILE, 0),
        };
        // SAFETY: PostMessageW takes any handle value; a window that is gone makes it fail.
        unsafe { PostMessageW(hwnd as HWND, msg, id as WPARAM, lparam) != 0 }
    }

    /// Whether the desktop that has the input is the user's own. Another one cannot be opened, or has another name.
    fn on_default_desktop() -> bool {
        // SAFETY: the current user's desktop, not inherited, to read its name.
        let desktop = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
        if desktop.is_null() {
            return false;
        }
        let mut name = [0u16; 16]; // a longer name fails the call, and is not "Default" anyway
        // SAFETY: `name` has the size passed, in bytes; the handle is open and closed once.
        let read = unsafe {
            let read = GetUserObjectInformationW(
                desktop,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                mem::size_of_val(&name) as u32,
                ptr::null_mut(),
            );
            CloseDesktop(desktop);
            read
        };
        read != 0 && is_default_name(&name)
    }

    /// Whether the NUL-terminated `name` is "Default", in any case.
    fn is_default_name(name: &[u16]) -> bool {
        let name = name.iter().take_while(|&&c| c != 0);
        name.map(|&c| u8::try_from(c).map_or(0, |c| c.to_ascii_lowercase()))
            .eq(b"default".iter().copied())
    }

    /// The input moved to another desktop, or back.
    unsafe extern "system" fn desktop_switched(
        _hook: HWINEVENTHOOK,
        _event: u32,
        _hwnd: HWND,
        _object: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        // Closed first: the input may have left and come back since a report was posted.
        with_state(|state| {
            state.forget();
            state.sync_after_notice();
        });
    }

    thread_local! {
        // The window procedure is a bare function; the state lives where it can find it, on the window's thread.
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    }

    /// What other threads ask of the window's thread. It is kept here and the thread only signalled: a signal is not
    /// lost the way a posted message is when a queue is full.
    #[derive(Debug)]
    pub struct Control {
        /// [`KeyNeeds`] as last asked for, and `LAPSED`.
        needs: AtomicU64,
        /// [`KeyNeeds::profile_of`], which the bits above have no room for: `1 << 32 | vid << 16 | pid`, 0 for none.
        profile_of: AtomicU64,
        /// Where `Fn` is held is to be told anew.
        tell_fn_anew: AtomicBool,
        stop: AtomicBool,
        /// Set after any of these changed; the thread resets it before it looks at them.
        wake: OwnedHandle,
    }

    impl Control {
        fn new() -> io::Result<Self> {
            // SAFETY: a manual-reset, unsignalled, unnamed event with default security.
            let wake = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            if wake.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self {
                needs: AtomicU64::new(0),
                profile_of: AtomicU64::new(0),
                tell_fn_anew: AtomicBool::new(false),
                stop: AtomicBool::new(false),
                // SAFETY: a new handle that nothing else owns.
                wake: unsafe { OwnedHandle::from_raw_handle(wake) },
            })
        }

        pub fn set_needs(&self, needs: KeyNeeds) {
            let mut bits = 0;
            if needs.every_key {
                bits |= EVERY_KEY;
            }
            if needs.caps_lock {
                bits |= CAPS_LOCK;
            }
            if needs.activity {
                bits |= ACTIVITY;
            }
            if needs.locks {
                bits |= LOCKS;
            }
            if needs.fn_held {
                bits |= FN_HELD;
            }
            if needs.every_profile {
                bits |= EVERY_PROFILE;
            }
            bits |= u64::from(needs.lock_round) << LOCK_ROUND;
            let profile_of = needs.profile_of.map_or(0, |(vid, pid)| {
                1 << 32 | u64::from(vid) << 16 | u64::from(pid)
            });
            self.profile_of.store(profile_of, Ordering::SeqCst);
            // A lapse stays noted until the window takes it, whatever is asked for after it.
            let _ = self
                .needs
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |old| {
                    let lapsed = if needs.every_key {
                        old & LAPSED
                    } else {
                        LAPSED
                    };
                    Some(bits | lapsed)
                });
            self.wake();
        }

        pub fn tell_fn_anew(&self) {
            self.tell_fn_anew.store(true, Ordering::SeqCst);
            self.wake();
        }

        /// The needs as they are now, and whether every key stopped being wanted since the last call.
        fn take_needs(&self) -> (KeyNeeds, bool) {
            let bits = self.needs.fetch_and(!LAPSED, Ordering::SeqCst);
            let profile_of = self.profile_of.load(Ordering::SeqCst);
            let needs = KeyNeeds {
                every_key: bits & EVERY_KEY != 0,
                caps_lock: bits & CAPS_LOCK != 0,
                activity: bits & ACTIVITY != 0,
                locks: bits & LOCKS != 0,
                lock_round: (bits >> LOCK_ROUND) as u32,
                fn_held: bits & FN_HELD != 0,
                profile_of: (profile_of != 0)
                    .then_some(((profile_of >> 16) as u16, profile_of as u16)),
                every_profile: bits & EVERY_PROFILE != 0,
            };
            (needs, bits & LAPSED != 0)
        }

        fn stop(&self) {
            self.stop.store(true, Ordering::SeqCst);
            self.wake();
        }

        fn wake(&self) {
            // SAFETY: the event is open as long as `self`.
            unsafe { SetEvent(self.wake.as_raw_handle()) };
        }
    }

    /// A [`Window`] on a thread of its own, with its own message loop: whatever the thread that installed it is
    /// waiting for, a lock or a switch closes the key interfaces at once.
    pub struct Thread {
        hwnd: isize,
        control: Arc<Control>,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl Thread {
        pub fn spawn(
            interfaces: Interfaces,
            on_key: Box<dyn Fn(Heard) + Send>,
            on_board: Box<dyn Fn(BoardEvent) + Send>,
        ) -> io::Result<Self> {
            Self::spawn_held(interfaces, on_key, on_board, || {})
        }

        /// `hold` runs on the new thread before its loop does: tests keep the loop from running with it.
        fn spawn_held(
            interfaces: Interfaces,
            on_key: Box<dyn Fn(Heard) + Send>,
            on_board: Box<dyn Fn(BoardEvent) + Send>,
            hold: impl FnOnce() + Send + 'static,
        ) -> io::Result<Self> {
            let control = Arc::new(Control::new()?);
            let (made, wait) = mpsc::channel();
            let thread = thread::Builder::new().name("lampkey-input".into()).spawn({
                let control = Arc::clone(&control);
                move || match Window::new(interfaces, on_key, on_board) {
                    Ok(window) => {
                        let _ = made.send(Ok(window.hwnd()));
                        hold();
                        run_messages(window.hwnd, &control);
                    }
                    Err(e) => {
                        let _ = made.send(Err(e));
                    }
                }
            })?;
            Ok(Self {
                hwnd: wait.recv().map_err(io::Error::other)??,
                control,
                thread: Some(thread),
            })
        }

        pub fn hwnd(&self) -> isize {
            self.hwnd
        }

        pub fn control(&self) -> Arc<Control> {
            Arc::clone(&self.control)
        }
    }

    impl Drop for Thread {
        fn drop(&mut self) {
            self.control.stop();
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// The window's loop, until `control` says stop. It sleeps until a message or `control` wakes it.
    fn run_messages(hwnd: HWND, control: &Control) {
        let wake = control.wake.as_raw_handle();
        // SAFETY: MSG is plain data; zero is a valid value.
        let mut msg: MSG = unsafe { mem::zeroed() };
        loop {
            // Asked before each message: a wait for both names the messages while some are queued.
            // SAFETY: the event is open as long as `control`.
            if unsafe { WaitForSingleObject(wake, 0) } == WAIT_OBJECT_0 {
                // Reset first: what is asked after this signals again.
                // SAFETY: as above.
                unsafe { ResetEvent(wake) };
                if control.stop.load(Ordering::SeqCst) {
                    break;
                }
                take(hwnd, control);
            }
            // SAFETY: a valid out pointer; the messages of every window of this thread. Sent ones and hooks are
            // handled inside the call, which then may have no message to give.
            if unsafe { PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                // SAFETY: the message PeekMessageW just filled in.
                unsafe { DispatchMessageW(&msg) };
                continue;
            }
            // SAFETY: one open event handle. The queue is empty, so only news in it ends the wait.
            let woke = unsafe { MsgWaitForMultipleObjectsEx(1, &wake, INFINITE, QS_ALLINPUT, 0) };
            if woke == WAIT_FAILED {
                log::warn!("cannot wait for key events: {}", io::Error::last_os_error());
                break;
            }
        }
    }

    pub struct Window {
        hwnd: HWND,
        /// Arrivals and removals of HID interfaces, for the key interfaces.
        notification: HDEVNOTIFY,
        /// Desktop switches, for the key interfaces.
        hook: HWINEVENTHOOK,
        /// Whether Windows tells the window of locks and session switches.
        session: bool,
        /// The registration that tells the window of the display.
        display: Option<HPOWERNOTIFY>,
    }

    impl Window {
        pub fn new(interfaces: Interfaces, on_key: OnKey, on_board: OnBoard) -> io::Result<Self> {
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
            let mut notification = ptr::null_mut();
            let mut hook = ptr::null_mut();
            let mut session = false;
            let mut on_default: fn() -> bool = on_default_desktop;
            let interfaces_empty = interfaces.is_empty();
            if !interfaces_empty {
                notification = system_events::watch_interfaces(hwnd, GUID_DEVINTERFACE_HID);
                if notification.is_null() {
                    // A board plugged in later is then read only once keys are wanted anew.
                    log::warn!(
                        "no HID device notifications: {}",
                        io::Error::last_os_error()
                    );
                }
                // SAFETY: an out-of-context hook needs no module; it calls back on this thread, in its loop.
                hook = unsafe {
                    SetWinEventHook(
                        EVENT_SYSTEM_DESKTOPSWITCH,
                        EVENT_SYSTEM_DESKTOPSWITCH,
                        ptr::null_mut(),
                        Some(desktop_switched),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT,
                    )
                };
                if hook.is_null() {
                    // A UAC prompt would go unnoticed: the interfaces stay closed.
                    log::warn!("no desktop switch notifications, keys come from Raw Input alone");
                    on_default = || false;
                }
                // Without them a lock would go unnoticed: the interfaces stay closed.
                session = system_events::watch_session(hwnd);
            }
            // Asked after the registration, so no change in between is lost.
            let locked = !(session && system_events::session_locked() == Some(false));
            STATE.with(|s| {
                *s.borrow_mut() = Some(State {
                    hwnd,
                    on_key,
                    on_board,
                    told: None,
                    told_fn: Vec::new(),
                    tell_fn_anew: false,
                    merge: KeyMerge::default(),
                    boards: Boards::new(interfaces),
                    registered: false,
                    needs: KeyNeeds::default(),
                    said: BTreeMap::new(),
                    held_timer: false,
                    wait_timer: false,
                    locked,
                    lit: None,
                    shut: true,
                    recheck: None,
                    asks: Asks {
                        session_locked: system_events::session_locked,
                        on_console: system_events::on_console,
                        on_default,
                    },
                    devices: (!notification.is_null()).then(BTreeMap::new),
                    device_path,
                    physical: physical_device::of_interface,
                    present: present_hid,
                    open: open_device,
                })
            });
            // Asked for once the state is there to take it: Windows says the current one right away.
            let mut display = None;
            if !interfaces_empty {
                display = system_events::watch_display(hwnd)
                    .inspect_err(|e| {
                        log::warn!(
                            "no display power notifications, keys come from Raw Input alone: {e}"
                        );
                    })
                    .ok();
            }
            Ok(Self {
                hwnd,
                notification,
                hook,
                session,
                display,
            })
        }

        pub fn hwnd(&self) -> isize {
            self.hwnd as isize
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            apply(self.hwnd, false);
            if self.session {
                system_events::unwatch_session(self.hwnd);
            }
            if let Some(display) = self.display.take() {
                system_events::unwatch_display(display);
            }
            // SAFETY: the handles were made by `new` on this thread and are released once.
            unsafe {
                if !self.hook.is_null() {
                    UnhookWinEvent(self.hook);
                }
                if !self.notification.is_null() {
                    UnregisterDeviceNotification(self.notification);
                }
                DestroyWindow(self.hwnd);
            }
            STATE.with(|s| *s.borrow_mut() = None);
        }
    }

    pub fn post_check_held(hwnd: isize) {
        // SAFETY: PostMessageW takes any handle value; a window that is gone makes it fail, which is ignored: the
        // caller asks again while a key is down.
        unsafe { PostMessageW(hwnd as HWND, WM_CHECK_HELD, 0, 0) };
    }

    fn check_held() {
        with_state(|state| {
            // SAFETY: takes any virtual key; negative (the high bit) means it is down now.
            let held = |vkey: u16| unsafe { GetAsyncKeyState(vkey.into()) } < 0;
            state.check_held(held);
        });
    }

    /// Takes what `control` asks for, on `hwnd`'s thread.
    fn take(hwnd: HWND, control: &Control) {
        // Taken before the needs: whoever asks for it has set them before.
        let anew = control.tell_fn_anew.swap(false, Ordering::SeqCst);
        let (needs, lapsed) = control.take_needs();
        if lapsed {
            with_state(State::let_go);
        }
        want(hwnd, needs);
        with_state(|state| {
            state.tell_fn_anew |= anew;
            state.say_if_all_up();
        });
    }

    /// Takes `needs` on `hwnd`'s thread: first what may leave the window, then the registration.
    fn want(hwnd: HWND, needs: KeyNeeds) {
        with_state(|state| state.set_needs(needs));
        apply(hwnd, needs.any());
    }

    /// Registers or removes the keyboard on `hwnd`'s thread; does nothing when the state already holds.
    fn apply(hwnd: HWND, on: bool) {
        let mut changed = false;
        with_state(|state| {
            if state.registered != on {
                state.forget();
                changed = true;
            }
        });
        if !changed {
            return;
        }
        let device = RAWINPUTDEVICE {
            usUsagePage: USAGE_PAGE_GENERIC,
            usUsage: USAGE_KEYBOARD,
            // RIDEV_DEVNOTIFY: WM_INPUT_DEVICE_CHANGE says which handle is gone. RIDEV_REMOVE stands alone.
            dwFlags: if on {
                RIDEV_INPUTSINK | RIDEV_DEVNOTIFY
            } else {
                RIDEV_REMOVE
            },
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
        with_state(|state| {
            state.registered = on;
            state.sync();
        });
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_WTSSESSION_CHANGE => {
                with_state(|state| state.session_changed(wparam as u32));
                0
            }
            WM_POWERBROADCAST => {
                if let Some(event) = system_events::display_change(wparam, lparam) {
                    with_state(|state| {
                        state.lit = Some(event == PowerEvent::DisplayOn);
                        state.sync();
                    });
                }
                1 // TRUE
            }
            WM_CHECK_HELD => {
                check_held();
                0
            }
            WM_BOARD_KEY => {
                let down = lparam & BOARD_DOWN != 0;
                let cell = ((lparam >> 16) as u8, (lparam >> 9) as u8 & 0x7F);
                with_state(|state| state.board_key(wparam as u32, lparam as u8, cell, down));
                0
            }
            WM_BOARD_STROKE => {
                let [col, row, typed, round, ..] = lparam.to_le_bytes();
                let stroke = if typed != 0 {
                    Stroke::Typed((row, col))
                } else {
                    Stroke::Lock((row, col))
                };
                with_state(|state| state.board_stroke(wparam as u32, stroke, round));
                0
            }
            WM_BOARD_PROFILE => {
                with_state(|state| state.board_profile(wparam as u32));
                0
            }
            WM_BOARD_LOST => {
                with_state(|state| {
                    let id = wparam as u32;
                    if let Some(first) = state.boards.lost(id) {
                        log_lost(first, lparam as i32);
                        state.closed(id);
                        // It may be gone, also where no notice of that comes.
                        state.boards.forget_gone(state.present);
                    }
                });
                0
            }
            // It names no key, so nothing is asked about where the user is.
            WM_BOARD_READY => {
                with_state(|state| state.merge.ready(wparam as u32));
                0
            }
            WM_BOARD_REFUSED => {
                with_state(|state| state.refused(wparam as u32));
                0
            }
            WM_TIMER if wparam == RECHECK_TIMER => {
                with_state(State::recheck);
                0
            }
            WM_TIMER if wparam == HELD_TIMER => {
                check_held();
                0
            }
            WM_TIMER if wparam == WAIT_TIMER => {
                with_state(State::flush_waiting);
                0
            }
            // The arrivals, one for each keyboard at the registration, say nothing that is needed.
            WM_INPUT_DEVICE_CHANGE => {
                if wparam as u32 == GIDC_REMOVAL {
                    with_state(|state| state.raw_removed(lparam as usize));
                }
                0
            }
            WM_DEVICECHANGE => {
                let kind = wparam as u32;
                if let Some(path) = system_events::interface_path(kind, lparam) {
                    with_state(|state| {
                        // A handle may name another device from now on.
                        if let Some(devices) = &mut state.devices {
                            devices.clear();
                        }
                        // Any other device is no reason to ask the boards again.
                        if !state.boards.concerns(&path) {
                            return;
                        }
                        // These notices are sent, so they overtake what a dead reader has posted: a removed path
                        // is closed here, whether or not it is back already.
                        if kind == DBT_DEVICEREMOVECOMPLETE {
                            if let Some(id) = state.boards.removed(&path) {
                                state.closed(id);
                            }
                        } else {
                            state.boards.arrived(&path);
                        }
                        state.sync();
                    });
                }
                1 // TRUE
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
        let is_break = kb.Flags & RI_KEY_BREAK != 0;
        with_state(|state| state.raw_key(key, kb.VKey, is_break, raw.header.hDevice));
    }

    /// The interface path of the keyboard a Raw Input record came from; `None` for injected input.
    fn device_path(device: HANDLE) -> Option<String> {
        let mut name = [0u16; 260];
        let mut len = name.len() as u32;
        // SAFETY: `name` has `len` characters; a handle that is no device makes the call fail.
        let copied = unsafe {
            GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, name.as_mut_ptr().cast(), &mut len)
        };
        if copied == u32::MAX {
            return None; // failed
        }
        Some(U16CStr::from_slice_truncate(&name).ok()?.to_string_lossy())
    }

    #[cfg(test)]
    mod tests {
        use std::{
            cell::{Cell, RefCell},
            fs::File,
            io::Write,
            rc::Rc,
            sync::{Mutex, MutexGuard, PoisonError},
            time::{Duration, Instant},
        };

        use led_core::{Cells, KeyInterface, provider::UsbMatch};
        use windows_sys::{
            Win32::UI::{
                Input::GetRegisteredRawInputDevices,
                WindowsAndMessaging::{
                    DBT_DEVICEARRIVAL, GIDC_ARRIVAL, GIDC_REMOVAL, IsWindow, KillTimer,
                    MWMO_INPUTAVAILABLE, PBT_POWERSETTINGCHANGE, PM_NOREMOVE, SMTO_NORMAL,
                    SendMessageTimeoutW, SendMessageW, WM_INPUT_DEVICE_CHANGE, WM_NULL, WM_TIMER,
                    WTS_CONSOLE_CONNECT,
                },
            },
            core::GUID,
        };

        use super::*;
        use crate::vendor_keys::imp::{
            MAX_TRIES,
            tests::{one_key, pipe},
        };

        /// Records the keys the window passes on.
        fn keys_to(seen: &Seen) -> OnKey {
            let sink = Rc::clone(seen);
            Box::new(move |heard| {
                if let Heard::Key(key, state) = heard {
                    sink.borrow_mut().push((key.key, state));
                }
            })
        }

        /// What was heard, without the places of the boards' presses.
        fn unplaced(heard: Heard) -> Heard {
            match heard {
                Heard::Key(press, state) => Heard::Key(press.key.into(), state),
                Heard::LetGo(press) => Heard::LetGo(press.key.into()),
                other => other,
            }
        }

        /// The Raw Input registration is the process's, not the window's: one test at a time.
        fn registration() -> MutexGuard<'static, ()> {
            static REGISTRATION: Mutex<()> = Mutex::new(());
            REGISTRATION.lock().unwrap_or_else(PoisonError::into_inner)
        }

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

        fn no_event() -> OnBoard {
            Box::new(|_| {})
        }

        fn keyboards() -> usize {
            registered()
                .iter()
                .filter(|d| d.usUsagePage == USAGE_PAGE_GENERIC && d.usUsage == USAGE_KEYBOARD)
                .count()
        }

        #[test]
        fn board_messages_become_key_events_and_a_lock_releases_them() {
            let _one = registration();
            let seen = Seen::default();
            let window = Window::new(Vec::new(), keys_to(&seen), no_event()).unwrap();
            // SAFETY: a window of this thread, so SendMessageW calls its procedure directly.
            let send =
                |msg, wparam, lparam| unsafe { SendMessageW(window.hwnd, msg, wparam, lparam) };
            with_state(|s| {
                (s.registered, s.locked, s.lit) = (true, false, Some(true));
                s.needs = KeyNeeds::ALL;
                s.asks = Asks {
                    session_locked: || Some(false),
                    on_console: || true,
                    on_default: || true,
                };
                s.merge.open(7, Some(1), USB);
            });

            send(WM_BOARD_KEY, 7, 0x04 | BOARD_DOWN);
            send(WM_BOARD_KEY, 7, 0x04);
            send(WM_BOARD_KEY, 7, 0x2C | BOARD_DOWN);
            send(WM_BOARD_KEY, 8, 0x05 | BOARD_DOWN); // no such board
            send(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 0);
            send(WM_BOARD_KEY, 7, 0x2C | BOARD_DOWN); // still on its way at the lock
            use KeyState::{Down, Up};
            assert_eq!(
                *seen.borrow(),
                [
                    (KeyId::KeyA, Down),
                    (KeyId::KeyA, Up),
                    (KeyId::Space, Down),
                    (KeyId::Space, Up),
                ]
            );
        }

        #[test]
        fn with_only_the_caps_lock_light_no_other_key_leaves_the_window() {
            let _one = registration();
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let on_key: OnKey = Box::new(move |heard| sink.borrow_mut().push(unplaced(heard)));
            let window = Window::new(Vec::new(), on_key, no_event()).unwrap();
            want(window.hwnd, CAPS_ONLY);
            assert_eq!(keyboards(), 1);
            with_state(|s| {
                (s.locked, s.lit) = (false, Some(true));
                s.asks = Asks {
                    session_locked: || Some(false),
                    on_console: || true,
                    on_default: || true,
                };
                s.merge.open(7, Some(1), USB);
            });
            // SAFETY: a window of this thread, so SendMessageW calls its procedure directly.
            let send =
                |wparam, lparam| unsafe { SendMessageW(window.hwnd, WM_BOARD_KEY, wparam, lparam) };
            // A and Caps Lock on the board's interface, Z through Raw Input.
            for usage in [0x04, 0x39] {
                send(7, usage | BOARD_DOWN);
                send(7, usage);
            }
            with_state(|s| {
                s.raw_key(KeyId::KeyZ, 0, false, ptr::null_mut());
                s.raw_key(KeyId::KeyZ, 0, true, ptr::null_mut());
            });
            assert_eq!(
                *seen.borrow(),
                [
                    Heard::Press,
                    Heard::Key(KeyId::CapsLock.into(), KeyState::Down),
                    Heard::Key(KeyId::CapsLock.into(), KeyState::Up),
                    Heard::Press,
                ]
            );
        }

        const CAPS_ONLY: KeyNeeds = KeyNeeds {
            every_key: false,
            caps_lock: true,
            activity: false,
            locks: false,
            lock_round: 0,
            fn_held: false,
            profile_of: None,
            every_profile: false,
        };
        /// F24's virtual key: no keyboard here holds it, so Windows answers that it is up.
        const NOT_HELD: u16 = 0x87;

        /// A registered window that records all it passes on, and what tells it the needs.
        fn filter_window() -> (Window, Control, Rc<RefCell<Vec<Heard>>>) {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let on_key: OnKey = Box::new(move |heard| sink.borrow_mut().push(unplaced(heard)));
            let window = Window::new(Vec::new(), on_key, no_event()).unwrap();
            let control = Control::new().unwrap();
            control.set_needs(KeyNeeds::ALL);
            take(window.hwnd, &control);
            // No key is down yet, and the window says so.
            assert_eq!(std::mem::take(&mut *seen.borrow_mut()), [Heard::AllUp]);
            (window, control, seen)
        }

        /// The sleep mode is turned on with the mouse while a key is down that was pressed for the Caps Lock light:
        /// the engine never counted that press, so the window goes on asking about it.
        #[test]
        fn a_key_pressed_before_the_sleep_mode_is_still_asked_about() {
            let _one = registration();
            let caps_and_sleep = KeyNeeds {
                activity: true,
                ..CAPS_ONLY
            };
            // The sleep mode alone, and with the effect "From the key", which wants every key.
            for needs in [caps_and_sleep, KeyNeeds::ALL] {
                let (window, control, seen) = filter_window();
                control.set_needs(CAPS_ONLY);
                take(window.hwnd, &control);
                raw(KeyId::KeyA, false);
                control.set_needs(needs);
                take(window.hwnd, &control);
                // The release is never heard: Windows says that the key is up.
                handle_next(&window, WM_TIMER, WM_TIMER);
                assert!(no_held_timer(&window), "no key is down any more");
                seen.borrow_mut().clear();
                raw(KeyId::KeyA, false);
                assert_eq!(seen.borrow().len(), 1, "no repeat: {needs:?}");

                // A tap while it was off leaves nothing for the engine to count.
                control.set_needs(CAPS_ONLY);
                take(window.hwnd, &control);
                raw(KeyId::KeyA, true);
                seen.borrow_mut().clear();
                control.set_needs(needs);
                take(window.hwnd, &control);
                assert_eq!(*seen.borrow(), [Heard::AllUp], "{needs:?}");
            }
        }

        fn raw(key: KeyId, is_break: bool) {
            with_state(|s| s.raw_key(key, NOT_HELD, is_break, ptr::null_mut()));
        }

        /// The engine releases its keys as it stops wanting them all, and may want them again before a press sent
        /// earlier reaches it: that press must be followed by its release.
        #[test]
        fn every_press_passed_on_is_let_go_when_the_engine_stops_wanting_every_key() {
            use KeyState::Down;
            let _one = registration();
            let a = |state| Heard::Key(KeyId::KeyA.into(), state);
            for between in [CAPS_ONLY, KeyNeeds::default()] {
                // The window wakes between the two changes, or only after both.
                for wakes in [true, false] {
                    let (window, control, seen) = filter_window();
                    raw(KeyId::KeyA, false);
                    control.set_needs(between);
                    if wakes {
                        take(window.hwnd, &control);
                    }
                    control.set_needs(KeyNeeds::ALL);
                    take(window.hwnd, &control);
                    let mut passed = vec![a(Down), Heard::LetGo(KeyId::KeyA.into())];
                    // The registration ended and began anew, so no key is down to the window any more.
                    if wakes && !between.any() {
                        passed.push(Heard::AllUp);
                    }
                    assert_eq!(*seen.borrow(), passed, "{between:?} {wakes}");
                }
                // Held all along and let go while not every key is wanted: nothing more is owed.
                let (window, control, seen) = filter_window();
                raw(KeyId::KeyA, false);
                control.set_needs(between);
                take(window.hwnd, &control);
                raw(KeyId::KeyA, true);
                let gone = Heard::LetGo(KeyId::KeyA.into());
                assert_eq!(*seen.borrow(), [a(Down), gone], "{between:?}");
            }
        }

        /// Whether the window has no timer of its own for held keys. Ends one that it has.
        fn no_held_timer(window: &Window) -> bool {
            // SAFETY: a window of this thread; ending a timer that is not there fails.
            unsafe { KillTimer(window.hwnd, HELD_TIMER) == 0 }
        }

        /// The engine asks only about keys it was told of. A release that went to an elevated window would otherwise
        /// leave the key down here, and its next press dropped as a repeat.
        #[test]
        fn a_lost_release_of_a_key_the_engine_does_not_know_of_is_found_by_the_window() {
            use KeyState::Down;
            let _one = registration();
            let (window, control, seen) = filter_window();
            assert!(no_held_timer(&window), "no key is down");
            raw(KeyId::KeyA, false);
            assert!(no_held_timer(&window), "the engine asks about this one");
            control.set_needs(CAPS_ONLY);
            take(window.hwnd, &control);
            raw(KeyId::KeyB, false);
            // Neither release is ever heard.
            handle_next(&window, WM_TIMER, WM_TIMER);
            assert!(no_held_timer(&window), "no key is down any more");
            raw(KeyId::KeyB, false);
            control.set_needs(KeyNeeds::ALL);
            take(window.hwnd, &control);
            raw(KeyId::KeyA, false);
            let key = |key: KeyId, state| Heard::Key(key.into(), state);
            assert_eq!(
                *seen.borrow(),
                [
                    key(KeyId::KeyA, Down),
                    Heard::LetGo(KeyId::KeyA.into()),
                    Heard::Press,
                    Heard::Press,
                    key(KeyId::KeyA, Down),
                ]
            );
        }

        /// The board reports first, so Raw Input's copy is dropped; an elevated window then takes Raw Input's release.
        #[test]
        fn a_lost_release_of_a_dropped_copy_is_found_by_the_window() {
            use KeyState::{Down, Up};
            let _one = registration();
            let (window, _control, seen) = filter_window();
            with_state(|s| {
                (s.locked, s.lit) = (false, Some(true));
                s.asks = Asks {
                    session_locked: || Some(false),
                    on_console: || true,
                    on_default: || true,
                };
                s.device_path = |_| Some(PATH.to_owned());
                s.physical = |_| Some(1);
                s.merge.open(7, Some(1), USB);
            });
            send(&window, WM_BOARD_KEY, 7, 0x04 | BOARD_DOWN);
            raw(KeyId::KeyA, false);
            send(&window, WM_BOARD_KEY, 7, 0x04);
            // Raw Input's release never comes.
            handle_next(&window, WM_TIMER, WM_TIMER);
            assert!(no_held_timer(&window), "no key is down any more");
            raw(KeyId::KeyA, false);
            // The board has named a key, so this press waits for its report, which does not come: two ticks.
            handle_next(&window, WM_TIMER, WM_TIMER);
            handle_next(&window, WM_TIMER, WM_TIMER);
            let a = |state| Heard::Key(KeyId::KeyA.into(), state);
            // All are up as the board lets go, and again as the dropped copy is forgotten.
            let up = Heard::AllUp;
            assert_eq!(*seen.borrow(), [a(Down), a(Up), up, up, a(Down)]);
        }

        /// Raw Input's press of a key that the board has not reported yet waits, and the window's own tick sends it.
        #[test]
        fn a_press_that_waits_for_its_board_goes_out_by_itself() {
            let _one = registration();
            let (window, _control, seen) = filter_window();
            with_state(|s| {
                (s.locked, s.lit) = (false, Some(true));
                s.device_path = |_| Some(PATH.to_owned());
                s.physical = |_| Some(1);
                s.merge.open(7, Some(1), USB);
            });
            // Its reader is ready, and it has named no key yet.
            send(&window, WM_BOARD_READY, 7, 0);
            raw(KeyId::KeyB, false);
            assert_eq!(*seen.borrow(), []);
            handle_next(&window, WM_TIMER, WM_TIMER);
            handle_next(&window, WM_TIMER, WM_TIMER);
            let down = Heard::Key(KeyId::KeyB.into(), KeyState::Down);
            assert_eq!(*seen.borrow(), [down]);
        }

        #[test]
        fn the_sleep_mode_hears_that_a_key_is_held_and_that_all_are_up_but_not_which() {
            let _one = registration();
            let seen = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&seen);
            let on_key: OnKey = Box::new(move |heard| sink.borrow_mut().push(unplaced(heard)));
            let window = Window::new(Vec::new(), on_key, no_event()).unwrap();
            let needs = KeyNeeds {
                activity: true,
                ..KeyNeeds::default()
            };
            want(window.hwnd, needs);
            assert_eq!(keyboards(), 1);
            let take = || std::mem::take(&mut *seen.borrow_mut());
            with_state(|s| {
                (s.locked, s.lit) = (false, Some(true));
                s.asks = Asks {
                    session_locked: || Some(false),
                    on_console: || true,
                    on_default: || true,
                };
                s.raw_key(KeyId::KeyZ, 0x5A, false, ptr::null_mut());
                s.check_held(|vkey| vkey == 0x5A);
            });
            assert_eq!(take(), [Heard::Press, Heard::Held]);
            assert!(
                !no_held_timer(&window),
                "nobody else asks about an unnamed key"
            );
            with_state(|s| s.raw_key(KeyId::KeyZ, 0x5A, true, ptr::null_mut()));
            assert_eq!(take(), [Heard::AllUp]);
            // A release that Windows alone knows of.
            with_state(|s| {
                s.raw_key(KeyId::KeyZ, 0x5A, false, ptr::null_mut());
                s.check_held(|_| false);
            });
            assert_eq!(take().last(), Some(&Heard::AllUp));
            // A key only a board reports, as under an elevated window: down, but nothing to ask Windows about.
            with_state(|s| {
                s.merge.open(7, Some(1), USB);
                s.board_key(7, 0x04, (0, 4), true);
                take();
                s.check_held(|_| true);
            });
            assert_eq!(take(), []);
        }

        #[test]
        fn the_registration_follows_the_posted_state() {
            let _one = registration();
            let seen = Seen::default();
            let window = Window::new(Vec::new(), keys_to(&seen), no_event()).unwrap();
            assert_eq!(keyboards(), 0);

            let send = |on: bool| apply(window.hwnd, on);
            send(true);
            assert_eq!(keyboards(), 1);
            let device = registered()
                .into_iter()
                .find(|d| d.usUsage == USAGE_KEYBOARD)
                .unwrap();
            assert_eq!(device.dwFlags & RIDEV_INPUTSINK, RIDEV_INPUTSINK);
            assert_eq!(device.hwndTarget, window.hwnd);
            send(true); // a repeat changes nothing
            assert_eq!(keyboards(), 1);
            send(false);
            assert_eq!(keyboards(), 0);
            assert!(seen.borrow().is_empty());

            send(true);
            drop(window);
            assert_eq!(
                keyboards(),
                0,
                "dropping the window removes the registration"
            );
        }

        const BOARD: &[UsbMatch] = &[UsbMatch {
            vid: 0x31E3,
            pid: 0x1322,
            pid_mask: 0xFFFF,
        }];
        const PATH: &str =
            r"\\?\HID#VID_31E3&PID_1322&MI_02#test#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        /// A second board of the same model.
        const SECOND_PATH: &str =
            r"\\?\HID#VID_31E3&PID_1322&MI_02#other#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        const MOUSE: &str =
            r"\\?\HID#VID_046D&PID_C52B&MI_00#test#{4d1e55b2-f16f-11cf-88cb-001111000030}";

        // What the fake Windows below answers, and how often it was asked. Each test has its own thread.
        thread_local! {
            static PLUGGED: Cell<bool> = const { Cell::new(true) };
            static SECOND: Cell<bool> = const { Cell::new(false) };
            static AT_DESKTOP: Cell<bool> = const { Cell::new(true) };
            static AT_CONSOLE: Cell<bool> = const { Cell::new(true) };
            static LOCKED: Cell<Option<bool>> = const { Cell::new(Some(false)) };
            static REFUSE: Cell<bool> = const { Cell::new(false) };
            static LISTED: Cell<usize> = const { Cell::new(0) };
            static OPENED: Cell<usize> = const { Cell::new(0) };
            static ASKED: Cell<usize> = const { Cell::new(0) };
            /// The device ends of the pipes.
            static DEVICES: RefCell<Vec<File>> = const { RefCell::new(Vec::new()) };
        }

        fn fake_list() -> io::Result<Vec<String>> {
            LISTED.set(LISTED.get() + 1);
            let first = PLUGGED.get().then(|| PATH.to_owned());
            let second = SECOND.get().then(|| SECOND_PATH.to_owned());
            Ok(first.into_iter().chain(second).collect())
        }

        fn fake_open(_: &str, _: u16) -> io::Result<Option<(OwnedHandle, usize)>> {
            OPENED.set(OPENED.get() + 1);
            if REFUSE.get() {
                return Err(io::Error::from_raw_os_error(5));
            }
            let (device, client) = pipe();
            DEVICES.with_borrow_mut(|d| d.push(device));
            Ok(Some((client, 2)))
        }

        type Seen = Rc<RefCell<Vec<(KeyId, KeyState)>>>;

        /// A window with one board, on the fake Windows above.
        fn board_window() -> (Window, Seen) {
            board_window_telling(no_event())
        }

        /// [`board_window`], with what is told of the board itself.
        fn board_window_telling(on_board: OnBoard) -> (Window, Seen) {
            let seen = Seen::default();
            let mut window =
                Window::new(vec![(BOARD, INTERFACE)], keys_to(&seen), on_board).unwrap();
            // The tests say what the display does, whatever this machine's is doing.
            system_events::unwatch_display(window.display.take().expect("display notices"));
            with_state(|s| {
                s.needs = KeyNeeds::ALL;
                s.present = fake_list;
                s.open = fake_open;
                s.physical = |_| Some(1);
                s.lit = Some(true);
                s.locked = true; // until a test says otherwise, whatever this machine's session is
                // A reader asks on its own thread, where these say "at the desktop".
                s.asks = Asks {
                    session_locked: || LOCKED.get(),
                    on_console: || AT_CONSOLE.get(),
                    on_default: || AT_DESKTOP.get(),
                };
            });
            (window, seen)
        }

        const INTERFACE: KeyInterface = KeyInterface {
            usage_page: 0xFF53,
            keys_down: one_key,
        };

        fn send(window: &Window, msg: u32, wparam: usize, lparam: LPARAM) {
            // SAFETY: a window of this thread, so SendMessageW calls its procedure directly.
            unsafe { SendMessageW(window.hwnd, msg, wparam, lparam) };
        }

        /// The `WM_POWERBROADCAST` Windows sends when the display state is `state`: 0 off, 1 on, 2 dimmed.
        fn display(window: &Window, state: u32) {
            /// A `POWERBROADCAST_SETTING` of `GUID_CONSOLE_DISPLAY_STATE`.
            #[repr(C)]
            #[allow(dead_code)] // read by the window, through the pointer
            struct Setting {
                guid: GUID,
                length: u32,
                data: u32,
            }
            let setting = Setting {
                guid: GUID::from_u128(0x6FE69556_704A_47A0_8F24_C28D936FDA47),
                length: 4,
                data: state,
            };
            let lparam = ptr::from_ref(&setting) as LPARAM;
            send(
                window,
                WM_POWERBROADCAST,
                PBT_POWERSETTINGCHANGE as usize,
                lparam,
            );
        }

        /// The `WM_WTSSESSION_CHANGE` Windows sends for this session.
        fn session(window: &Window, code: u32) {
            send(window, WM_WTSSESSION_CHANGE, code as usize, 0);
        }

        /// What the desktop switch hook does.
        fn switch_desktop() {
            // SAFETY: the callback reads none of its arguments.
            unsafe { desktop_switched(ptr::null_mut(), 0, ptr::null_mut(), 0, 0, 0, 0) };
        }

        /// The `WM_DEVICECHANGE` Windows sends for `path`.
        fn device(window: &Window, kind: u32, path: &str) {
            /// A `DEV_BROADCAST_DEVICEINTERFACE_W` with room for the name.
            #[repr(C)]
            #[allow(dead_code)] // read by the window, through the pointer
            struct Notice {
                size: u32,
                devicetype: u32,
                reserved: u32,
                class: GUID,
                name: [u16; 128],
            }
            let mut notice = Notice {
                size: mem::size_of::<Notice>() as u32,
                devicetype: 5, // DBT_DEVTYP_DEVICEINTERFACE
                reserved: 0,
                class: GUID_DEVINTERFACE_HID,
                name: [0; 128],
            };
            for (slot, unit) in notice.name.iter_mut().zip(path.encode_utf16()) {
                *slot = unit;
            }
            let lparam = ptr::from_ref(&notice) as LPARAM;
            send(window, WM_DEVICECHANGE, kind as usize, lparam);
        }

        fn open_ids() -> Vec<u32> {
            let mut ids = Vec::new();
            with_state(|s| ids = s.boards.ids());
            ids
        }

        /// `(attempts to open, open interfaces)`.
        fn opened() -> (usize, usize) {
            (OPENED.get(), open_ids().len())
        }

        /// Turns a reason to keep the interface closed on or off.
        type Gate = fn(&Window, bool);
        type Named<F> = (&'static str, F);

        #[test]
        fn the_key_interface_is_open_only_while_keys_are_wanted_at_the_users_desktop() {
            let _one = registration();
            let (window, seen) = board_window();
            apply(window.hwnd, true);
            assert_eq!(opened(), (0, 0), "locked until someone says otherwise");
            session(&window, WTS_SESSION_UNLOCK);
            assert_eq!(opened(), (1, 1));

            let gates: [(&str, Gate); 6] = [
                ("locked", |w, on| {
                    session(
                        w,
                        if on {
                            WTS_SESSION_LOCK
                        } else {
                            WTS_SESSION_UNLOCK
                        },
                    )
                }),
                ("not the console", |_, on| {
                    AT_CONSOLE.set(!on);
                    with_state(State::sync);
                }),
                ("lock state unknown", |_, on| {
                    LOCKED.set((!on).then_some(false));
                    with_state(State::sync);
                }),
                ("display off", |w, on| display(w, u32::from(!on))),
                ("secure desktop", |_, on| {
                    AT_DESKTOP.set(!on);
                    switch_desktop();
                }),
                ("unregistered", |w, on| apply(w.hwnd, !on)),
            ];
            for (n, (name, set)) in gates.into_iter().enumerate() {
                let id = open_ids()[0] as usize;
                send(&window, WM_BOARD_KEY, id, 0x04 | BOARD_DOWN);
                seen.borrow_mut().clear();
                set(&window, true);
                assert_eq!(opened(), (n + 1, 0), "{name}: closed");
                assert_eq!(*seen.borrow(), [(KeyId::KeyA, KeyState::Up)], "{name}");
                device(&window, DBT_DEVICEARRIVAL, PATH);
                assert_eq!(opened(), (n + 1, 0), "{name}: nothing opens");
                set(&window, false);
                assert_eq!(opened(), (n + 2, 1), "{name}: open again");
            }
            // Windows may still name this session when the notice of a disconnect arrives: closed all the same.
            let made = opened().0;
            session(&window, WTS_CONSOLE_DISCONNECT);
            assert_eq!(opened(), (made, 0), "disconnected");
            session(&window, WTS_CONSOLE_CONNECT);
            assert_eq!(opened(), (made + 1, 1), "connected again");
        }

        /// A window with one board that records what is told of the boards, and what turns the light for locked keys
        /// on, in the round given, and off.
        fn lock_window() -> (Window, impl Fn(Option<u32>), impl Fn() -> Vec<BoardEvent>) {
            let told = Rc::new(RefCell::new(Vec::new()));
            let sink = Rc::clone(&told);
            let (window, _) =
                board_window_telling(Box::new(move |event| sink.borrow_mut().push(event)));
            let control = Control::new().unwrap();
            let hwnd = window.hwnd;
            let want = move |round: Option<u32>| {
                let needs = KeyNeeds {
                    locks: round.is_some(),
                    lock_round: round.unwrap_or(0),
                    ..CAPS_ONLY
                };
                control.set_needs(needs);
                take(hwnd, &control);
            };
            let taken = move || std::mem::take(&mut *told.borrow_mut());
            (window, want, taken)
        }

        const USB: (u16, u16) = (0x31E3, 0x1322);

        fn cells(places: &[(u8, u8)]) -> Cells {
            let mut cells = Cells::default();
            places.iter().for_each(|&at| cells.insert(at));
            cells
        }

        /// A stroke at the place `(row, col)`, as a reader posts it.
        fn stroke(window: &Window, id: u32, round: u8, typed: bool, (row, col): (u8, u8)) {
            let at = LPARAM::from(row) << 8 | LPARAM::from(col);
            let lparam = LPARAM::from(round) << 24 | LPARAM::from(u8::from(typed)) << 16 | at;
            send(window, WM_BOARD_STROKE, id as usize, lparam);
        }

        #[test]
        fn a_key_lock_leaves_the_window_only_while_its_light_is_on_and_is_forgotten_when_it_goes_off()
         {
            let _one = registration();
            let (window, want, taken) = lock_window();
            want(Some(1));
            session(&window, WTS_SESSION_UNLOCK);
            taken();
            let at = (2, 3);
            let told = |round, locked: &[(u8, u8)], pressed: bool| BoardEvent::Locks {
                round,
                boards: vec![(USB, cells(locked))],
                pressed: pressed.then_some((USB, at)),
            };
            let id = open_ids()[0];

            stroke(&window, id, 1, true, at); // typing on a key that is not locked
            assert_eq!(taken(), []);
            stroke(&window, id, 1, false, at);
            stroke(&window, id, 1, true, at); // it types, so it was not locked
            stroke(&window, id, 1, true, at);
            assert_eq!(taken(), [told(1, &[at], true), told(1, &[], true)]);
            stroke(&window, id, 1, false, at);
            // A lock screen shuts the reader; the board stays as it is.
            session(&window, WTS_SESSION_LOCK);
            session(&window, WTS_SESSION_UNLOCK);
            assert_eq!(taken(), [told(1, &[at], true)], "kept, and not told again");
            let id = open_ids()[0];

            // Off and on again, also before the window wakes: nothing is known of the boards, and a stroke that was
            // posted before says nothing.
            want(Some(2));
            stroke(&window, id, 1, false, at);
            assert_eq!(taken(), [told(2, &[], false)], "a fresh start");
            stroke(&window, id, 2, false, at);
            assert_eq!(taken(), [told(2, &[at], true)]);

            want(None);
            let id = open_ids()[0];
            stroke(&window, id, 2, false, (1, 1));
            assert_eq!(taken(), [], "off");
        }

        #[test]
        fn a_profile_key_leaves_the_window_only_for_a_board_that_is_followed() {
            let _one = registration();
            let (window, _, taken) = lock_window();
            let control = Control::new().unwrap();
            let want = |profile_of| {
                control.set_needs(KeyNeeds {
                    profile_of,
                    ..CAPS_ONLY
                });
                take(window.hwnd, &control);
            };
            let let_go = || send(&window, WM_BOARD_PROFILE, open_ids()[0] as usize, 0);
            want(Some(USB));
            session(&window, WTS_SESSION_UNLOCK);
            taken();
            let_go();
            assert_eq!(taken(), [BoardEvent::Profile { board: USB }]);
            want(Some((0x31E3, 0x1312)));
            let_go();
            want(None);
            let_go();
            assert_eq!(taken(), []);
            // The light for profiles hears of every board's.
            control.set_needs(KeyNeeds {
                every_profile: true,
                ..CAPS_ONLY
            });
            take(window.hwnd, &control);
            let_go();
            assert_eq!(taken(), [BoardEvent::Profile { board: USB }]);
        }

        /// What is told of a held `Fn`: by board, only while wanted, and not past the reader that heard it, whose
        /// release would be lost.
        #[test]
        fn a_held_fn_is_told_by_board_and_ends_with_its_reader() {
            let _one = registration();
            let (window, _, taken) = lock_window();
            let control = Control::new().unwrap();
            let want = |fn_held| {
                control.set_needs(KeyNeeds {
                    fn_held,
                    ..CAPS_ONLY
                });
                take(window.hwnd, &control);
            };
            let fn_key = |id: u32, down| {
                let lparam = LPARAM::from(Usages::FN) | if down { BOARD_DOWN } else { 0 };
                send(&window, WM_BOARD_KEY, id as usize, lparam);
            };
            let told = |boards: usize| BoardEvent::Fn {
                boards: vec![USB; boards],
            };
            want(true);
            session(&window, WTS_SESSION_UNLOCK);
            SECOND.set(true);
            device(&window, DBT_DEVICEARRIVAL, SECOND_PATH);
            taken();
            let ids = open_ids();

            fn_key(ids[0], true);
            fn_key(ids[1], true);
            fn_key(ids[1], false);
            assert_eq!(taken(), [told(1), told(2), told(1)]);

            // The release is never read: a lock ends the reader, and with it what it held.
            session(&window, WTS_SESSION_LOCK);
            assert_eq!(taken(), [told(0)]);
            session(&window, WTS_SESSION_UNLOCK);
            fn_key(open_ids()[0], true);
            assert_eq!(taken(), [told(1)]);
            // Whoever was told has dropped it, as after a system sleep: held or not, it is said again.
            let anew = || {
                control.tell_fn_anew();
                take(window.hwnd, &control);
            };
            anew();
            assert_eq!(taken(), [told(1)]);
            fn_key(open_ids()[0], false);
            anew();
            assert_eq!(taken(), [told(0), told(0)]);
            fn_key(open_ids()[0], true);
            taken();
            SECOND.set(false);
            PLUGGED.set(false);
            device(&window, DBT_DEVICEREMOVECOMPLETE, PATH);
            assert_eq!(taken(), [told(0)], "unplugged");

            PLUGGED.set(true);
            device(&window, DBT_DEVICEARRIVAL, PATH);
            let id = open_ids()[0];
            fn_key(id, true);
            taken();
            want(false);
            assert_eq!(taken(), [told(0)], "not wanted any more");
            fn_key(id, true);
            assert_eq!(taken(), [], "off");
        }

        #[test]
        fn a_board_keeps_its_locks_when_another_of_its_model_comes_and_goes() {
            let _one = registration();
            let (window, want, taken) = lock_window();
            want(Some(1));
            session(&window, WTS_SESSION_UNLOCK);
            stroke(&window, open_ids()[0], 1, false, (2, 3));
            taken();
            let boards = || match taken().pop() {
                Some(BoardEvent::Locks { boards, .. }) => boards,
                other => panic!("no locks told: {other:?}"),
            };
            let kept = (USB, cells(&[(2, 3)]));

            SECOND.set(true);
            device(&window, DBT_DEVICEARRIVAL, SECOND_PATH);
            assert_eq!(boards(), [kept, (USB, Cells::default())]);
            stroke(&window, open_ids()[1], 1, false, (1, 1));
            assert_eq!(boards(), [kept, (USB, cells(&[(1, 1)]))]);

            SECOND.set(false);
            device(&window, DBT_DEVICEREMOVECOMPLETE, SECOND_PATH);
            assert_eq!(boards(), [kept]);
        }

        #[test]
        fn a_report_that_waited_while_the_user_left_is_dropped_and_its_keys_go_up() {
            let _one = registration();
            let (window, seen) = board_window();
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            // Windows knows already, no notice has reached the window.
            let left: [Named<fn(bool)>; 3] = [
                ("another desktop", |away| AT_DESKTOP.set(!away)),
                ("not the console", |away| AT_CONSOLE.set(!away)),
                ("locked", |away| LOCKED.set(Some(away))),
            ];
            for (name, away) in left {
                let id = open_ids()[0] as usize;
                send(&window, WM_BOARD_KEY, id, 0x04 | BOARD_DOWN);
                seen.borrow_mut().clear();
                away(true);
                send(&window, WM_BOARD_KEY, id, 0x05 | BOARD_DOWN);
                assert_eq!(*seen.borrow(), [(KeyId::KeyA, KeyState::Up)], "{name}");
                assert!(open_ids().is_empty(), "{name}");
                away(false);
                // No notice follows: a key that reaches Raw Input opens them again.
                with_state(|s| s.raw_key(KeyId::KeyZ, 0, true, ptr::null_mut()));
                assert_eq!(open_ids().len(), 1, "{name}: open again");
            }
        }

        #[test]
        fn a_report_from_before_a_switch_is_not_used_after_the_return() {
            let _one = registration();
            let (window, seen) = board_window();
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            // Each away and back before the report the old reader posted is handled.
            let switches: [Named<fn(&Window)>; 2] = [
                ("session", |w| {
                    session(w, WTS_CONSOLE_DISCONNECT);
                    session(w, WTS_CONSOLE_CONNECT);
                }),
                ("desktop", |_| switch_desktop()),
            ];
            for (name, away_and_back) in switches {
                let id = open_ids()[0] as usize;
                send(&window, WM_BOARD_KEY, id, 0x04 | BOARD_DOWN);
                seen.borrow_mut().clear();
                away_and_back(&window);
                send(&window, WM_BOARD_KEY, id, 0x05 | BOARD_DOWN);
                assert_eq!(*seen.borrow(), [(KeyId::KeyA, KeyState::Up)], "{name}");
                assert_eq!(open_ids().len(), 1, "{name}: open again");
            }
        }

        /// Waits for `done`, which another thread brings about.
        fn wait_until(what: &str, done: impl Fn() -> bool) {
            let end = Instant::now() + Duration::from_secs(30);
            while !done() {
                assert!(Instant::now() < end, "{what}");
                thread::yield_now();
            }
        }

        /// Returns once the window's thread has taken what was asked of it and runs its loop.
        fn settle(thread: &Thread) {
            let (hwnd, mut result) = (thread.hwnd() as HWND, 0);
            // SAFETY: sending to a window of another thread of this process; a valid out pointer.
            let answered = unsafe {
                SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_NORMAL, 30_000, &mut result)
            };
            assert_ne!(answered, 0, "the window's thread does not answer");
        }

        /// A window on its own thread whose loop does not run until told: its queue is then filled, so that
        /// nothing more can be posted to it.
        fn busy_thread() -> (Thread, mpsc::Sender<()>) {
            let (go, wait) = mpsc::channel::<()>();
            let hold = move || {
                let _ = wait.recv();
            };
            let thread =
                Thread::spawn_held(Vec::new(), Box::new(|_| {}), Box::new(|_| {}), hold).unwrap();
            // SAFETY: WM_NULL does nothing.
            let post = || unsafe { PostMessageW(thread.hwnd() as HWND, WM_NULL, 0, 0) } != 0;
            assert!((0..100_000).any(|_| !post()), "the queue fills up");
            (thread, go)
        }

        #[test]
        fn the_installed_window_needs_no_messages_from_the_thread_that_made_it() {
            let _one = registration();
            let thread = Thread::spawn(Vec::new(), Box::new(|_| {}), Box::new(|_| {})).unwrap();
            settle(&thread);
            // This thread runs no loop: only the window's own can act on it, woken from its sleep.
            thread.control().set_needs(KeyNeeds::ALL);
            wait_until("registered", || keyboards() == 1);
            thread.control().set_needs(KeyNeeds::default());
            wait_until("removed", || keyboards() == 0);
            thread.control().set_needs(KeyNeeds::ALL);
            drop(thread);
            assert_eq!(keyboards(), 0);
        }

        #[test]
        fn the_last_wanted_registration_and_the_stop_get_through_a_full_queue() {
            let _one = registration();
            let (thread, go) = busy_thread();
            thread.control().set_needs(KeyNeeds::default());
            thread.control().set_needs(KeyNeeds::ALL);
            go.send(()).unwrap();
            settle(&thread);
            assert_eq!(keyboards(), 1, "on");
            drop(thread);

            // Quitting: the queue is full and stays so until the loop runs.
            let (thread, go) = busy_thread();
            let hwnd = thread.hwnd() as HWND;
            thread.control().set_needs(KeyNeeds::ALL);
            go.send(()).unwrap();
            drop(thread);
            // SAFETY: any handle value may be asked about.
            assert_eq!(unsafe { IsWindow(hwnd) }, 0, "the thread has ended");
            assert_eq!(keyboards(), 0);
        }

        #[test]
        fn a_failed_path_is_tried_again_after_the_interfaces_were_shut_but_not_in_a_loop() {
            let _one = registration();
            let (window, _seen) = board_window();
            let cycle = || {
                session(&window, WTS_SESSION_LOCK);
                session(&window, WTS_SESSION_UNLOCK);
            };
            REFUSE.set(true);
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            assert_eq!(opened(), (1, 0));
            // Nothing was shut in between: no new try.
            display(&window, 1);
            with_state(State::sync);
            with_state(|s| s.raw_key(KeyId::KeyZ, 0, true, ptr::null_mut()));
            assert_eq!(opened(), (1, 0));
            cycle();
            assert_eq!(opened(), (2, 0), "one more for each time");
            for _ in 0..MAX_TRIES * 2 {
                cycle();
            }
            assert_eq!(opened(), (MAX_TRIES as usize, 0), "then no more");

            PLUGGED.set(false);
            device(&window, DBT_DEVICEREMOVECOMPLETE, PATH);
            PLUGGED.set(true);
            REFUSE.set(false);
            device(&window, DBT_DEVICEARRIVAL, PATH);
            assert_eq!(open_ids().len(), 1, "plugged in anew");

            // A read that fails once after each sleep: a reader that worked in between starts over.
            for n in 0..MAX_TRIES * 2 {
                let id = open_ids()[0] as usize;
                send(&window, WM_BOARD_LOST, id, 31);
                assert!(open_ids().is_empty(), "{n}: lost");
                cycle();
                assert_eq!(open_ids().len(), 1, "{n}: read again");
                cycle();
            }
        }

        /// The device end of the newest interface.
        fn report(bytes: &[u8]) {
            DEVICES.with_borrow_mut(|d| d.last_mut().unwrap().write_all(bytes).unwrap());
        }

        /// Waits, 30 s at most, until a message from `first` to `last` is queued for the window. It stays there.
        fn wait_for(window: &Window, first: u32, last: u32) {
            wait_until("no message", || {
                // SAFETY: MSG is plain data; zero is a valid value.
                let mut msg: MSG = unsafe { mem::zeroed() };
                // SAFETY: a valid out pointer and a window of this thread.
                unsafe { PeekMessageW(&mut msg, window.hwnd, first, last, PM_NOREMOVE) != 0 }
            });
        }

        /// Waits for a message from `first` to `last` and handles it.
        fn handle_next(window: &Window, first: u32, last: u32) {
            wait_for(window, first, last);
            // SAFETY: MSG is plain data; zero is a valid value.
            let mut msg: MSG = unsafe { mem::zeroed() };
            // SAFETY: a valid out pointer and a window of this thread.
            unsafe {
                PeekMessageW(&mut msg, window.hwnd, first, last, PM_REMOVE);
                DispatchMessageW(&msg);
            }
        }

        /// Waits for a reader's message and handles it.
        fn deliver(window: &Window) {
            handle_next(window, WM_BOARD_KEY, WM_BOARD_REFUSED);
        }

        #[test]
        fn a_report_read_on_the_secure_desktop_is_not_used_after_the_return() {
            static SECURE: AtomicBool = AtomicBool::new(false);
            let _one = registration();
            let (window, seen) = board_window();
            // Asked by the reader as well, on its own thread.
            with_state(|s| s.asks.on_default = || !SECURE.load(Ordering::SeqCst));
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            let first = open_ids();
            report(&[0, 0]);
            report(&[0, 0x04]);
            deliver(&window);

            SECURE.store(true, Ordering::SeqCst);
            report(&[0, 0x2C]); // lets A go and presses Space
            // Until the reader has posted what it makes of it. The window hears of no switch.
            wait_for(&window, WM_BOARD_KEY, WM_BOARD_REFUSED);
            SECURE.store(false, Ordering::SeqCst); // back before the window gets to it
            deliver(&window);

            report(&[0, 0]);
            report(&[0, 0x05]); // B, for the new reader
            deliver(&window);

            use KeyState::{Down, Up};
            // Space was never passed on.
            assert_eq!(
                *seen.borrow(),
                [(KeyId::KeyA, Down), (KeyId::KeyA, Up), (KeyId::KeyB, Down)]
            );
            assert_ne!(open_ids(), first, "a new reader");
        }

        #[test]
        fn the_key_interface_stays_shut_until_the_display_is_known_to_be_on() {
            let _one = registration();
            let (window, seen) = board_window();
            with_state(|s| s.lit = None); // Windows has not said, or refused to
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            with_state(|s| s.raw_key(KeyId::KeyZ, 0, false, ptr::null_mut()));
            assert_eq!(opened(), (0, 0), "unknown");
            assert_eq!(*seen.borrow(), [(KeyId::KeyZ, KeyState::Down)], "Raw Input");
            display(&window, 0);
            assert_eq!(opened(), (0, 0), "off");
            display(&window, 1);
            assert_eq!(opened(), (1, 1), "on");
            display(&window, 2);
            assert_eq!(opened(), (1, 1), "dimmed is lit");
            display(&window, 0);
            assert_eq!(opened(), (1, 0), "off again");
        }

        #[test]
        fn windows_tells_the_window_about_the_display() {
            let _one = registration();
            let on_key: OnKey = Box::new(|_| {});
            // Nothing is registered, so no interface is opened.
            let _window = Window::new(vec![(BOARD, INTERFACE)], on_key, no_event()).unwrap();
            let end = Instant::now() + Duration::from_secs(30);
            let mut told = false;
            while !told {
                assert!(Instant::now() < end, "no display state");
                // SAFETY: MSG is plain data; zero is a valid value.
                let mut msg: MSG = unsafe { mem::zeroed() };
                // SAFETY: a valid out pointer; then only this thread's queue is waited on.
                unsafe {
                    while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&msg);
                    }
                }
                with_state(|s| told = s.lit.is_some());
                if !told {
                    // SAFETY: as above.
                    unsafe {
                        MsgWaitForMultipleObjectsEx(
                            0,
                            ptr::null(),
                            1000,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        );
                    }
                }
            }
        }

        #[test]
        fn a_raw_input_device_is_looked_up_once_until_a_device_comes_or_goes() {
            let _one = registration();
            let (window, _seen) = board_window();
            with_state(|s| {
                s.device_path = |_| Some(MOUSE.to_owned());
                s.physical = |_| {
                    ASKED.set(ASKED.get() + 1);
                    Some(9)
                };
            });
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            let asked = ASKED.get();
            let tap = || {
                with_state(|s| {
                    s.raw_key(KeyId::KeyZ, 0, false, ptr::null_mut());
                    s.raw_key(KeyId::KeyZ, 0, true, ptr::null_mut());
                })
            };
            tap();
            tap();
            assert_eq!(ASKED.get(), asked + 1);
            device(&window, DBT_DEVICEREMOVECOMPLETE, MOUSE);
            tap();
            assert_eq!(ASKED.get(), asked + 2);
        }

        #[test]
        fn only_the_desktop_named_default_is_the_users() {
            let name = |text: &str| {
                let mut name: Vec<u16> = text.encode_utf16().collect();
                name.extend([0, u16::from(b'x')]); // what follows the NUL is not the name
                is_default_name(&name)
            };
            assert!(name("Default") && name("default"));
            for other in [
                "Winlogon",
                "Screen-saver",
                "Defaul",
                "Default2",
                "",
                "D\u{165}fault",
            ] {
                assert!(!name(other), "{other}");
            }
        }

        #[test]
        fn a_replug_whose_notices_overtake_the_lost_reader_leaves_the_interface_open() {
            let _one = registration();
            let (window, seen) = board_window();
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            let old = open_ids()[0];
            send(&window, WM_BOARD_KEY, old as usize, 0x04 | BOARD_DOWN);

            // Both notices are sent, so they arrive before what the old reader posted; the path is back already.
            device(&window, DBT_DEVICEREMOVECOMPLETE, PATH);
            device(&window, DBT_DEVICEARRIVAL, PATH);
            send(&window, WM_BOARD_LOST, old as usize, 31);

            use KeyState::{Down, Up};
            assert_eq!(*seen.borrow(), [(KeyId::KeyA, Down), (KeyId::KeyA, Up)]);
            assert_eq!(opened(), (2, 1));
            assert_ne!(open_ids()[0], old);
        }

        #[test]
        fn a_key_held_over_a_reopening_is_never_shown_and_its_next_press_is() {
            let _one = registration();
            let (window, seen) = board_window();
            // Raw Input's keys are the board's own.
            with_state(|s| s.device_path = |_| Some(PATH.to_owned()));
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            let raw = |is_break| {
                with_state(|s| s.raw_key(KeyId::KeyA, 0, is_break, ptr::null_mut()));
            };
            report(&[0, 0x04]); // the end of a password, still down as the reader starts
            raw(false); // Raw Input has it as well, as a repeat of it would arrive
            raw(true);
            report(&[0, 0]);
            report(&[0, 0x05]);
            deliver(&window);
            report(&[0, 0]);
            report(&[0, 0x04]);
            deliver(&window);
            deliver(&window);

            use KeyState::{Down, Up};
            assert_eq!(
                *seen.borrow(),
                [
                    (KeyId::KeyA, Down),
                    (KeyId::KeyA, Up),
                    (KeyId::KeyB, Down),
                    (KeyId::KeyB, Up),
                    (KeyId::KeyA, Down),
                ]
            );
        }

        /// Whether the window has no recheck timer. Ends one that it has.
        fn no_timer(window: &Window) -> bool {
            // SAFETY: a window of this thread; ending a timer that is not there fails.
            unsafe { KillTimer(window.hwnd, RECHECK_TIMER) == 0 }
        }

        #[test]
        fn a_refused_report_that_leaves_the_interfaces_shut_is_followed_by_a_few_rechecks() {
            let _one = registration();
            let (window, _seen) = board_window();
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            assert!(no_timer(&window), "none while all is well");
            // The session state is unknown as the report is refused, and no notice follows.
            let refuse = || {
                LOCKED.set(None);
                let id = open_ids()[0] as usize;
                send(&window, WM_BOARD_REFUSED, id, 0);
                assert!(open_ids().is_empty());
            };
            let recheck = || send(&window, WM_TIMER, RECHECK_TIMER, 0);

            refuse();
            LOCKED.set(Some(false));
            handle_next(&window, WM_TIMER, WM_TIMER);
            assert_eq!(open_ids().len(), 1, "back without a notice or a key");
            assert!(no_timer(&window), "it worked");

            refuse();
            for _ in 1..RECHECK_MS.len() {
                recheck();
            }
            LOCKED.set(Some(false));
            recheck();
            assert_eq!(open_ids().len(), 1, "the last one");

            refuse();
            for _ in 0..RECHECK_MS.len() {
                recheck();
            }
            assert!(no_timer(&window), "they end");
            LOCKED.set(Some(false));
            recheck();
            assert!(open_ids().is_empty(), "over");
            with_state(State::sync); // as a key would
            assert_eq!(open_ids().len(), 1);

            let notices: [Named<fn(&Window)>; 4] = [
                ("lock", |w| session(w, WTS_SESSION_LOCK)),
                ("disconnect", |w| session(w, WTS_CONSOLE_DISCONNECT)),
                ("display off", |w| display(w, 0)),
                ("unregistered", |w| apply(w.hwnd, false)),
            ];
            for (name, notice) in notices {
                refuse();
                notice(&window);
                assert!(no_timer(&window), "{name}");
                LOCKED.set(Some(false));
                apply(window.hwnd, true);
                display(&window, 1);
                session(&window, WTS_SESSION_UNLOCK);
                assert_eq!(open_ids().len(), 1, "{name}: open again");
            }
            refuse();
            LOCKED.set(Some(false));
            switch_desktop();
            assert_eq!(open_ids().len(), 1, "a notice that opens them");
            assert!(no_timer(&window), "a notice that opens them");

            // The unlock and the desktop switch are told before Windows answers so.
            LOCKED.set(Some(true));
            session(&window, WTS_SESSION_UNLOCK);
            assert!(open_ids().is_empty());
            LOCKED.set(Some(false));
            handle_next(&window, WM_TIMER, WM_TIMER);
            assert_eq!(open_ids().len(), 1, "after an early unlock notice");
            AT_DESKTOP.set(false);
            switch_desktop();
            assert!(open_ids().is_empty());
            AT_DESKTOP.set(true);
            handle_next(&window, WM_TIMER, WM_TIMER);
            assert_eq!(open_ids().len(), 1, "after an early switch notice");
            assert!(no_timer(&window), "both worked");

            // Refused when it is handled, not when it was read.
            AT_DESKTOP.set(false);
            let id = open_ids()[0] as usize;
            send(&window, WM_BOARD_KEY, id, 0x04 | BOARD_DOWN);
            AT_DESKTOP.set(true);
            handle_next(&window, WM_TIMER, WM_TIMER);
            assert_eq!(open_ids().len(), 1, "handled");
        }

        #[test]
        fn a_loss_that_a_notice_overtakes_still_counts() {
            let _one = registration();
            let (window, _seen) = board_window();
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            for _ in 0..MAX_TRIES {
                DEVICES.with_borrow_mut(Vec::clear); // the read fails
                wait_for(&window, WM_BOARD_LOST, WM_BOARD_LOST);
                session(&window, WTS_SESSION_LOCK);
                session(&window, WTS_SESSION_UNLOCK);
                deliver(&window); // old news by now
            }
            assert_eq!(opened(), (MAX_TRIES as usize, 0));
        }

        #[test]
        fn a_removed_raw_input_keyboard_lets_go_and_its_handle_starts_afresh() {
            let _one = registration();
            let (window, seen) = board_window();
            with_state(|s| {
                s.device_path = |_| Some(MOUSE.to_owned());
                s.physical = |_| {
                    ASKED.set(ASKED.get() + 1);
                    Some(9)
                };
            });
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            let asked = ASKED.get();
            let press = || with_state(|s| s.raw_key(KeyId::KeyZ, 0, false, 5 as HANDLE));
            let notice = |kind: u32, handle| {
                send(&window, WM_INPUT_DEVICE_CHANGE, kind as usize, handle);
            };
            press();
            notice(GIDC_ARRIVAL, 5); // as Windows reports each keyboard at the registration
            notice(GIDC_REMOVAL, 6);
            press(); // still held: a repeat
            notice(GIDC_REMOVAL, 5);
            press(); // another keyboard under the same handle

            use KeyState::{Down, Up};
            assert_eq!(
                *seen.borrow(),
                [(KeyId::KeyZ, Down), (KeyId::KeyZ, Up), (KeyId::KeyZ, Down)]
            );
            assert_eq!(ASKED.get(), asked + 2, "asked about the new keyboard");
        }

        #[test]
        fn another_device_does_not_ask_the_boards_again() {
            let _one = registration();
            let (window, _seen) = board_window();
            apply(window.hwnd, true);
            session(&window, WTS_SESSION_UNLOCK);
            let listed = LISTED.get();
            device(&window, DBT_DEVICEARRIVAL, MOUSE);
            device(&window, DBT_DEVICEREMOVECOMPLETE, MOUSE);
            assert_eq!(LISTED.get(), listed);
            device(&window, DBT_DEVICEARRIVAL, PATH);
            assert_eq!(LISTED.get(), listed + 1);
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
    fn an_old_input_stays_old_when_the_tick_count_has_started_over() {
        let mut known = None;
        let start = Instant::now() + Duration::from_secs(3600);
        let minute = Duration::from_secs(60);
        assert_eq!(since_input(&mut known, 1000, 61_000, start), minute);
        // 49.7 days on, the count is half a second past that same input.
        let wrap = Duration::from_millis(1 << 32);
        let later = start + wrap - minute + Duration::from_millis(500);
        assert_eq!(
            since_input(&mut known, 1000, 1500, later),
            wrap + Duration::from_millis(500)
        );
        // A new input counts from itself.
        let idle = since_input(&mut known, 2000, 2500, later + Duration::from_secs(1));
        assert_eq!(idle, Duration::from_millis(500));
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
