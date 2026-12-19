//! Bring another process's window forward.

/// Best effort: raises the first visible top-level window of process `pid`; does nothing when it has none.
/// The show request is posted, so a hung window of that process can not block the caller. Windows may refuse the
/// focus change (foreground lock); the taskbar button then flashes instead.
#[cfg(windows)]
pub fn focus_process_window(pid: u32) {
    use std::ptr;

    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM},
            UI::WindowsAndMessaging::{
                EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE,
                SetForegroundWindow, ShowWindowAsync,
            },
        },
        core::BOOL,
    };

    struct Search {
        pid: u32,
        found: HWND,
    }

    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        // SAFETY: `param` is the `&mut Search` passed to EnumWindows below, valid for the whole enumeration.
        let search = unsafe { &mut *(param as *mut Search) };
        let mut owner = 0u32;
        // SAFETY: `hwnd` comes from EnumWindows; `owner` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        // SAFETY: as above.
        if owner == search.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            search.found = hwnd;
            return 0; // stop
        }
        1
    }

    let mut search = Search {
        pid,
        found: ptr::null_mut(),
    };
    // SAFETY: the callback only touches `search`, which outlives the call.
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    if search.found.is_null() {
        return;
    }
    // SAFETY: `found` was a valid window handle during the enumeration.
    unsafe {
        if IsIconic(search.found) != 0 {
            ShowWindowAsync(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found);
    }
}

#[cfg(not(windows))]
pub fn focus_process_window(_pid: u32) {}

/// Lets any process bring its window forward. A second launch calls this before asking the daemon to open the
/// GUI: the launch gave it the foreground right, and the daemon's `SetForegroundWindow` needs it.
#[cfg(windows)]
pub fn allow_any_foreground() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    // SAFETY: plain Win32 call without pointers.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

#[cfg(not(windows))]
pub fn allow_any_foreground() {}
