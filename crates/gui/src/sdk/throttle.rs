//! The daily update check: at most one catalog request per 24 hours, remembered across runs in a one-line file.

use std::{fs, io, path::PathBuf};

/// Seconds between two checks.
pub const INTERVAL: u64 = 24 * 60 * 60;

const FILE: &str = "sdk-update-check";

pub struct Throttle {
    file: PathBuf,
}

impl Throttle {
    /// `dir` is the catalog cache folder; it is created when the first check is marked.
    pub fn new(dir: &std::path::Path) -> Self {
        Self {
            file: dir.join(FILE),
        }
    }

    /// True when no check is recorded, the last one is at least a day old, or the clock went back (a stamp in the
    /// future would otherwise block checks for good).
    pub fn due(&self, now: u64) -> bool {
        match fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
        {
            Some(last) => last > now || now - last >= INTERVAL,
            None => true,
        }
    }

    /// Records a check at `now`, whatever its outcome: an offline machine asks once a day, not on every start.
    pub fn mark(&self, now: u64) -> io::Result<()> {
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&self.file, now.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_due_once_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let t = Throttle::new(&dir.path().join("catalog"));
        assert!(t.due(1_000), "never checked");
        t.mark(1_000).unwrap();
        assert!(!t.due(1_000));
        assert!(!t.due(1_000 + INTERVAL - 1));
        assert!(t.due(1_000 + INTERVAL));
        // A second GUI window sees the same stamp.
        assert!(!Throttle::new(&dir.path().join("catalog")).due(2_000));
    }

    #[test]
    fn a_stamp_in_the_future_or_a_garbled_one_does_not_block_checks() {
        let dir = tempfile::tempdir().unwrap();
        let t = Throttle::new(dir.path());
        t.mark(9_000).unwrap();
        assert!(t.due(100), "the clock went back");
        fs::write(dir.path().join(FILE), "soon").unwrap();
        assert!(t.due(100));
    }
}
