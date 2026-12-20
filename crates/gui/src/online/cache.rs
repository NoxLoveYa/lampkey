//! The online presets on disk (`docs/PRESETS.md` §3): `index.json` with the time it was fetched, and the preset
//! files by their SHA-256 (`files/<sha256>.json`). A file is named by its hash, so a name never holds other content,
//! and a reader checks the hash again anyway (`IndexEntry::check_download`).

use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use catalog::write_atomic;
use led_core::{preset::ONLINE_PRESET_LIMIT, preset_index::INDEX_LIMIT};

const INDEX: &str = "index.json";
/// Unix seconds of the last successful fetch, one line.
const STAMP: &str = "index.fetched";
const FILES: &str = "files";

pub struct Cache {
    dir: PathBuf,
}

/// 64 lower-case hex digits: the only names this cache writes, and a guard against a path in an untrusted field.
fn is_sha(sha: &str) -> bool {
    sha.len() == 64 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The file's bytes when it is at most `limit` long; larger or unreadable is `None`.
fn read_limited(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

impl Cache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn file_path(&self, sha: &str) -> Option<PathBuf> {
        is_sha(sha).then(|| self.dir.join(FILES).join(format!("{sha}.json")))
    }

    /// The cached index text and when it was fetched (unix seconds; 0 when the stamp is lost, so it counts as old).
    pub fn index(&self) -> Option<(String, u64)> {
        let json = String::from_utf8(read_limited(&self.dir.join(INDEX), INDEX_LIMIT)?).ok()?;
        let at = fs::read_to_string(self.dir.join(STAMP))
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        Some((json, at))
    }

    pub fn store_index(&self, json: &str, now: u64) -> io::Result<()> {
        write_atomic(&self.dir.join(INDEX), json.as_bytes())?;
        write_atomic(&self.dir.join(STAMP), now.to_string().as_bytes())
    }

    /// The bytes of the file with this hash, if it is stored and within the size limit. Not checked: the caller does.
    pub fn file(&self, sha: &str) -> Option<Vec<u8>> {
        read_limited(&self.file_path(sha)?, ONLINE_PRESET_LIMIT)
    }

    pub fn store_file(&self, sha: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self
            .file_path(sha)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a SHA-256"))?;
        write_atomic(&path, bytes)
    }

    /// The hashes of the stored files.
    pub fn stored(&self) -> HashSet<String> {
        let Ok(read) = fs::read_dir(self.dir.join(FILES)) else {
            return HashSet::new();
        };
        read.filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let sha = name.strip_suffix(".json")?;
                is_sha(sha).then(|| sha.to_owned())
            })
            .collect()
    }

    /// Deletes the stored files whose hash is not in `keep`, and any leftover temp file.
    pub fn prune(&self, keep: &HashSet<&str>) {
        let Ok(read) = fs::read_dir(self.dir.join(FILES)) else {
            return;
        };
        for entry in read.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let kept = name
                .strip_suffix(".json")
                .is_some_and(|sha| keep.contains(sha));
            if !kept && entry.file_type().is_ok_and(|t| t.is_file()) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn the_index_comes_back_with_its_time_and_a_lost_stamp_counts_as_old() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().join("presets"));
        assert!(cache.index().is_none(), "nothing yet");
        cache.store_index("{}", 1_700).unwrap();
        assert_eq!(cache.index(), Some(("{}".to_owned(), 1_700)));
        fs::remove_file(dir.path().join("presets").join(STAMP)).unwrap();
        assert_eq!(cache.index(), Some(("{}".to_owned(), 0)));
    }

    #[test]
    fn files_are_kept_by_hash_and_prune_drops_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().to_path_buf());
        cache.store_file(SHA_A, b"a").unwrap();
        cache.store_file(SHA_B, b"b").unwrap();
        assert_eq!(cache.file(SHA_A).as_deref(), Some(&b"a"[..]));
        assert_eq!(cache.stored(), HashSet::from([SHA_A.into(), SHA_B.into()]));
        cache.prune(&HashSet::from([SHA_B]));
        assert!(cache.file(SHA_A).is_none());
        assert_eq!(cache.stored(), HashSet::from([SHA_B.into()]));
    }

    #[test]
    fn a_name_that_is_not_a_hash_never_reaches_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().to_path_buf());
        assert!(cache.store_file("../index", b"x").is_err());
        assert!(cache.file("../index").is_none());
        assert!(cache.file(&SHA_A.to_uppercase()).is_none());
    }

    #[test]
    fn a_stored_file_over_the_limit_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().to_path_buf());
        cache
            .store_file(SHA_A, &vec![b' '; ONLINE_PRESET_LIMIT + 1])
            .unwrap();
        assert!(cache.file(SHA_A).is_none());
    }
}
