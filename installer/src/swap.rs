//! `uninstall.exe` removes the app without a window itself: its exe has to get out of the way of Inno Setup, while
//! Windows, which lists that path, has to find a working one there even if this program is ended at any moment.

use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

use crate::private;

/// What is added to the name of the exe for its copy. A run that was ended may leave one: the next one writes over it,
/// and `setup.iss` deletes it with the app.
const SPARE: &str = ".new";

/// Gives the running `exe` another name, in the temporary folder or beside `folder` where that one is on another disk,
/// and puts a copy of it, which does not run, in its place. Returns the other name, to be deleted once this program has
/// ended. `None`: there is none to delete.
pub fn swap(exe: &Path, folder: &Path) -> Option<PathBuf> {
    let name = format!("{}.exe", private::random().ok()?);
    let places = [Some(env::temp_dir()), folder.parent().map(Path::to_owned)];
    let others = places.into_iter().flatten().map(|place| place.join(&name));
    swap_with(
        exe,
        others,
        |from, to| fs::hard_link(from, to),
        |from, to| fs::rename(from, to),
    )
}

/// `swap` with the two steps that a test makes fail.
fn swap_with(
    exe: &Path,
    others: impl IntoIterator<Item = PathBuf>,
    link: impl Fn(&Path, &Path) -> io::Result<()>,
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Option<PathBuf> {
    let mut spare = OsString::from(exe);
    spare.push(SPARE);
    let spare = PathBuf::from(spare);
    if fs::copy(exe, &spare).is_err() {
        let _ = fs::remove_file(&spare);
        return None;
    }
    // With a second name for the running file, the copy replaces the first one in one step. A disk without hard links,
    // exFAT say, has the file renamed instead, and the path is empty until the copy is renamed there.
    let other = others
        .into_iter()
        .find(|to| link(exe, to).is_ok() || rename(exe, to).is_ok());
    if let Some(other) = &other
        && rename(&spare, exe).is_err()
        && !exe.exists()
        && rename(other, exe).is_err()
        && fs::copy(other, exe).is_err()
    {
        return None; // The path is empty: both stay.
    }
    let _ = fs::remove_file(&spare);
    other.filter(|other| other.exists())
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, os::windows::fs::OpenOptionsExt, process::Command, process::Stdio};

    use super::*;
    use crate::tests::Scratch;

    /// An "app" folder with an exe, and the place where its other name goes.
    fn folders(test: &str) -> (Scratch, PathBuf, PathBuf) {
        let scratch = Scratch::new(test);
        let (app, temp) = (scratch.0.join("app"), scratch.0.join("temp"));
        fs::create_dir_all(&app).unwrap();
        fs::create_dir_all(&temp).unwrap();
        let exe = app.join("uninstall.exe");
        fs::write(&exe, "the exe").unwrap();
        (scratch, exe, temp.join("out.exe"))
    }

    fn names(folder: &Path) -> Vec<OsString> {
        let entries = fs::read_dir(folder).unwrap();
        entries.map(|entry| entry.unwrap().file_name()).collect()
    }

    fn no() -> io::Result<()> {
        Err(io::ErrorKind::PermissionDenied.into())
    }

    /// The exe runs, and afterwards its path can be deleted like any file: Inno Setup does that.
    fn frees_the_path_of_a_running_exe(test: &str, links: bool) {
        let (scratch, exe, out) = folders(test);
        let ping = private::system_folder().join(r"System32\ping.exe");
        fs::copy(ping, &exe).unwrap();
        // What an interrupted run may leave.
        fs::write(exe.with_file_name("uninstall.exe.new"), "half").unwrap();
        let mut runs = Command::new(&exe)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let was = fs::read(&exe).unwrap();

        let other = swap_with(
            &exe,
            [out.clone()],
            |from, to| {
                if links { fs::hard_link(from, to) } else { no() }
            },
            |from, to| fs::rename(from, to),
        );
        let is = fs::read(&exe).unwrap();
        let left = names(exe.parent().unwrap());
        let deleted = fs::remove_file(&exe);
        runs.kill().unwrap();
        runs.wait().unwrap();

        assert_eq!(other, Some(out.clone()));
        assert!(is == was, "the same program is at its path");
        assert_eq!(left, ["uninstall.exe"]);
        deleted.expect("what is at the path does not run");
        assert!(out.exists());
        drop(scratch);
    }

    #[test]
    fn a_running_exe_leaves_a_copy_at_its_path() {
        frees_the_path_of_a_running_exe("swap-links", true);
    }

    #[test]
    fn also_on_a_disk_without_hard_links() {
        frees_the_path_of_a_running_exe("swap-renames", false);
    }

    #[test]
    fn whatever_step_fails_the_exe_stays_at_its_path() {
        let intact = |exe: &Path| {
            assert_eq!(fs::read_to_string(exe).unwrap(), "the exe");
            assert_eq!(names(exe.parent().unwrap()), ["uninstall.exe"]);
        };

        // The copy can not be made.
        let (_scratch, exe, out) = folders("swap-no-copy");
        let spare = exe.with_file_name("uninstall.exe.new");
        fs::create_dir(&spare).unwrap();
        assert_eq!(swap_with(&exe, [out], |_, _| no(), |_, _| no()), None);
        fs::remove_dir(spare).unwrap();
        intact(&exe);

        // The exe gets no other name.
        let (_scratch, exe, out) = folders("swap-no-name");
        assert_eq!(swap_with(&exe, [out], |_, _| no(), |_, _| no()), None);
        intact(&exe);

        // The copy does not come to the path: with a hard link, and without.
        for links in [true, false] {
            let (_scratch, exe, out) = folders(&format!("swap-no-place-{links}"));
            let other = swap_with(
                &exe,
                [out.clone()],
                |from, to| {
                    if links { fs::hard_link(from, to) } else { no() }
                },
                |from, to| {
                    if from.extension().is_some_and(|end| end == "new") {
                        no()
                    } else {
                        fs::rename(from, to)
                    }
                },
            );
            intact(&exe);
            // A link is left to be deleted; a renamed exe is back.
            assert_eq!(other, links.then_some(out));
        }

        // Nor can it be renamed back: it is copied back.
        let (_scratch, exe, out) = folders("swap-no-way-back");
        let only_out = |from: &Path, to: &Path| {
            if from == exe {
                fs::rename(from, to)
            } else {
                no()
            }
        };
        let other = swap_with(&exe, [out.clone()], |_, _| no(), only_out);
        intact(&exe);
        assert_eq!(other, Some(out));

        // Nothing gets an exe to the path: neither of the two there are is deleted.
        let (_scratch, exe, out) = folders("swap-nothing");
        let held = RefCell::new(None);
        let other = swap_with(
            &exe,
            [out.clone()],
            |_, _| no(),
            |from, to| {
                if from == exe {
                    return fs::rename(from, to);
                }
                // So that it can't be read either.
                if from == out {
                    let alone = fs::OpenOptions::new().read(true).share_mode(0).open(from);
                    held.replace(Some(alone?));
                }
                no()
            },
        );
        drop(held);
        assert_eq!(other, None);
        assert_eq!(fs::read_to_string(&out).unwrap(), "the exe");
        let spare = exe.with_file_name("uninstall.exe.new");
        assert_eq!(fs::read_to_string(spare).unwrap(), "the exe");
    }
}
