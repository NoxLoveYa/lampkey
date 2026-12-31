//! The online switch list (`docs/SWITCHES.md` §4.2): one `index.json` on GitHub, fetched on a worker thread the
//! first time the picker opens in a GUI run, checked with `Index::check_download` and kept in a cache file. The
//! transport, the thread and the way back to the UI thread are injected, so tests run the whole flow on the spot
//! against a fixture. Nothing here touches the window.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use catalog::{FetchError, Transport};
use led_core::switch_index::{INDEX_LIMIT, Index};

use crate::worker;

pub const URL: &str =
    "https://raw.githubusercontent.com/NoxLoveYa/lampkey/main/switches/index.json";

/// A cache younger than this is not asked again.
pub const CACHE_FRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// Room for any number of seconds. The file is read on the thread of the window.
const STAMP_LIMIT: usize = 32;

/// What a fetch came to.
#[derive(Debug)]
pub enum Fetched {
    /// A valid list newer than the one in use; it is already in the cache file.
    Newer(Index),
    /// Valid, but not newer: the list in use stays.
    NotNewer,
    /// The file is not on the server (404): the built-in list stays, without a warning.
    Missing,
    /// Offline, too large, damaged, not the schema this build reads: the picker says so.
    Failed(String),
}

/// Downloads and checks the index against `current`. Writes the cache file when the list is newer, and notes the
/// time of every answer the server really gave (a newer list, one that is not newer, no file): the next run within
/// [`CACHE_FRESH`] does not ask again. A failure is not noted, so the next run tries again.
pub fn fetch(transport: &dyn Transport, url: &str, current: &Index, cache: &Path) -> Fetched {
    let mut body = Vec::new();
    if let Err(e) = catalog::fetch(transport, url, INDEX_LIMIT as u64, &mut body, &mut |_| {}) {
        return match e {
            FetchError::NotFound => {
                mark_fetched(cache);
                Fetched::Missing
            }
            e => Fetched::Failed(e.to_string()),
        };
    }
    let Ok(json) = String::from_utf8(body) else {
        return Fetched::Failed("the online list is not text".into());
    };
    match Index::check_download(&json, current) {
        Ok(download) => {
            for (id, why) in &download.dropped {
                log::warn!("online switch list: {id} left out: {why}");
            }
            match download
                .index
                .to_json()
                .map_err(|e| e.to_string())
                .and_then(|text| {
                    catalog::write_atomic(cache, text.as_bytes()).map_err(|e| e.to_string())
                }) {
                Ok(()) => {}
                Err(e) => log::warn!("cannot keep the online switch list: {e}"),
            }
            mark_fetched(cache);
            Fetched::Newer(download.index)
        }
        Err(led_core::switch_index::DownloadError::NotNewer { .. }) => {
            mark_fetched(cache);
            Fetched::NotNewer
        }
        Err(e) => Fetched::Failed(e.to_string()),
    }
}

/// Where the time of the last answer is kept: next to the cache file, as the online presets keep theirs.
fn stamp_path(cache: &Path) -> PathBuf {
    cache.with_extension("fetched")
}

/// Notes now as the time of the last answer (unix seconds, one line). Best effort: without it the list is asked
/// again at the next run.
fn mark_fetched(cache: &Path) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Err(e) = catalog::write_atomic(&stamp_path(cache), secs.to_string().as_bytes()) {
        log::warn!("cannot note when the online switch list was fetched: {e}");
    }
}

/// When the list was last fetched: the noted time, else (a cache from before it was noted) the cache file's.
fn fetched_at(cache: &Path) -> Option<SystemTime> {
    let noted = catalog::read_limited(&stamp_path(cache), STAMP_LIMIT)
        .ok()
        .and_then(|t| std::str::from_utf8(&t).ok()?.trim().parse::<u64>().ok())
        .map(|secs| UNIX_EPOCH + Duration::from_secs(secs));
    noted.or_else(|| fs::metadata(cache).and_then(|m| m.modified()).ok())
}

/// The cached list when it is valid and newer than `builtin`.
pub fn load_cache(cache: &Path, builtin: &Index) -> Option<Index> {
    let json = String::from_utf8(catalog::read_limited(cache, INDEX_LIMIT).ok()?).ok()?;
    match Index::check_download(&json, builtin) {
        Ok(download) => Some(download.index),
        Err(e) => {
            log::debug!("cached switch list not used: {e}");
            None
        }
    }
}

/// Whether the last answer of the server (see [`fetch`]) is missing or older than [`CACHE_FRESH`] at `now`.
pub fn cache_is_stale(cache: &Path, now: SystemTime) -> bool {
    fetched_at(cache)
        .and_then(|at| now.duration_since(at).ok())
        .is_none_or(|age| age >= CACHE_FRESH)
}

pub use crate::worker::Spawn;
pub type Post = worker::Post<Fetched>;

/// How the GUI reaches the network: injected, so tests need no thread and no socket.
pub struct Fetcher {
    pub transport: Arc<dyn Transport + Send + Sync>,
    pub url: String,
    pub spawn: Spawn,
    /// Called on the worker thread; the GUI hops to its UI thread from there.
    pub post: Post,
}

impl Fetcher {
    /// Real HTTP on a thread of its own.
    pub fn native(post: Post) -> Self {
        Self {
            transport: Arc::new(catalog::Http::same_host()),
            url: URL.into(),
            spawn: worker::thread("switch-list"),
            post,
        }
    }

    /// Starts one fetch. Always ends with one `post`, even when the worker panics.
    pub fn start(&self, current: Index, cache: PathBuf) {
        let (transport, url) = (self.transport.clone(), self.url.clone());
        (self.spawn)(worker::job(
            self.post.clone(),
            || Fetched::Failed("the list check stopped unexpectedly".into()),
            move || fetch(transport.as_ref(), &url, &current, &cache),
        ));
    }
}

/// What `App::enable_switches` needs.
pub struct SwitchSetup {
    /// The user's own switch files (`Paths::switches_dir()`).
    pub yours: PathBuf,
    /// The cached online list (`Paths::switches_cache_file()`).
    pub cache: PathBuf,
    /// The list that ships in the app (`led_core::switches::builtin_index()`).
    pub builtin: Index,
    /// `None`: no network, the built-in and cached lists only.
    pub online: Option<Fetcher>,
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, sync::Mutex};

    use catalog::Response;
    use led_core::{switch_index::IndexEntry, switches::Status};

    use super::*;

    /// Serves one canned answer for any URL.
    struct Fixture {
        answer: Mutex<Option<Result<Vec<u8>, FetchError>>>,
        announce: Option<u64>,
    }

    impl Fixture {
        fn body(bytes: impl Into<Vec<u8>>) -> Self {
            Self {
                answer: Mutex::new(Some(Ok(bytes.into()))),
                announce: None,
            }
        }
        fn error(e: FetchError) -> Self {
            Self {
                answer: Mutex::new(Some(Err(e))),
                announce: None,
            }
        }
    }

    impl Transport for Fixture {
        fn get(&self, _: &str) -> Result<Response, FetchError> {
            let answer = self.answer.lock().unwrap().take().expect("one request");
            answer.map(|bytes| Response {
                content_length: self.announce,
                body: Box::new(Cursor::new(bytes)),
            })
        }
    }

    fn entry(id: &str, name: &str) -> IndexEntry {
        IndexEntry {
            id: id.into(),
            name: name.into(),
            maker: "Wooting".into(),
            housing: String::new(),
            wootility: None,
            gains: None,
            status: Status::Unmeasured,
            n: 0,
        }
    }

    fn index(generated: &str, entries: Vec<IndexEntry>) -> Index {
        Index::new(generated.into(), "a".repeat(40), entries)
    }

    fn builtin() -> Index {
        index(
            "2026-12-20T10:00:00Z",
            vec![entry("wooting/lekker-l60-v1", "Lekker L60 V1")],
        )
    }

    fn online_json(generated: &str) -> String {
        index(
            generated,
            vec![
                entry("wooting/lekker-l60-v1", "Lekker L60 V1"),
                entry("wooting/lekker-l45-v2", "Lekker L45 V2"),
            ],
        )
        .to_json()
        .unwrap()
    }

    fn run(fixture: &Fixture, cache: &Path) -> Fetched {
        fetch(
            fixture,
            "https://example.test/index.json",
            &builtin(),
            cache,
        )
    }

    #[test]
    fn a_newer_list_is_used_and_cached() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("switches").join("index.json");
        let got = run(&Fixture::body(online_json("2026-12-20T11:00:00Z")), &cache);
        let Fetched::Newer(index) = got else {
            panic!("not used: {got:?}");
        };
        assert_eq!(index.switches.len(), 2);
        // The next run starts from the cache.
        let cached = load_cache(&cache, &builtin()).expect("cache is valid and newer");
        assert_eq!(cached, index);
    }

    #[test]
    fn an_older_or_equal_list_is_ignored_and_not_cached() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        assert!(cache_is_stale(&cache, SystemTime::now()));
        for generated in ["2026-12-19T08:00:00Z", "2026-12-20T10:00:00Z"] {
            let got = run(&Fixture::body(online_json(generated)), &cache);
            assert!(matches!(got, Fetched::NotNewer), "{generated}: {got:?}");
        }
        assert!(!cache.exists());
        // The server answered: the list is not asked again within a day, though no list was kept.
        assert!(!cache_is_stale(&cache, SystemTime::now()));
        assert!(cache_is_stale(
            &cache,
            SystemTime::now() + CACHE_FRESH + Duration::from_secs(1)
        ));
    }

    #[test]
    fn a_failed_fetch_is_not_noted() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        run(&Fixture::body("{ not json"), &cache);
        run(
            &Fixture::error(FetchError::Network("connection refused".into())),
            &cache,
        );
        assert!(cache_is_stale(&cache, SystemTime::now()));
    }

    #[test]
    fn a_damaged_list_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        for body in ["{ not json", "", "{\"schema\":9,\"switches\":[]}"] {
            let got = run(&Fixture::body(body), &cache);
            assert!(matches!(got, Fetched::Failed(_)), "{body:?}: {got:?}");
        }
        let got = run(&Fixture::body(vec![0xff, 0xfe]), &cache);
        assert!(matches!(got, Fetched::Failed(_)), "{got:?}");
        assert!(!cache.exists());
    }

    #[test]
    fn a_bad_entry_is_left_out_and_the_rest_is_used() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        let json = online_json("2026-12-20T11:00:00Z").replacen(
            "\"switches\": [",
            "\"switches\": [{\"id\": \"NOT AN ID\"},",
            1,
        );
        let got = run(&Fixture::body(json), &cache);
        let Fetched::Newer(index) = got else {
            panic!("not used: {got:?}");
        };
        assert_eq!(index.switches.len(), 2);
    }

    #[test]
    fn an_oversize_list_is_refused_announced_or_not() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        let mut announced = Fixture::body("{}");
        announced.announce = Some(INDEX_LIMIT as u64 + 1);
        let got = run(&announced, &cache);
        assert!(matches!(got, Fetched::Failed(_)), "{got:?}");
        let streamed = Fixture::body(vec![b' '; INDEX_LIMIT + 1]);
        let got = run(&streamed, &cache);
        assert!(matches!(got, Fetched::Failed(_)), "{got:?}");
        assert!(!cache.exists());
    }

    #[test]
    fn offline_fails_and_a_404_is_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        let offline = Fixture::error(FetchError::Network("connection refused".into()));
        assert!(matches!(run(&offline, &cache), Fetched::Failed(_)));
        assert!(cache_is_stale(&cache, SystemTime::now()));
        let missing = Fixture::error(FetchError::NotFound);
        assert!(matches!(run(&missing, &cache), Fetched::Missing));
        assert!(
            !cache_is_stale(&cache, SystemTime::now()),
            "no file is an answer too"
        );
    }

    #[test]
    fn an_old_or_damaged_cache_is_not_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        assert!(load_cache(&cache, &builtin()).is_none());
        fs::write(&cache, "garbage").unwrap();
        assert!(load_cache(&cache, &builtin()).is_none());
        // A cache from before the app was updated: the built-in list is newer now.
        fs::write(&cache, online_json("2026-12-19T08:00:00Z")).unwrap();
        assert!(load_cache(&cache, &builtin()).is_none());
    }

    #[test]
    fn the_cache_is_stale_after_a_day_or_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index.json");
        assert!(cache_is_stale(&cache, SystemTime::now()));
        fs::write(&cache, "{}").unwrap();
        let now = SystemTime::now();
        assert!(!cache_is_stale(&cache, now));
        assert!(cache_is_stale(
            &cache,
            now + CACHE_FRESH + Duration::from_secs(1)
        ));
    }

    #[test]
    fn the_fetcher_posts_once_on_its_own_thread_even_when_the_worker_panics() {
        struct Panics;
        impl Transport for Panics {
            fn get(&self, _: &str) -> Result<Response, FetchError> {
                panic!("boom");
            }
        }
        let posted = Arc::new(Mutex::new(Vec::new()));
        let sink = posted.clone();
        let fetcher = Fetcher {
            transport: Arc::new(Panics),
            url: "https://example.test/index.json".into(),
            spawn: Box::new(|work| work()),
            post: Arc::new(move |f| sink.lock().unwrap().push(f)),
        };
        fetcher.start(builtin(), PathBuf::from("unused"));
        let posted = posted.lock().unwrap();
        assert_eq!(posted.len(), 1);
        assert!(matches!(posted[0], Fetched::Failed(_)));
    }
}
