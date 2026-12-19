//! Open a web link in the user's default browser.

use std::io;

/// Only `https://` links are opened; the argument must not come from untrusted input without that check.
pub fn open(url: &str) -> io::Result<()> {
    if !url.starts_with("https://") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only https links can be opened",
        ));
    }
    open_default_browser(url)
}

#[cfg(windows)]
fn open_default_browser(url: &str) -> io::Result<()> {
    use std::{os::windows::ffi::OsStrExt, ptr};

    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let wide = |s: &str| -> Vec<u16> { std::ffi::OsStr::new(s).encode_wide().chain([0]).collect() };
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn open_default_browser(_: &str) -> io::Result<()> {
    crate::unsupported()
}

#[cfg(test)]
mod tests {
    #[test]
    fn refuses_non_https() {
        for url in [
            "http://x",
            "file:///c:/windows/system32/calc.exe",
            "calc.exe",
            "",
        ] {
            assert_eq!(
                super::open(url).unwrap_err().kind(),
                std::io::ErrorKind::InvalidInput,
                "{url}"
            );
        }
    }
}
