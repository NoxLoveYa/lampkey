//! Start with the user's session: HKCU Run key on Windows (no admin), via `auto-launch`.

use std::{io, path::Path};

use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};

const APP_NAME: &str = "led-setter";
/// Autostart starts the daemon tray-only.
const ARGS: [&str; 1] = ["--tray"];

pub struct Autostart(AutoLaunch);

impl Autostart {
    /// `exe` is the command the OS runs at login, normally `current_exe()`.
    pub fn new(exe: &Path) -> io::Result<Self> {
        let exe = exe
            .to_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "exe path is not UTF-8"))?;
        AutoLaunchBuilder::new()
            .set_app_name(APP_NAME)
            .set_app_path(exe)
            .set_args(&ARGS)
            // The default tries HKLM first.
            .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
            .build()
            .map(Self)
            .map_err(io::Error::other)
    }

    pub fn is_enabled(&self) -> io::Result<bool> {
        self.0.is_enabled().map_err(io::Error::other)
    }

    pub fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        let result = if enabled {
            self.0.enable()
        } else {
            self.0.disable()
        };
        result.map_err(io::Error::other)
    }
}
