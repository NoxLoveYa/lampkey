//! One daemon per user session: a named mutex (`Local\led-setter`) on Windows.

use std::io;

/// Holds the instance lock until dropped.
pub struct InstanceGuard {
    #[cfg(windows)]
    _handle: imp::Handle,
}

pub enum Instance {
    First(InstanceGuard),
    AlreadyRunning,
}

#[cfg(windows)]
pub fn acquire() -> io::Result<Instance> {
    imp::acquire()
}

#[cfg(not(windows))]
pub fn acquire() -> io::Result<Instance> {
    crate::unsupported()
}

#[cfg(windows)]
mod imp {
    use std::{io, os::windows::ffi::OsStrExt, ptr};

    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::Threading::CreateMutexW,
    };

    use super::{Instance, InstanceGuard};

    pub struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateMutexW and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub fn acquire() -> io::Result<Instance> {
        match crate::instance::label() {
            Some(label) => acquire_named(&format!("Local\\led-setter-{label}")),
            None => acquire_named("Local\\led-setter"),
        }
    }

    pub fn acquire_named(name: &str) -> io::Result<Instance> {
        let name: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain([0])
            .collect();
        // SAFETY: `name` is NUL-terminated; null security attributes mean the default.
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let handle = Handle(handle);
        // SAFETY: reads the calling thread's last error, set by CreateMutexW just above.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Ok(Instance::AlreadyRunning);
        }
        Ok(Instance::First(InstanceGuard { _handle: handle }))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn second_acquire_is_already_running_until_the_first_guard_drops() {
            let name = format!("Local\\led-setter-test-{}", std::process::id());
            let first = acquire_named(&name).unwrap();
            assert!(matches!(first, Instance::First(_)));
            assert!(matches!(
                acquire_named(&name).unwrap(),
                Instance::AlreadyRunning
            ));
            drop(first);
            assert!(matches!(acquire_named(&name).unwrap(), Instance::First(_)));
        }
    }
}
