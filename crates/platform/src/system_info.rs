//! What a report says about the machine: the local time and the Windows version.

/// Local date and time, `2026-01-31 14:05`; `unknown` where this is not ported.
pub fn local_date_time() -> String {
    #[cfg(windows)]
    {
        // SAFETY: the call only fills the struct it is given.
        let t = unsafe {
            let mut t = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
            t
        };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
        )
    }
    #[cfg(not(windows))]
    "unknown".to_owned()
}

/// `Windows 10.0.26100`; the name of the OS elsewhere.
pub fn os_version() -> String {
    #[cfg(windows)]
    {
        use windows_sys::{
            Wdk::System::SystemServices::RtlGetVersion,
            Win32::System::SystemInformation::OSVERSIONINFOW,
        };
        // SAFETY: the struct is zeroed and its size set, as the call asks. Unlike `GetVersionExW`, it does not
        // answer with an older version to a program without a manifest.
        let (status, v) = unsafe {
            let mut v: OSVERSIONINFOW = std::mem::zeroed();
            v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
            (RtlGetVersion(&mut v), v)
        };
        if status == 0 {
            return format!(
                "Windows {}.{}.{}",
                v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber
            );
        }
        "Windows".to_owned()
    }
    #[cfg(not(windows))]
    std::env::consts::OS.to_owned()
}
