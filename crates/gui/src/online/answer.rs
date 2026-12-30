//! Whether Lampkey may go online for the presets other people shared: asked once, kept in `shared-presets.txt` beside
//! `settings.json`, and changed in Settings. Not one of the daemon's settings: only this window goes online for them.
//! Anything the file holds but the two words counts as not asked yet, so a damaged file never means yes.

use std::{io, path::Path};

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

pub fn write(dir: &Path, yes: bool) -> io::Result<()> {
    let word = if yes { "yes" } else { "no" };
    catalog::write_atomic(&dir.join(FILE), word.as_bytes())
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
