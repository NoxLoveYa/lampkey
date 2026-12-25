//! What a user of led-setter, the app's name up to 1.1.0, keeps: the data folders, which stay where they are under the
//! old name, and the autostart entry, which the new name takes over.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{autostart, instance, paths};

const OLD_NAME: &str = "led-setter";

/// The old and the new data folder of the instance `label` under `base`.
fn folders(base: &Path, label: Option<&str>) -> (PathBuf, PathBuf) {
    (
        base.join(instance::scoped_with(OLD_NAME, label)),
        base.join(instance::scoped_with(paths::APP_DIR, label)),
    )
}

/// The data folder to use under `base`: the new one, or the old one while only that one exists. Nothing is renamed or
/// moved: 1.0.0 and 1.1.0 look under the old name only, so a user who goes back to one of them finds everything. All
/// processes ask here (`paths`), so they agree, and none makes a new folder that would hide an old one.
pub(crate) fn dir_in_use(base: &Path, label: Option<&str>) -> PathBuf {
    let (old, new) = folders(base, label);
    // A link that leads nowhere is there, as window.iss has it, and so is what can't be looked at.
    let missing = fs::symlink_metadata(&new).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    if missing && old.is_dir() { old } else { new }
}

/// One line when a folder of the old name is there beside the one in use, so that somebody who misses something knows
/// where to look. For the daemon's start.
pub fn log_unused_folders() {
    let (Some(config), Some(local)) = (dirs::config_dir(), dirs::data_local_dir()) else {
        return;
    };
    let label = instance::label();
    let used: Vec<String> = beside_an_old_one(&[&config, &local], label.as_deref())
        .iter()
        .map(|folder| folder.display().to_string())
        .collect();
    if !used.is_empty() {
        let old = instance::scoped_with(OLD_NAME, label.as_deref());
        log::info!(
            "using {}; a {old} folder beside it is left alone",
            used.join(" and ")
        );
    }
}

/// The folders in use under `bases` that have one of the old name beside them.
fn beside_an_old_one(bases: &[&Path], label: Option<&str>) -> Vec<PathBuf> {
    bases
        .iter()
        .map(|base| folders(base, label))
        .filter(|(old, new)| old.is_dir() && new.exists())
        .map(|(_, new)| new)
        .collect()
}

/// Releases up to 1.1.0 and their installer named the Run value after the app. A value of our own name, on or turned
/// off in Task Manager, is the newer word and stays as it is. Only without one is ours turned on for `exe`, when the old
/// one is on. The old one goes either way, so one that Task Manager had turned off stays off. Only for the unlabelled
/// daemon.
pub fn autostart(exe: &Path) -> io::Result<()> {
    move_entry(OLD_NAME, autostart::APP_NAME, exe)
}

fn move_entry(old_name: &str, new_name: &str, exe: &Path) -> io::Result<()> {
    let old = autostart::named(old_name, exe)?;
    // Ours first: a failure in between leaves autostart on, and the next start finishes.
    if !autostart::is_listed(new_name)? && old.is_enabled()? {
        autostart::named(new_name, exe)?.set_enabled(true)?;
    }
    old.set_enabled(false)
}

#[cfg(test)]
mod tests {
    use crate::paths::Paths;

    use super::*;

    /// A config and a local base, as `%APPDATA%` and `%LOCALAPPDATA%`.
    fn bases(root: &Path) -> (PathBuf, PathBuf) {
        (root.join("config"), root.join("local"))
    }

    fn put(file: PathBuf, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn read(file: PathBuf) -> String {
        fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
    }

    /// Everything the daemon, the GUI and the log write to, made as they would make it.
    fn write_through(paths: &Paths) {
        for folder in [
            paths.profiles_dir(),
            paths.switches_dir(),
            paths.presets_dir(),
            paths.online_presets_dir(),
            paths.providers_dir(),
            paths.catalog_dir(),
            paths.logs_dir(),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        put(paths.devices_file(), "devices");
        put(paths.switches_cache_file(), "cache");
    }

    #[test]
    fn the_old_folders_are_used_where_they_are_and_nothing_hides_them() {
        let root = tempfile::tempdir().unwrap();
        let (config, local) = bases(root.path());
        let old_settings = config.join(OLD_NAME).join("settings.json");
        let old_sdk = local
            .join(OLD_NAME)
            .join("providers")
            .join("installed.json");
        put(old_settings.clone(), "settings");
        put(old_sdk.clone(), "sdk");

        let paths = Paths::from_bases(&config, &local);
        write_through(&paths);
        assert_eq!(paths.settings_file(), old_settings);
        assert_eq!(paths.providers_dir().join("installed.json"), old_sdk);
        assert!(!config.join(paths::APP_DIR).exists() && !local.join(paths::APP_DIR).exists());
        assert!(beside_an_old_one(&[&config, &local], None).is_empty());
    }

    #[test]
    fn each_base_without_an_old_folder_gets_the_new_name() {
        let root = tempfile::tempdir().unwrap();
        let (config, local) = bases(root.path());
        // A new user.
        let paths = Paths::from_bases(&config, &local);
        assert!(
            paths
                .settings_file()
                .starts_with(config.join(paths::APP_DIR))
        );
        assert!(paths.logs_dir().starts_with(local.join(paths::APP_DIR)));

        // One base has the old folder, the other none.
        put(config.join(OLD_NAME).join("settings.json"), "settings");
        let paths = Paths::from_bases(&config, &local);
        assert_eq!(read(paths.settings_file()), "settings");
        assert!(paths.logs_dir().starts_with(local.join(paths::APP_DIR)));
    }

    #[test]
    fn with_both_there_the_new_one_is_used_and_the_old_one_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let (config, local) = bases(root.path());
        put(config.join(OLD_NAME).join("settings.json"), "old");
        put(config.join(paths::APP_DIR).join("settings.json"), "new");
        // Even an empty one is the one in use.
        put(local.join(OLD_NAME).join("logs").join("daemon.log"), "old");
        fs::create_dir_all(local.join(paths::APP_DIR)).unwrap();

        let paths = Paths::from_bases(&config, &local);
        write_through(&paths);
        assert_eq!(read(paths.settings_file()), "new");
        assert!(paths.logs_dir().starts_with(local.join(paths::APP_DIR)));
        assert_eq!(read(config.join(OLD_NAME).join("settings.json")), "old");
        assert_eq!(fs::read_dir(local.join(OLD_NAME)).unwrap().count(), 1);
        assert_eq!(
            beside_an_old_one(&[&config, &local], None),
            [config.join(paths::APP_DIR), local.join(paths::APP_DIR)]
        );
    }

    #[cfg(windows)]
    mod run_key {
        use crate::autostart::tests::{APPROVED, Cleanup, RUN, reg, run_key_value};

        use super::*;

        /// An old and a new entry under test names; both are removed at the end.
        fn entries(test: &str) -> (String, Cleanup, String, Cleanup) {
            let name = |age| format!("carry-over-test-{test}-{age}-{}", std::process::id());
            let entry = |name: &str, place: &str| {
                let exe = format!(r"C:\{place}\app.exe");
                Cleanup(autostart::named(name, Path::new(&exe)).unwrap())
            };
            let (old, new) = (name("old"), name("new"));
            let entries = (entry(&old, "old-place"), entry(&new, "new-place"));
            (old, entries.0, new, entries.1)
        }

        fn move_under(old_name: &str, new_name: &str) -> io::Result<()> {
            move_entry(old_name, new_name, Path::new(r"C:\new-place\app.exe"))
        }

        #[test]
        fn autostart_on_stays_on_under_the_new_name_only() {
            let (old_name, old, new_name, new) = entries("on");
            old.0.set_enabled(true).unwrap();

            move_under(&old_name, &new_name).unwrap();
            assert!(new.0.is_enabled().unwrap());
            assert!(run_key_value(&new_name).contains("new-place"));
            assert_eq!(run_key_value(&old_name), "", "the old entry is gone");

            // The next start finds no old entry and changes nothing.
            move_under(&old_name, &new_name).unwrap();
            assert!(new.0.is_enabled().unwrap());
        }

        #[test]
        fn autostart_turned_off_in_task_manager_stays_off() {
            let (old_name, old, new_name, new) = entries("off");
            old.0.set_enabled(true).unwrap();
            turn_off(&old_name);
            assert!(!old.0.is_enabled().unwrap());

            move_under(&old_name, &new_name).unwrap();
            assert!(!new.0.is_enabled().unwrap());
            assert_eq!(run_key_value(&new_name), "", "nothing was written");
            assert_eq!(run_key_value(&old_name), "", "the old entry is gone");
            assert_eq!(reg(&["query", APPROVED, "/v", &old_name]), "");
            assert!(!reg(&["query", RUN]).contains(&old_name));
        }

        /// What Task Manager writes to turn an entry off: 3, then the time.
        fn turn_off(name: &str) {
            reg(&[
                "add",
                APPROVED,
                "/v",
                name,
                "/t",
                "REG_BINARY",
                "/d",
                "030000000102030405060708",
                "/f",
            ]);
        }

        #[test]
        fn an_own_entry_turned_off_stays_off_beside_an_old_one_that_is_on() {
            let (old_name, old, new_name, new) = entries("own-off");
            old.0.set_enabled(true).unwrap();
            new.0.set_enabled(true).unwrap();
            turn_off(&new_name);

            move_under(&old_name, &new_name).unwrap();
            assert!(!new.0.is_enabled().unwrap());
            assert!(
                run_key_value(&new_name).contains("new-place"),
                "still listed"
            );
            assert_eq!(run_key_value(&old_name), "", "the old entry is gone");
        }

        #[test]
        fn an_own_entry_that_is_on_stays_on_beside_an_old_one_that_is_off() {
            let (old_name, old, new_name, new) = entries("own-on");
            old.0.set_enabled(true).unwrap();
            turn_off(&old_name);
            new.0.set_enabled(true).unwrap();

            move_under(&old_name, &new_name).unwrap();
            assert!(new.0.is_enabled().unwrap());
            assert!(run_key_value(&new_name).contains("new-place"));
            assert_eq!(run_key_value(&old_name), "", "the old entry is gone");
        }
    }
}
