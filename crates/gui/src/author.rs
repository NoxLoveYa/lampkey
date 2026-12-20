//! The author a person last gave a preset or a calibration: `author.txt` in the folder of the store (Yours of the
//! presets, Yours of the switches). The file is a hint typed by hand, so it is read as untrusted: bounded, first
//! line only, cut to what a preset or a switch file holds.

use std::path::Path;

use led_core::switches::MAX_TEXT;

const FILE: &str = "author.txt";
/// Bytes read: `MAX_TEXT` characters of up to four bytes, a line end and some slack.
const READ_LIMIT: usize = MAX_TEXT * 4 + 16;

/// The author kept in `dir`; empty when there is none, or the file is too large or not text.
pub fn read(dir: &Path) -> String {
    let Ok(bytes) = catalog::read_limited(&dir.join(FILE), READ_LIMIT) else {
        return String::new();
    };
    cleaned(&String::from_utf8_lossy(&bytes))
}

/// Remembers `author` in `dir` for the next time. Best effort: a failure only means it is asked again.
pub fn write(dir: &Path, author: &str) {
    if let Err(e) = catalog::write_atomic(&dir.join(FILE), cleaned(author).as_bytes()) {
        log::warn!("cannot remember the author: {e}");
    }
}

fn cleaned(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    line.chars().take(MAX_TEXT).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_author_is_one_trimmed_line_within_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), "", "nothing kept yet");
        write(dir.path(), "  Ada \nsecond line");
        assert_eq!(read(dir.path()), "Ada");
        fs::write(dir.path().join(FILE), format!("{}\n", "é".repeat(100))).unwrap();
        assert_eq!(read(dir.path()).chars().count(), MAX_TEXT);
        // A file far over the limit is not read at all.
        fs::write(dir.path().join(FILE), vec![b'a'; 1 << 20]).unwrap();
        assert_eq!(read(dir.path()), "");
        write(&dir.path().join("new").join("deeper"), "Bo");
        assert_eq!(read(&dir.path().join("new").join("deeper")), "Bo");
    }
}
