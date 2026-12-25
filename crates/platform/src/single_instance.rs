//! One daemon per user session: the mutex `Local\led-setter` (`nuk_desktop::single_instance`), which the installer
//! waits for and older versions hold too. A second launch reaches the daemon over its pipe, so the lock is all it
//! takes.

use std::io;

pub use nuk_desktop::single_instance::{Instance, InstanceGuard};

/// The mutex is `Local\` and this, with the label of a test instance.
/// The old name on purpose: an old and a new version must never drive the keyboard together.
const APP_ID: &str = "led-setter";

pub fn acquire() -> io::Result<Instance> {
    nuk_desktop::single_instance::acquire(&crate::instance::scoped(APP_ID))
}

#[cfg(all(test, windows))]
mod tests {
    use std::ptr;

    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::Threading::CreateMutexW,
    };

    use super::*;

    /// The mutex as releases up to 1.1.0 made it, and whether it was there already.
    fn old_lock(name: &str) -> (HANDLE, bool) {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `name` is NUL-terminated; null security attributes mean the default.
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        // SAFETY: reads the calling thread's last error, set by CreateMutexW just above.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        assert!(!handle.is_null());
        (handle, existed)
    }

    fn close(handle: HANDLE) {
        // SAFETY: the handle came from CreateMutexW and is closed once.
        unsafe { CloseHandle(handle) };
    }

    #[test]
    fn old_and_new_versions_see_each_other() {
        assert_eq!(APP_ID, "led-setter");
        let id = format!("{APP_ID}-test-{}", std::process::id());
        let name = format!("Local\\{id}");
        let new = || nuk_desktop::single_instance::acquire(&id).unwrap();

        let (old, existed) = old_lock(&name);
        assert!(!existed);
        assert!(matches!(new(), Instance::AlreadyRunning));
        close(old);

        let first = new();
        assert!(matches!(first, Instance::First(_)));
        let (old, existed) = old_lock(&name);
        assert!(existed);
        close(old);
    }
}
