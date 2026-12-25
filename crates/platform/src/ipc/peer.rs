//! Windows: which program is on the other end of a pipe connection.

use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};

use interprocess::local_socket::prelude::*;
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_NAME_NATIVE, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    },
};

use super::IpcStream;

/// The longest path Windows knows, in UTF-16 units.
const MAX_PATH_UNITS: usize = 32_768;

/// Server side: whether the client that connected `stream` runs the same executable file as this process. Both the
/// client's process id and the image paths come from Windows, nothing from what the client sends.
pub fn peer_is_this_program(stream: &IpcStream) -> io::Result<bool> {
    // `GetNamedPipeClientProcessId` on the server's end.
    let pid = stream
        .peer_creds()?
        .pid()
        .ok_or_else(|| io::Error::other("the pipe does not name its client"))?;
    // SAFETY: plain Win32 call; a null result is checked below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle was just opened and nothing else owns it.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    let own = image_path(unsafe { GetCurrentProcess() })?;
    Ok(image_path(process.as_raw_handle())? == own)
}

/// The native form (`\Device\HarddiskVolume3\...`), which no drive letter mapping changes.
fn image_path(process: HANDLE) -> io::Result<Vec<u16>> {
    let mut path = vec![0u16; MAX_PATH_UNITS];
    let mut len = MAX_PATH_UNITS as u32;
    // SAFETY: `process` is a live handle and the buffer holds `len` units.
    let ok = unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_NATIVE, path.as_mut_ptr(), &mut len)
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    path.truncate(len as usize);
    Ok(path)
}
