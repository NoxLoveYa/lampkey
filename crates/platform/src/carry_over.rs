//! What a user of led-setter, the app's name up to 1.1.0, brings along: the data folders and the autostart entry.
//! Only the daemon moves them, and nothing is merged or overwritten.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    autostart::{self, Autostart},
    instance, paths,
};

const OLD_NAME: &str = "led-setter";

/// The old and the new data folder of the instance `label` under `base`.
fn folders(base: &Path, label: Option<&str>) -> (PathBuf, PathBuf) {
    (
        base.join(instance::scoped_with(OLD_NAME, label)),
        base.join(instance::scoped_with(paths::APP_DIR, label)),
    )
}

/// The data folder to use under `base`: the new one, or the old one while only that one exists. So a move that failed,
/// or a process that looks before the move, never starts the user empty.
pub(crate) fn dir_in_use(base: &Path, label: Option<&str>) -> PathBuf {
    let (old, new) = folders(base, label);
    if !new.exists() && old.is_dir() {
        old
    } else {
        new
    }
}

/// One data folder the daemon tried to move.
pub struct Move {
    from: PathBuf,
    to: PathBuf,
    result: io::Result<()>,
}

impl Move {
    pub fn log(&self) {
        let (from, to) = (self.from.display(), self.to.display());
        match &self.result {
            Ok(()) => log::info!("moved the data folder {from} to {to}"),
            Err(e) => log::warn!("cannot move {from} to {to}, it stays in use: {e}"),
        }
    }
}

/// Renames this instance's data folders to the new name. For the daemon that holds the single-instance lock, before
/// anything opens a file in them, the log included: hence the result, to be logged afterwards. A labelled test
/// instance moves its own folders only, never the shared ones.
#[must_use]
pub fn data_dirs() -> Vec<Move> {
    let (Some(config), Some(local)) = (dirs::config_dir(), dirs::data_local_dir()) else {
        return Vec::new();
    };
    move_dirs(&[&config, &local], instance::label().as_deref())
}

fn move_dirs(bases: &[&Path], label: Option<&str>) -> Vec<Move> {
    bases
        .iter()
        .filter_map(|base| {
            let (from, to) = folders(base, label);
            // A new folder that cannot be looked at counts as there.
            if !matches!(to.try_exists(), Ok(false)) || !from.is_dir() {
                return None;
            }
            let result = fs::rename(&from, &to);
            Some(Move { from, to, result })
        })
        .collect()
}

/// Releases up to 1.1.0 and their installer named the Run value after the app. When that entry is on, ours is turned
/// on for `exe`; either way the old one goes. One that Task Manager had turned off therefore stays off. Only for the
/// unlabelled daemon.
pub fn autostart(exe: &Path) -> io::Result<()> {
    move_entry(&autostart::named(OLD_NAME, exe)?, &autostart::entry(exe)?)
}

fn move_entry(old: &Autostart, new: &Autostart) -> io::Result<()> {
    // Ours first: a failure in between leaves autostart on, and the next start finishes.
    if old.is_enabled()? {
        new.set_enabled(true)?;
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

    #[test]
    fn the_settings_are_carried_over() {
        let root = tempfile::tempdir().unwrap();
        let (config, local) = bases(root.path());
        put(config.join(OLD_NAME).join("settings.json"), "settings");
        put(
            local
                .join(OLD_NAME)
                .join("providers")
                .join("installed.json"),
            "sdk",
        );
        put(
            config.join(format!("{OLD_NAME}-dev")).join("settings.json"),
            "labelled",
        );

        // A test instance moves its own folder and reads the shared ones where they are.
        let dev = || Paths::from_bases_labeled(&config, &local, Some("dev"));
        assert_eq!(read(dev().settings_file()), "labelled");
        assert_eq!(move_dirs(&[&config, &local], Some("dev")).len(), 1);
        assert_eq!(read(dev().settings_file()), "labelled");
        assert!(!config.join(format!("{OLD_NAME}-dev")).exists());
        assert!(config.join(OLD_NAME).exists() && local.join(OLD_NAME).exists());
        assert_eq!(read(dev().providers_dir().join("installed.json")), "sdk");

        let moved = move_dirs(&[&config, &local], None);
        assert_eq!(moved.len(), 2);
        assert!(moved.iter().all(|m| m.result.is_ok()));
        assert!(!config.join(OLD_NAME).exists() && !local.join(OLD_NAME).exists());
        let paths = Paths::from_bases(&config, &local);
        assert_eq!(
            paths.settings_file(),
            config.join(paths::APP_DIR).join("settings.json")
        );
        assert_eq!(read(paths.settings_file()), "settings");
        assert_eq!(read(paths.providers_dir().join("installed.json")), "sdk");
    }

    #[test]
    fn an_existing_new_folder_is_left_untouched() {
        let root = tempfile::tempdir().unwrap();
        let (config, local) = bases(root.path());
        put(config.join(OLD_NAME).join("settings.json"), "old");
        put(config.join(paths::APP_DIR).join("settings.json"), "new");
        // Even an empty one is not replaced.
        put(local.join(OLD_NAME).join("logs").join("daemon.log"), "old");
        fs::create_dir_all(local.join(paths::APP_DIR)).unwrap();

        assert!(move_dirs(&[&config, &local], None).is_empty());
        assert_eq!(read(config.join(OLD_NAME).join("settings.json")), "old");
        assert!(
            local
                .join(OLD_NAME)
                .join("logs")
                .join("daemon.log")
                .exists()
        );
        assert!(!local.join(paths::APP_DIR).join("logs").exists());
        let paths = Paths::from_bases(&config, &local);
        assert_eq!(read(paths.settings_file()), "new");
        assert!(paths.logs_dir().starts_with(local.join(paths::APP_DIR)));
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_that_cannot_be_moved_stays_in_use() {
        use std::os::windows::fs::OpenOptionsExt;

        let root = tempfile::tempdir().unwrap();
        let (config, local) = bases(root.path());
        let settings = config.join(OLD_NAME).join("settings.json");
        put(settings.clone(), "old");
        // A file held open inside keeps Windows from renaming the folder.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&settings)
            .unwrap();

        let moved = move_dirs(&[&config, &local], None);
        assert_eq!(moved.len(), 1);
        assert!(moved[0].result.is_err());
        assert!(!config.join(paths::APP_DIR).exists());
        assert_eq!(Paths::from_bases(&config, &local).settings_file(), settings);
        drop(held);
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

        #[test]
        fn autostart_on_stays_on_under_the_new_name_only() {
            let (old_name, old, new_name, new) = entries("on");
            old.0.set_enabled(true).unwrap();

            move_entry(&old.0, &new.0).unwrap();
            assert!(new.0.is_enabled().unwrap());
            assert!(run_key_value(&new_name).contains("new-place"));
            assert_eq!(run_key_value(&old_name), "", "the old entry is gone");

            // The next start finds no old entry and changes nothing.
            move_entry(&old.0, &new.0).unwrap();
            assert!(new.0.is_enabled().unwrap());
        }

        #[test]
        fn autostart_turned_off_in_task_manager_stays_off() {
            let (old_name, old, new_name, new) = entries("off");
            old.0.set_enabled(true).unwrap();
            // What Task Manager writes: 3, then the time.
            reg(&[
                "add",
                APPROVED,
                "/v",
                &old_name,
                "/t",
                "REG_BINARY",
                "/d",
                "030000000102030405060708",
                "/f",
            ]);
            assert!(!old.0.is_enabled().unwrap());

            move_entry(&old.0, &new.0).unwrap();
            assert!(!new.0.is_enabled().unwrap());
            assert_eq!(run_key_value(&new_name), "", "nothing was written");
            assert_eq!(run_key_value(&old_name), "", "the old entry is gone");
            assert_eq!(reg(&["query", APPROVED, "/v", &old_name]), "");
            assert!(!reg(&["query", RUN]).contains(&old_name));
        }
    }
}
