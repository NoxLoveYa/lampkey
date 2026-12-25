//! The running daemon, which may be another copy than the installed one: setup closes it all the same.

use std::{
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::Path,
};

use windows_sys::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};

use crate::{app, private::wide};

/// Its mutex is there as long as it runs.
pub fn runs() -> bool {
    let name = wide(Path::new(app::DAEMON_MUTEX));
    // SAFETY: the name ends in 0.
    let handle = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: just opened, and nothing else closes it.
    drop(unsafe { OwnedHandle::from_raw_handle(handle) });
    true
}
