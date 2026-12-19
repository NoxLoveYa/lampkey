//! Error box for a process with no console (the release exe is a GUI-subsystem program).

/// Shows a modal error box and returns when the user closes it. Other OSes: does nothing.
#[cfg(windows)]
pub fn error(title: &str, message: &str) {
    use std::ptr;

    use widestring::U16CString;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    // Cuts at an interior NUL instead of failing: the box must always appear.
    let title = U16CString::from_str_truncate(title);
    let message = U16CString::from_str_truncate(message);
    // SAFETY: both strings are NUL-terminated and outlive the call; a null owner window is allowed.
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

#[cfg(not(windows))]
pub fn error(_title: &str, _message: &str) {}
