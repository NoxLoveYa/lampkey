//! Start with the user's session: this app's value in the HKCU Run key (`nuk_desktop::autostart`, no admin).

use std::{io, path::Path};

pub use nuk_desktop::autostart::Autostart;

/// The value name; the installer writes and removes it too (installer/setup.iss). Releases up to 1.1.0 used another
/// (`carry_over`).
pub(crate) const APP_NAME: &str = "Lampkey";
/// Autostart starts the daemon tray-only.
const ARGS: [&str; 1] = ["--tray"];

/// The entry of this app. `exe` is the command the OS runs at login, normally `current_exe()`. Writes nothing.
pub fn entry(exe: &Path) -> io::Result<Autostart> {
    named(APP_NAME, exe)
}

/// [`entry`] under another name, so tests never touch the real entry.
pub(crate) fn named(name: &str, exe: &Path) -> io::Result<Autostart> {
    Autostart::new(name, exe, &ARGS)
}

/// Whether the Run key has a value `name`, on or turned off in Task Manager: [`Autostart::is_enabled`] says no to one
/// turned off, as it does to none.
#[cfg(windows)]
pub(crate) fn is_listed(name: &str) -> io::Result<bool> {
    use std::ptr::null_mut;

    use widestring::U16CString;
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_ANY, RegGetValueW},
    };

    let wide = |text: &str| {
        U16CString::from_str(text).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    };
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    let value = wide(name)?;
    // SAFETY: both texts end in 0, and neither the type nor the data is asked for.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_ANY,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    match code {
        ERROR_SUCCESS => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        _ => Err(io::Error::from_raw_os_error(code.cast_signed())),
    }
}

/// No Run key, and [`entry`] has said so by then.
#[cfg(not(windows))]
pub(crate) fn is_listed(_name: &str) -> io::Result<bool> {
    Ok(false)
}

#[cfg(all(test, windows))]
pub(crate) mod tests {
    use std::process::Command;

    use super::*;

    pub(crate) const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    pub(crate) const APPROVED: &str =
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    /// Removes the test entry even when an assert fails.
    pub(crate) struct Cleanup(pub(crate) Autostart);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.set_enabled(false);
        }
    }

    pub(crate) fn reg(args: &[&str]) -> String {
        let out = Command::new("reg").args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    pub(crate) fn run_key_value(name: &str) -> String {
        // Empty (apart from blank lines) when the value does not exist.
        reg(&["query", RUN, "/v", name])
    }

    fn test_name() -> String {
        format!("lampkey-test-{}", std::process::id())
    }

    #[test]
    fn enable_then_disable_round_trip() {
        let name = test_name();
        let exe = Path::new(r"C:\lampkey-test\lampkey.exe");
        let auto = Cleanup(named(&name, exe).unwrap());
        assert!(!auto.0.is_enabled().unwrap());

        auto.0.set_enabled(true).unwrap();
        assert!(auto.0.is_enabled().unwrap());
        let value = run_key_value(&name);
        assert!(value.contains("lampkey-test"), "{value}");
        assert!(value.contains("--tray"), "{value}");

        auto.0.set_enabled(false).unwrap();
        assert!(!auto.0.is_enabled().unwrap());
        assert!(run_key_value(&name).is_empty(), "entry is gone");
    }

    #[test]
    fn refresh_rewrites_a_stale_path_and_leaves_off_alone() {
        let name = test_name() + "-refresh";
        let stale = Path::new(r"C:\old-place\lampkey.exe");
        let moved = Path::new(r"C:\new-place\lampkey.exe");
        let cleanup = Cleanup(named(&name, stale).unwrap());

        assert!(!cleanup.0.refresh().unwrap(), "off stays off");
        assert_eq!(run_key_value(&name), "", "no entry was written");

        cleanup.0.set_enabled(true).unwrap();
        assert!(run_key_value(&name).contains("old-place"));

        let now = named(&name, moved).unwrap();
        assert!(now.refresh().unwrap());
        let value = run_key_value(&name);
        assert!(value.contains("new-place"), "{value}");
        assert!(!value.contains("old-place"), "{value}");
    }

    /// The installer and releases up to 1.1.0 (`auto-launch` 0.6) wrote the same two values: the quoted exe with
    /// `--tray`, and Task Manager's "enabled".
    #[test]
    fn what_the_installer_and_older_versions_wrote_is_ours() {
        let name = test_name() + "-old";
        let exe = r"C:\Users\Some One\AppData\Local\Programs\lampkey\lampkey.exe";
        let written = format!(r#""{exe}" --tray"#);
        let auto = Cleanup(named(&name, Path::new(exe)).unwrap());
        reg(&[
            "add", RUN, "/v", &name, "/t", "REG_SZ", "/d", &written, "/f",
        ]);
        let approve = |hex: &str| {
            reg(&[
                "add",
                APPROVED,
                "/v",
                &name,
                "/t",
                "REG_BINARY",
                "/d",
                hex,
                "/f",
            ]);
        };
        let line = format!("REG_SZ    {written}");

        approve("020000000000000000000000");
        assert!(auto.0.is_enabled().unwrap());
        assert!(auto.0.refresh().unwrap());
        assert!(run_key_value(&name).ends_with(&line), "same command");

        // Turned off in Task Manager: 3, then the time.
        approve("030000000102030405060708");
        assert!(!auto.0.is_enabled().unwrap());
        assert!(!auto.0.refresh().unwrap());
        assert!(run_key_value(&name).ends_with(&line), "left alone");
        assert!(!auto.0.is_enabled().unwrap(), "stays off");
    }
}
