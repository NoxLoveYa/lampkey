//! The running daemon, which may be another copy than the installed one: setup closes it all the same.

use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::Path,
    process::{Command, Stdio},
};

use windows_sys::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};

use crate::{app, private::wide};

/// Lampkey: starts it again from `exe`, in the tray, after a removal that closed it and then failed. The uninstaller
/// leaves this to us: a removal is waited for until everything it started has ended.
pub fn start_again(exe: &Path) -> io::Result<()> {
    let mut command = Command::new(exe);
    if let Some(folder) = exe.parent() {
        command.current_dir(folder);
    }
    command
        .arg("--tray")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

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
