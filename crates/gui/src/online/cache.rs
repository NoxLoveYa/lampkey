//! The online presets on disk (`docs/PRESETS.md` §3): `index.json` with the time it was fetched, and the preset
//! files by their SHA-256 (`files/<sha256>.json`). A file is named by its hash, so a name never holds other content,
//! and a reader checks the hash again anyway (`IndexEntry::check_download`).

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use catalog::write_atomic;
use led_core::{preset::ONLINE_PRESET_LIMIT, preset_index::INDEX_LIMIT};

const INDEX: &str = "index.json";
/// Unix seconds of the last successful fetch, one line.
const STAMP: &str = "index.fetched";
/// Room for any number of seconds. The file is read on the thread of the window.
const STAMP_LIMIT: usize = 32;
const FILES: &str = "files";
/// How long a `.tmp` file is left alone: a download in progress writes one.
const TEMP_GRACE: Duration = Duration::from_secs(5 * 60);

pub struct Cache {
    dir: PathBuf,
}

/// 64 lower-case hex digits: the only names this cache writes, and a guard against a path in an untrusted field.
fn is_sha(sha: &str) -> bool {
    sha.len() == 64 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The file's bytes when it is at most `limit` long; larger or unreadable is `None`.
fn read_limited(path: &Path, limit: usize) -> Option<Vec<u8>> {
    catalog::read_limited(path, limit).ok()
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
        let at = read_limited(&self.dir.join(STAMP), STAMP_LIMIT)
            .and_then(|t| std::str::from_utf8(&t).ok()?.trim().parse().ok())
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

    /// Forgets the list the server no longer has: `index.json` and its time.
    pub fn clear_index(&self) {
        for name in [INDEX, STAMP] {
            let _ = fs::remove_file(self.dir.join(name));
        }
    }

    /// Deletes the stored files whose hash is not in `keep`, and any temp file left behind by a crash. A temp file
    /// younger than `TEMP_GRACE` may be a download that is being written right now, so it stays.
    pub fn prune(&self, keep: &HashSet<&str>) {
        let Ok(read) = fs::read_dir(self.dir.join(FILES)) else {
            return;
        };
        for entry in read.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let kept = name
                .strip_suffix(".json")
                .is_some_and(|sha| keep.contains(sha));
            let writing = name.ends_with(".tmp")
                && entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_none_or(|age| age < TEMP_GRACE);
            if !kept && !writing && entry.file_type().is_ok_and(|t| t.is_file()) {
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
        // A file that is no stamp of ours is not read into memory, whatever it starts with.
        let long = format!("1700{}", " ".repeat(STAMP_LIMIT));
        fs::write(dir.path().join("presets").join(STAMP), long).unwrap();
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
    fn clearing_the_index_forgets_the_list_and_its_time_but_not_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().to_path_buf());
        cache.store_index("{}", 1_700).unwrap();
        cache.store_file(SHA_A, b"a").unwrap();
        cache.clear_index();
        assert!(cache.index().is_none());
        assert!(!dir.path().join(STAMP).exists());
        assert_eq!(cache.stored(), HashSet::from([SHA_A.into()]));
    }

    #[test]
    fn prune_leaves_a_young_temp_file_and_removes_an_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().to_path_buf());
        cache.store_file(SHA_A, b"a").unwrap();
        let files = dir.path().join(FILES);
        let (young, old) = (files.join("x.json.1-0.tmp"), files.join("y.json.1-1.tmp"));
        fs::write(&young, "half").unwrap();
        let file = fs::File::create(&old).unwrap();
        file.set_modified(std::time::SystemTime::now() - TEMP_GRACE * 2)
            .unwrap();
        drop(file);
        cache.prune(&HashSet::new());
        assert!(young.exists(), "a download may still be writing it");
        assert!(!old.exists());
        assert!(cache.stored().is_empty());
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
