//! Start with Windows as it really is: the app's own setting turns it on and off too, so the switch of an update asks
//! Windows and not the last setup.

use std::path::Path;

use nuk_desktop::autostart::Autostart;
use windows_registry::CURRENT_USER;

use crate::app;

/// The task of `setup.iss` and `app.iss`.
pub const TASK: &str = "autostart";

/// Whether Windows starts this program at sign-in: the entry names it and was not turned off in Task Manager.
pub fn is_on(exe: &Path) -> bool {
    let entry = Autostart::new(app::APP_NAME, exe, &["--tray"]);
    let value = CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .and_then(|key| key.get_string(app::APP_NAME));
    value.is_ok_and(|value| starts(&value, exe))
        && entry.is_ok_and(|entry| entry.is_enabled().unwrap_or(false))
}

/// The command `value` runs `exe`, in whatever capitals. A portable copy's does not.
fn starts(value: &str, exe: &Path) -> bool {
    let quoted = format!("\"{}\"", exe.display());
    value.to_lowercase().starts_with(&quoted.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_command_of_this_program_counts() {
        let exe = Path::new(r"C:\Users\me\AppData\Local\Programs\led-setter\led-setter.exe");
        for (value, ours) in [
            (
                r#""c:\users\me\appdata\local\programs\led-setter\LED-SETTER.exe" --tray"#,
                true,
            ),
            (r#""E:\Tools\led-setter\led-setter.exe" --tray"#, false),
            (
                r#""C:\Users\me\AppData\Local\Programs\led-setter\led-setter.exe.old" --tray"#,
                false,
            ),
        ] {
            assert_eq!(starts(value, exe), ours, "{value}");
        }
    }
}
