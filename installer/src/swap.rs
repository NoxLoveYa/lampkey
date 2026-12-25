//! `uninstall.exe` removes the app without a window itself: its exe has to get out of the way of Inno Setup, while
//! Windows, which lists that path, has to find a working one there even if this program is ended at any moment. No file
//! but one made here is written to or deleted.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use crate::private;

/// Gives the running `exe` another name, in the temporary folder or beside `folder` where that one is on another disk,
/// and puts a copy of it, which does not run, in its place. Returns the other name, to be deleted once this program has
/// ended; `None`: there is none to delete. An error: nothing could be put back at the path, and a whole exe is where
/// the error says.
pub fn swap(exe: &Path, folder: &Path) -> Result<Option<PathBuf>, PathBuf> {
    let Ok(name) = private::random() else {
        return Ok(None);
    };
    let name = format!("{name}.exe");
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
) -> Result<Option<PathBuf>, PathBuf> {
    for other in others {
        // Beside the other name, so on the disk of the exe where that works: from there the copy comes to the path in
        // one step, and a run that is ended leaves nothing in the folder of the app.
        let Ok(name) = private::random() else {
            break;
        };
        let copy = other.with_file_name(format!("{name}.exe"));
        if copy_new(exe, &copy).is_err() {
            continue;
        }
        // With a second name for the running file, the copy replaces the first one in one step. A disk without hard
        // links, exFAT say, has the file renamed instead, and the path is empty until the copy is renamed there.
        if link(exe, &other).is_err() && rename(exe, &other).is_err() {
            let _ = fs::remove_file(&copy);
            continue;
        }
        if rename(&copy, exe).is_ok() {
            return Ok(Some(other));
        }
        // An empty path gets the copy, the exe itself or another copy of it; twice, as a virus scanner lets go again.
        let there = exe.exists()
            || (0..2).any(|again| {
                if again > 0 {
                    thread::sleep(Duration::from_secs(1));
                }
                rename(&copy, exe).is_ok()
                    || rename(&other, exe).is_ok()
                    || copy_new(&other, exe).is_ok()
            });
        if !there {
            // Both stay: a virus scanner that took the one may have left the other.
            return Err(if copy.exists() { copy } else { other });
        }
        let _ = fs::remove_file(&copy);
        return Ok(Some(other).filter(|other| other.exists()));
    }
    Ok(None)
}

/// A new file that holds what `from` does. What is at `to` already is left as it is, and nothing half written stays.
fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    let mut from = fs::File::open(from)?;
    let mut new = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)?;
    let copied = io::copy(&mut from, &mut new);
    drop(new);
    if copied.is_err() {
        let _ = fs::remove_file(to);
    }
    copied.map(drop)
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        ffi::OsString,
        os::windows::fs::OpenOptionsExt,
        process::Command,
        process::Stdio,
    };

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
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        names
    }

    fn no() -> io::Result<()> {
        Err(io::ErrorKind::PermissionDenied.into())
    }

    /// The exe runs, and afterwards its path can be deleted like any file: Inno Setup does that.
    fn frees_the_path_of_a_running_exe(test: &str, links: bool) {
        let (scratch, exe, out) = folders(test);
        let ping = private::system_folder().join(r"System32\ping.exe");
        fs::copy(ping, &exe).unwrap();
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
        let beside = names(out.parent().unwrap());
        let deleted = fs::remove_file(&exe);
        runs.kill().unwrap();
        runs.wait().unwrap();

        assert_eq!(other, Ok(Some(out.clone())));
        assert!(is == was, "the same program is at its path");
        assert_eq!(left, ["uninstall.exe"]);
        assert_eq!(beside, ["out.exe"]);
        deleted.expect("what is at the path does not run");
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
    fn a_file_of_somebody_else_beside_the_exe_stays() {
        for links in [true, false] {
            let (scratch, exe, out) = folders(&format!("swap-theirs-{links}"));
            let theirs = scratch.0.join("theirs.txt");
            fs::write(&theirs, "theirs").unwrap();
            let beside = exe.with_file_name("uninstall.exe.new");
            fs::hard_link(&theirs, &beside).unwrap();
            let other = swap_with(
                &exe,
                [out.clone()],
                |from, to| {
                    if links { fs::hard_link(from, to) } else { no() }
                },
                |from, to| fs::rename(from, to),
            );
            assert_eq!(other, Ok(Some(out)));
            assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
            assert_eq!(fs::read_to_string(&beside).unwrap(), "theirs");
        }
    }

    #[test]
    fn whatever_step_fails_the_exe_stays_at_its_path() {
        let intact = |exe: &Path| {
            assert_eq!(fs::read_to_string(exe).unwrap(), "the exe");
            assert_eq!(names(exe.parent().unwrap()), ["uninstall.exe"]);
        };
        let left = |out: &Path| names(out.parent().unwrap());

        // The copy can not be made.
        let (scratch, exe, _) = folders("swap-no-copy");
        let nowhere = scratch.0.join("nowhere").join("out.exe");
        assert_eq!(
            swap_with(&exe, [nowhere], |_, _| no(), |_, _| no()),
            Ok(None)
        );
        intact(&exe);

        // The exe gets no other name.
        let (_scratch, exe, out) = folders("swap-no-name");
        let other = swap_with(&exe, [out.clone()], |_, _| no(), |_, _| no());
        assert_eq!(other, Ok(None));
        intact(&exe);
        assert!(left(&out).is_empty());

        // The copy does not come to the path: with a hard link, and without.
        for links in [true, false] {
            let (_scratch, exe, out) = folders(&format!("swap-no-place-{links}"));
            let first = Cell::new(true);
            let other = swap_with(
                &exe,
                [out.clone()],
                |from, to| {
                    if links { fs::hard_link(from, to) } else { no() }
                },
                |from, to| {
                    if to == exe && first.replace(false) {
                        no()
                    } else {
                        fs::rename(from, to)
                    }
                },
            );
            intact(&exe);
            // A link is left to be deleted; without one the copy got there the second time.
            assert_eq!(other, Ok(Some(out.clone())));
            assert_eq!(left(&out), ["out.exe"]);
        }

        // Nor can anything be renamed there: the exe is copied back.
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
        assert_eq!(other, Ok(Some(out.clone())));
        assert_eq!(left(&out), ["out.exe"]);

        // Nothing gets an exe to the path, the second time neither: it is said where it is.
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
        let copy = other.unwrap_err();
        assert_eq!(fs::read_to_string(&copy).unwrap(), "the exe");
        assert_eq!(fs::read_to_string(&out).unwrap(), "the exe");
        assert!(names(exe.parent().unwrap()).is_empty());

        // The renamed exe is taken away: the copy is named. Or the copy is: the exe is copied back, as nothing holds it.
        for lose_copy in [false, true] {
            let (_scratch, exe, out) = folders(&format!("swap-taken-{lose_copy}"));
            let other = swap_with(
                &exe,
                [out.clone()],
                |_, _| no(),
                |from, to| {
                    if from == exe {
                        return fs::rename(from, to);
                    }
                    if lose_copy && from != out {
                        let _ = fs::remove_file(from);
                    } else if !lose_copy {
                        let _ = fs::remove_file(&out);
                    }
                    no()
                },
            );
            if lose_copy {
                assert_eq!(other, Ok(Some(out)));
                assert_eq!(fs::read_to_string(&exe).unwrap(), "the exe");
            } else {
                assert_eq!(fs::read_to_string(other.unwrap_err()).unwrap(), "the exe");
            }
        }
    }
}
