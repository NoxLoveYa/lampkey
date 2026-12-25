//! Refused with administrator rights beside a normal user. The uninstall entry and the folders of this program are the
//! user's to write: what it starts from there would run as administrator, whoever put it there.

use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};

use windows_sys::Win32::{
    Security::{
        GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType,
        TokenElevationTypeFull,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// Elevated, with a normal token beside this one. With UAC off, in the built-in Administrator account and in Windows
/// Sandbox there is only the one, which works. A token that can't be read counts as elevated.
pub fn refused() -> bool {
    let mut token = ptr::null_mut();
    // SAFETY: the handle stands for this process; `token` takes the new one.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return true;
    }
    // SAFETY: just opened, and nothing else closes it.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut kind: TOKEN_ELEVATION_TYPE = 0;
    let mut size = 0;
    // SAFETY: fills a value of the size given.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevationType,
            (&raw mut kind).cast(),
            size_of_val(&kind) as u32,
            &mut size,
        )
    };
    read == 0 || kind == TokenElevationTypeFull
}
