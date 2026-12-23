//! A low-level keyboard hook for the mapping step: Windows does not see the keys, this program does.
//!
//! It lives only as long as [`KeyHook`]; when the process dies in any way, Windows removes it. The keys being held
//! back include Ctrl+C, so that is recognised here.

use std::{
    collections::HashSet,
    io, ptr,
    sync::{
        Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, PM_NOREMOVE,
        PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
        WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
    },
};

const VK_C: u32 = 0x43;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    pub scan: u32,
    pub extended: bool,
    pub vk: u32,
}

impl Press {
    /// The extra Ctrl that comes with AltGr and the extra Shift around some navigation keys: Windows makes them up.
    fn is_made_up(self) -> bool {
        self.scan & 0x200 != 0
    }

    /// What stays the same between a key going down and up: the virtual key can change with Shift or NumLock.
    fn id(self) -> (u32, bool, u32) {
        let vk = if self.scan == 0 { self.vk } else { 0 };
        (self.scan, self.extended, vk)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A key went down (repeats and made-up keys are left out).
    Down(Press),
    /// The last held key came up.
    Released,
    /// Ctrl+C. From here on Windows gets the keys again.
    Abort,
}

#[derive(Default)]
struct Filter {
    held: HashSet<(u32, bool, u32)>,
    control: HashSet<(u32, bool, u32)>,
    aborted: bool,
}

impl Filter {
    /// Whether Windows must not see this, and what it means for the mapping.
    fn key(&mut self, press: Press, down: bool) -> (bool, Option<Event>) {
        if self.aborted {
            return (false, None);
        }
        if !down {
            self.control.remove(&press.id());
            // A key that went down before the hook must be seen coming up, or Windows thinks it is still held.
            if !self.held.remove(&press.id()) {
                return (false, None);
            }
            return (true, self.held.is_empty().then_some(Event::Released));
        }
        if !self.held.insert(press.id()) || press.is_made_up() {
            return (true, None);
        }
        if matches!(press.vk, VK_LCONTROL | VK_RCONTROL) {
            self.control.insert(press.id());
        }
        if press.vk == VK_C && !self.control.is_empty() {
            self.aborted = true;
            return (true, Some(Event::Abort));
        }
        (true, Some(Event::Down(press)))
    }
}

/// The hook procedure gets no context of its own.
static SHARED: Mutex<Option<(Filter, Sender<Event>)>> = Mutex::new(None);

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with this code, `lparam` points to the event for the length of the call.
        let key = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let press = Press {
            scan: key.scanCode,
            extended: key.flags & LLKHF_EXTENDED != 0,
            vk: key.vkCode,
        };
        if let Ok(mut shared) = SHARED.lock()
            && let Some((filter, events)) = shared.as_mut()
        {
            let (swallow, event) = filter.key(press, down);
            if let Some(event) = event {
                let _ = events.send(event);
            }
            if swallow {
                return 1;
            }
        }
    }
    // SAFETY: passes on what Windows gave; the first argument is ignored.
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

pub struct KeyHook {
    pub events: Receiver<Event>,
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl KeyHook {
    pub fn install() -> io::Result<KeyHook> {
        let (sender, events) = mpsc::channel();
        if let Ok(mut shared) = SHARED.lock() {
            *shared = Some((Filter::default(), sender));
        }
        let (ready, installed) = mpsc::channel();
        // Its own thread: a low-level hook needs a message loop, and every key press in Windows waits for it.
        let join = thread::spawn(move || {
            // SAFETY: the structure is a live local, the procedure has the signature of a hook procedure, and the
            // hook is removed by the thread that set it.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                // Makes the message queue, so that a WM_QUIT sent at once is not lost.
                PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let handle =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), GetModuleHandleW(ptr::null()), 0);
                if handle.is_null() {
                    let _ = ready.send(Err(io::Error::last_os_error()));
                    return;
                }
                let _ = ready.send(Ok(GetCurrentThreadId()));
                while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {}
                UnhookWindowsHookEx(handle);
            }
        });
        let thread = installed.recv().map_err(io::Error::other)??;
        Ok(KeyHook {
            events,
            thread,
            join: Some(join),
        })
    }
}

impl Drop for KeyHook {
    fn drop(&mut self) {
        // SAFETY: the thread runs its message loop until it gets this.
        let posted = unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) } != 0;
        if let Some(join) = self.join.take()
            && posted
        {
            let _ = join.join();
        }
        if let Ok(mut shared) = SHARED.lock() {
            *shared = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(scan: u32, vk: u32) -> Press {
        Press {
            scan,
            extended: false,
            vk,
        }
    }

    #[test]
    fn a_press_is_held_back_and_reported_once() {
        let mut filter = Filter::default();
        let a = press(0x1E, 0x41);
        assert_eq!(filter.key(a, true), (true, Some(Event::Down(a))));
        assert_eq!(filter.key(a, true), (true, None));
        assert_eq!(filter.key(a, false), (true, Some(Event::Released)));
    }

    #[test]
    fn a_key_held_from_before_is_seen_coming_up() {
        let mut filter = Filter::default();
        assert_eq!(filter.key(press(0x1C, 0x0D), false), (false, None));
    }

    #[test]
    fn made_up_keys_are_held_back_and_not_reported() {
        let mut filter = Filter::default();
        let made_up = press(0x21D, VK_LCONTROL);
        assert_eq!(filter.key(made_up, true), (true, None));
        assert!(filter.key(made_up, false).0);
        // Its Ctrl must not turn a C into Ctrl+C.
        filter.key(made_up, true);
        let c = press(0x2E, VK_C);
        assert_eq!(filter.key(c, true), (true, Some(Event::Down(c))));
    }

    #[test]
    fn control_c_stops_and_gives_the_keys_back() {
        let mut filter = Filter::default();
        filter.key(press(0x1D, VK_LCONTROL), true);
        assert_eq!(
            filter.key(press(0x2E, VK_C), true),
            (true, Some(Event::Abort))
        );
        assert_eq!(filter.key(press(0x1E, 0x41), true), (false, None));
    }

    #[test]
    fn control_then_c_one_after_the_other_is_two_keys() {
        let mut filter = Filter::default();
        let control = press(0x1D, VK_LCONTROL);
        let c = press(0x2E, VK_C);
        filter.key(control, true);
        filter.key(control, false);
        assert_eq!(filter.key(c, true), (true, Some(Event::Down(c))));
    }
}
