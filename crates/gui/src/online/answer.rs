//! Whether Lampkey may go online for the presets other people shared: asked once, kept in `shared-presets.txt` beside
//! `settings.json`, and changed in Settings. Not one of the daemon's settings: only this window goes online for them.
//! Anything the file holds but the two words counts as not asked yet, so a damaged file never means yes.

use std::{fs, io, path::Path};

const FILE: &str = "shared-presets.txt";
const READ_LIMIT: usize = 16;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    #[default]
    NotAsked,
    No,
    Yes,
}

pub fn read(dir: &Path) -> Answer {
    let text = catalog::read_limited(&dir.join(FILE), READ_LIMIT).unwrap_or_default();
    match text.trim_ascii() {
        b"yes" => Answer::Yes,
        b"no" => Answer::No,
        _ => Answer::NotAsked,
    }
}

/// An answer the next run will not know.
#[derive(Debug)]
pub struct Unkept {
    pub error: io::Error,
    /// It was a no, and the file that may still say yes could not be deleted.
    pub old_yes: bool,
}

/// Keeps the answer. When it cannot be written, the file of the old one is deleted: a yes must not count again once it
/// was taken back, and without the file the question is asked anew.
pub fn write(dir: &Path, yes: bool) -> Result<(), Unkept> {
    let word = if yes { "yes" } else { "no" };
    let file = dir.join(FILE);
    catalog::write_atomic(&file, word.as_bytes()).map_err(|error| {
        let left = fs::remove_file(&file).is_err_and(|gone| gone.kind() != io::ErrorKind::NotFound);
        Unkept {
            error,
            old_yes: left && !yes,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_comes_back_and_anything_else_is_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(read(dir), Answer::NotAsked);
        write(dir, true).unwrap();
        assert_eq!(read(dir), Answer::Yes);
        write(dir, false).unwrap();
        assert_eq!(read(dir), Answer::No);
        for damaged in ["", "yes?", "YES", "y", &"yes ".repeat(20)] {
            std::fs::write(dir.join(FILE), damaged).unwrap();
            assert_eq!(read(dir), Answer::NotAsked, "{damaged:?}");
        }
    }
}
