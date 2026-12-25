//! The app as it is on this PC, from its uninstall entry.

use std::{
    fs, io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use windows_registry::CURRENT_USER;
use windows_sys::Win32::{
    Foundation::ERROR_SHARING_VIOLATION,
    Storage::FileSystem::{
        DELETE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_DATA,
    },
};

use crate::app;

pub const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Installed {
    pub version: String,
    pub dir: PathBuf,
    /// The switches that were on.
    pub tasks: Vec<String>,
    /// The program of Inno Setup that removes it.
    pub uninstaller: PathBuf,
}

/// What is installed, or `None`.
pub fn find() -> Option<Installed> {
    let key = CURRENT_USER
        .open(format!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{}_is1",
            app::APP_ID
        ))
        .ok()?;
    let text = |name: &str| key.get_string(name).unwrap_or_default();
    // `"C:\...\unins000.exe" /VERYSILENT`: the other command starts this program.
    let command = text("QuietUninstallString");
    let uninstaller = command.strip_prefix('"')?.split('"').next()?;
    Some(Installed {
        version: text("DisplayVersion"),
        dir: text("InstallLocation").trim_end_matches('\\').into(),
        tasks: text("Inno Setup: Selected Tasks")
            .split(',')
            .filter(|task| !task.is_empty())
            .map(str::to_owned)
            .collect(),
        uninstaller: uninstaller.into(),
    })
}

impl Installed {
    pub fn exe(&self) -> PathBuf {
        self.dir.join(app::APP_EXE)
    }

    /// Lampkey: an old release, which its user knows by the old name.
    pub fn has_old_name(&self) -> bool {
        !self.exe().exists() && self.dir.join(app::OLD_APP_EXE).exists()
    }

    /// The app of this folder runs. Lampkey: an old release has its exe under the old name.
    pub fn runs(&self) -> bool {
        in_use(&self.exe()) || in_use(&self.dir.join(app::OLD_APP_EXE))
    }
}

/// A program that runs, or a file another program holds: Windows would not let it be replaced.
pub fn in_use(file: &Path) -> bool {
    let opened = fs::OpenOptions::new()
        .access_mode(DELETE | FILE_WRITE_DATA)
        .share_mode(SHARE_ALL)
        .open(file);
    opened.is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32))
}

/// The folders the app writes to, those that are there. Lampkey: it writes to two, where the kit's app has one, and
/// each may keep the old name.
pub fn data() -> Vec<PathBuf> {
    let pairs = [
        (app::DATA_DIR, app::OLD_DATA_DIR),
        (app::LOCAL_DATA_DIR, app::OLD_LOCAL_DATA_DIR),
    ];
    in_use_of(
        pairs
            .into_iter()
            .filter(|(new, _)| !new.is_empty())
            .map(|(new, old)| (app::folder(new), app::folder(old))),
    )
}

/// Of each pair of a new and an old folder the one in use, if it is there. Windows may redirect both of the app to one
/// directory, which then is listed once.
fn in_use_of(pairs: impl Iterator<Item = (PathBuf, PathBuf)>) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = pairs
        .map(|(new, old)| current(new, old))
        .filter(|folder| there(folder))
        .collect();
    folders.dedup_by(|a, b| same(a, b));
    folders
}

/// The same name in the same directory, however the way there is written. The folder itself is not followed.
fn same(a: &Path, b: &Path) -> bool {
    let place = |folder: &Path| {
        let parent = fs::canonicalize(folder.parent()?).ok()?;
        Some((parent, folder.file_name()?.to_ascii_lowercase()))
    };
    a == b || place(a).is_some_and(|a| Some(a) == place(b))
}

/// The folder the app would use (crates/platform/src/carry_over.rs): the new one, or the one of the old name while only
/// that one exists.
fn current(new: PathBuf, old: PathBuf) -> PathBuf {
    let missing = fs::symlink_metadata(&new).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
    if missing && old.is_dir() { old } else { new }
}

/// A folder that can't be looked at counts, and so does a link that stands there: window.iss keeps both, and that has
/// to be told.
pub fn there(folder: &Path) -> bool {
    fs::symlink_metadata(folder).map_or_else(
        |error| error.kind() != io::ErrorKind::NotFound,
        |about| about.is_dir() || about.is_symlink(),
    )
}

/// The bytes that deleting a folder frees. No link or junction is followed: window.iss removes one in the folder without
/// what is behind it, and keeps a folder that is one itself.
pub fn size(folder: &Path) -> u64 {
    if fs::symlink_metadata(folder).is_ok_and(|about| about.is_symlink()) {
        return 0;
    }
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
        .map(|(path, about)| {
            if about.is_dir() {
                size(&path)
            } else if about.is_file() {
                about.len()
            } else {
                0
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    /// An empty folder of one test, removed at its end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let name = format!("lampkey-setup-{test}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            // Removes a junction as the junction it is.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(file: PathBuf, bytes: usize) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, vec![0; bytes]).unwrap();
    }

    /// A junction, which needs no admin rights.
    fn junction(link: &Path, to: &Path) {
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, to])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }

    #[test]
    fn no_link_counts_as_space_that_would_be_freed() {
        let scratch = Scratch::new("links");
        let root = &scratch.0;
        put(root.join("elsewhere").join("big"), 1000);
        put(root.join("data").join("deep").join("small"), 10);
        junction(&root.join("data").join("link"), &root.join("elsewhere"));
        junction(
            &root.join("data").join("deep").join("link"),
            &root.join("elsewhere"),
        );
        assert_eq!(size(&root.join("data")), 10);

        // The data folder itself as a link: it stays, so it frees nothing, but it is still there to be told about.
        let link = root.join("linked-data");
        junction(&link, &root.join("elsewhere"));
        assert_eq!(size(&link), 0);
        assert!(there(&link));
        // Also when what it leads to is gone.
        fs::remove_dir_all(root.join("elsewhere")).unwrap();
        assert!(there(&link));
        // At the new name it counts as there, as in window.iss: the old folder is not the one in use then.
        assert_eq!(current(link.clone(), root.join("data")), link);
    }

    #[test]
    fn one_directory_for_both_is_one_folder() {
        let scratch = Scratch::new("redirected");
        let root = &scratch.0;
        let roaming = root.join("roaming");
        put(roaming.join("new").join("file"), 1);
        put(roaming.join("old").join("file"), 1);
        put(root.join("apart").join("new").join("file"), 1);
        // Redirected, as through a junction: the same directory under another path.
        let local = root.join("local");
        junction(&local, &roaming);
        let of = |base: &Path| (base.join("new"), base.join("old"));

        let both = in_use_of([of(&roaming), of(&local)].into_iter());
        assert_eq!(both, [roaming.join("new")]);
        let two = in_use_of([of(&roaming), of(&root.join("apart"))].into_iter());
        assert_eq!(two, [roaming.join("new"), root.join("apart").join("new")]);
    }
}
