//! Start with Windows as it really is: the app's own setting turns it on and off too, so the switch of an update asks
//! Windows and not the last setup.

use std::path::Path;

use nuk_desktop::autostart::Autostart;
use windows_registry::CURRENT_USER;

use crate::app;

/// The task of `setup.iss` and `app.iss`.
pub const TASK: &str = "autostart";

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Whether Windows starts the app of this folder at sign-in.
pub fn is_on(dir: &Path) -> bool {
    on_under(
        (app::APP_NAME, &dir.join(app::APP_EXE)),
        (app::OLD_NAME, &dir.join(app::OLD_APP_EXE)),
    )
}

/// Lampkey: an entry of the new name, on or off, is the newer word, as for the app
/// (crates/platform/src/carry_over.rs). That of the old releases counts only while there is none.
fn on_under(new: (&str, &Path), old: (&str, &Path)) -> bool {
    let listed = CURRENT_USER
        .open(RUN)
        .and_then(|key| key.get_value(new.0))
        .is_ok();
    let (name, exe) = if listed { new } else { old };
    entry_is_on(name, exe)
}

/// The entry `name` starts `exe` and was not turned off in Task Manager.
fn entry_is_on(name: &str, exe: &Path) -> bool {
    let entry = Autostart::new(name, exe, &["--tray"]);
    let value = CURRENT_USER.open(RUN).and_then(|key| key.get_string(name));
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
    use windows_registry::Type;

    use super::*;

    /// An entry under a test name, gone at the end.
    struct Entry(String, Autostart);

    impl Entry {
        fn new(age: &str, exe: &Path) -> Self {
            let name = format!("lampkey-setup-test-{age}-{}", std::process::id());
            let entry = Autostart::new(&name, exe, &["--tray"]).unwrap();
            Self(name, entry)
        }

        /// What Task Manager writes to turn an entry off: 3, then the time.
        fn turn_off(&self) {
            let off = [3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
            CURRENT_USER
                .create(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run")
                .unwrap()
                .set_bytes(&self.0, Type::Bytes, &off)
                .unwrap();
        }
    }

    impl Drop for Entry {
        fn drop(&mut self) {
            let _ = self.1.set_enabled(false);
        }
    }

    #[test]
    fn an_entry_of_the_new_name_wins_over_the_old_one() {
        let (exe, old_exe) = (Path::new(r"C:\x\new.exe"), Path::new(r"C:\x\old.exe"));
        let new = Entry::new("new", exe);
        let old = Entry::new("old", old_exe);
        let on = || on_under((&new.0, exe), (&old.0, old_exe));

        old.1.set_enabled(true).unwrap();
        assert!(on(), "only the old one is there");
        new.1.set_enabled(true).unwrap();
        new.turn_off();
        assert!(!on(), "the new one is off");
        new.1.set_enabled(true).unwrap();
        old.turn_off();
        assert!(on(), "the new one is on");
    }

    #[test]
    fn only_a_command_of_this_program_counts() {
        let exe = Path::new(r"C:\Users\me\AppData\Local\Programs\Lampkey\lampkey.exe");
        for (value, ours) in [
            (
                r#""c:\users\me\appdata\local\programs\lampkey\LAMPKEY.exe" --tray"#,
                true,
            ),
            (r#""E:\Tools\lampkey\lampkey.exe" --tray"#, false),
            (
                r#""C:\Users\me\AppData\Local\Programs\Lampkey\lampkey.exe.old" --tray"#,
                false,
            ),
        ] {
            assert_eq!(starts(value, exe), ours, "{value}");
        }
    }
}
