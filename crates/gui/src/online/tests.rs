//! The online presets' blocking half against a fake GitHub (no network): the list, a download and its checks, the
//! cache, and every way the network or the files can fail.

use std::sync::{Arc, Mutex};

use led_core::preset::PresetId;

use super::*;
use fixture::{FakeNet, NUMPAD_GLOW, SUNRISE, TIDE, file_url, publish};

#[path = "../../tests/ui/support/catalog.rs"]
mod fixture;

struct Rig {
    net: Arc<FakeNet>,
    env: Env,
    inbox: Arc<Mutex<Vec<Msg>>>,
    _dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let net = Arc::new(FakeNet::default());
        let backend = Backend::new(
            net.clone(),
            dir.path().join("presets"),
            fixture::INDEX_URL.into(),
            fixture::FILES_URL.into(),
        );
        let inbox: Arc<Mutex<Vec<Msg>>> = Arc::default();
        let queue = inbox.clone();
        let env = Env::new(
            backend,
            Arc::new(move |msg| queue.lock().unwrap().push(msg)),
            Box::new(|job| job()),
            Box::new(|| 5_000),
        );
        Self {
            net,
            env,
            inbox,
            _dir: dir,
        }
    }

    fn cancel() -> crate::sdk::backend::Cancel {
        Arc::default()
    }

    fn refresh(&self) -> IndexOutcome {
        self.env.refresh(1, Self::cancel());
        match self.inbox.lock().unwrap().pop() {
            Some(Msg::Index { round: 1, outcome }) => outcome,
            other => panic!("a refresh ends with one index message: {other:?}"),
        }
    }

    /// The result of downloading `id` (listed in the cached index), and the progress that came before it.
    fn download(&self, id: &str) -> (Result<led_core::preset::Preset, Failure>, Vec<u8>) {
        let (index, _) = self.env.cached_index().expect("an index is cached");
        let id: PresetId = id.parse().unwrap();
        let entry = index.find(&id).expect("listed").clone();
        self.env
            .download(1, entry, index.commit.clone(), Self::cancel());
        let mut msgs = std::mem::take(&mut *self.inbox.lock().unwrap());
        let Some(Msg::Downloaded { result, .. }) = msgs.pop() else {
            panic!("a download ends with one message");
        };
        let result = *result;
        let progress = msgs
            .into_iter()
            .map(|m| match m {
                Msg::Progress { pct, .. } => pct,
                other => panic!("only progress comes before the end: {other:?}"),
            })
            .collect();
        (result, progress)
    }
}

fn published() -> fixture::Published {
    publish(&[SUNRISE, NUMPAD_GLOW, TIDE])
}

#[test]
fn the_list_is_fetched_stored_with_its_time_and_read_back() {
    let rig = Rig::new();
    rig.net.put(&published());
    assert!(
        rig.env.cached_index().is_none(),
        "nothing before the first fetch"
    );
    let IndexOutcome::Fresh { index, at } = rig.refresh() else {
        panic!("a good index");
    };
    assert_eq!((index.presets.len(), at), (3, 5_000));
    let (cached, when) = rig.env.cached_index().unwrap();
    assert_eq!((cached, when), (*index, 5_000));
    assert_eq!(rig.net.count(fixture::INDEX_URL), 1);
}

#[test]
fn a_download_is_checked_kept_and_not_fetched_twice() {
    let rig = Rig::new();
    rig.net.put(&published());
    rig.refresh();
    let (first, progress) = rig.download("profile/sunrise");
    let preset = first.expect("a good file");
    assert_eq!((preset.name.as_str(), preset.layers.len()), ("Sunrise", 2));
    assert_eq!(
        progress.last(),
        Some(&100),
        "progress ends at 100: {progress:?}"
    );
    assert_eq!(rig.net.count(&file_url("profile/sunrise")), 1);
    assert_eq!(rig.env.stored().len(), 1);

    let (again, progress) = rig.download("profile/sunrise");
    assert_eq!(again.unwrap(), preset);
    assert!(progress.is_empty(), "a cache hit reports no progress");
    assert_eq!(
        rig.net.count(&file_url("profile/sunrise")),
        1,
        "the second time reads the cache"
    );
}

#[test]
fn a_file_that_is_not_the_one_listed_is_damaged_and_kept_nowhere() {
    let rig = Rig::new();
    let p = published();
    rig.net.put(&p);
    rig.refresh();
    // Same size, other bytes: the hash says no.
    let mut other = p.files["profile/sunrise"].clone();
    other[10] ^= 1;
    rig.net.serve(&file_url("profile/sunrise"), other);
    assert_eq!(rig.download("profile/sunrise").0, Err(Failure::Damaged));
    assert!(rig.env.stored().is_empty());
    // Not text.
    rig.net.serve(
        &file_url("effect/tide"),
        vec![0xff; p.files["effect/tide"].len()],
    );
    assert_eq!(rig.download("effect/tide").0, Err(Failure::Damaged));
    // Listed but not on the server.
    rig.net.missing(&file_url("effect/numpad-glow"));
    assert_eq!(rig.download("effect/numpad-glow").0, Err(Failure::Damaged));
}

#[test]
fn a_file_larger_than_listed_is_refused_before_it_is_read_whole() {
    let rig = Rig::new();
    let p = published();
    rig.net.put(&p);
    rig.refresh();
    let listed = p.files["effect/tide"].len();
    rig.net
        .serve(&file_url("effect/tide"), vec![b' '; listed * 4]);
    // The index says it is small: a bigger body is not the file listed, not a preset that is too large.
    assert_eq!(rig.download("effect/tide").0, Err(Failure::Damaged));
    assert!(rig.env.stored().is_empty());
}

#[test]
fn a_download_reports_the_entry_it_was_started_for() {
    let rig = Rig::new();
    rig.net.put(&published());
    rig.refresh();
    let (index, _) = rig.env.cached_index().unwrap();
    let entry = index.find(&"effect/tide".parse().unwrap()).unwrap().clone();
    rig.env
        .download(1, entry.clone(), index.commit.clone(), Rig::cancel());
    let msgs = rig.inbox.lock().unwrap();
    assert!(
        matches!(msgs.last(), Some(Msg::Downloaded { entry: of, .. }) if **of == entry),
        "{msgs:?}"
    );
}

#[test]
fn offline_keeps_the_cached_list_and_fails_downloads_as_offline() {
    let rig = Rig::new();
    rig.net.put(&published());
    rig.refresh();
    rig.net.set_offline(true);
    assert!(matches!(rig.refresh(), IndexOutcome::Offline));
    assert_eq!(rig.env.cached_index().unwrap().0.presets.len(), 3);
    assert_eq!(rig.download("profile/sunrise").0, Err(Failure::Offline));
    // What was downloaded before still opens with no network.
    rig.net.set_offline(false);
    rig.download("profile/sunrise").0.unwrap();
    rig.net.set_offline(true);
    let total = rig.net.total();
    rig.download("profile/sunrise").0.unwrap();
    assert_eq!(rig.net.total(), total, "no request for a cached file");
}

#[test]
fn no_index_on_the_server_is_missing_not_an_error_and_the_cache_is_forgotten() {
    let rig = Rig::new();
    rig.net.missing(fixture::INDEX_URL);
    assert!(matches!(rig.refresh(), IndexOutcome::Missing));
    rig.net.put(&published());
    rig.refresh();
    rig.download("profile/sunrise").0.unwrap();
    assert_eq!(rig.env.stored().len(), 1);
    rig.net.missing(fixture::INDEX_URL);
    assert!(matches!(rig.refresh(), IndexOutcome::Missing));
    assert!(
        rig.env.cached_index().is_none(),
        "the list the server no longer has does not come back on the next open"
    );
    assert!(rig.env.stored().is_empty(), "nor do its files");
}

#[test]
fn an_unreadable_index_is_refused_and_the_last_good_one_stays() {
    let rig = Rig::new();
    rig.net.put(&published());
    rig.refresh();
    let good = rig.env.cached_index().unwrap();
    for body in [
        b"{ not json".to_vec(),
        vec![0xff; 20],
        // A newer index schema.
        published()
            .index
            .to_json()
            .unwrap()
            .replacen("\"schema\":1", "\"schema\":9", 1)
            .into_bytes(),
        // Over the limit.
        vec![b' '; led_core::preset_index::INDEX_LIMIT + 10],
    ] {
        rig.net.serve(fixture::INDEX_URL, body);
        assert!(matches!(rig.refresh(), IndexOutcome::Unreadable));
        assert_eq!(rig.env.cached_index().unwrap(), good);
    }
}

#[test]
fn a_file_of_a_newer_app_is_its_own_failure() {
    let rig = Rig::new();
    let mut p = published();
    let newer = SUNRISE.1.replace("\"schema\": 2", "\"schema\": 99");
    let mut entry = p
        .index
        .find(&"profile/sunrise".parse().unwrap())
        .unwrap()
        .clone();
    fixture::forge(&mut entry, newer.as_bytes());
    p.index.presets.retain(|e| e.id != entry.id);
    p.index.presets.push(entry);
    p.index.presets.sort_by(|a, b| a.id.cmp(&b.id));
    p.files.insert("profile/sunrise".into(), newer.into_bytes());
    rig.net.put(&p);
    rig.refresh();
    assert!(matches!(
        rig.download("profile/sunrise").0,
        Err(Failure::Newer(_))
    ));
    assert!(
        rig.env.stored().is_empty(),
        "a file this build cannot use is not kept"
    );
}

#[test]
fn a_new_list_drops_the_files_it_no_longer_names() {
    let rig = Rig::new();
    rig.net.put(&published());
    rig.refresh();
    rig.download("profile/sunrise").0.unwrap();
    rig.download("effect/tide").0.unwrap();
    assert_eq!(rig.env.stored().len(), 2);
    rig.net.put(&publish(&[TIDE]));
    rig.refresh();
    let kept = rig.env.stored();
    assert_eq!(kept.len(), 1);
    assert!(kept.contains(&fixture::entry(TIDE.0, TIDE.1).sha256));
}

/// The list is shown before the file is here. One that says something else than the file, under the right hash, is
/// a damaged preset: from the network and from the cache.
#[test]
fn a_file_that_is_not_as_listed_is_damaged_also_from_the_cache() {
    let rig = Rig::new();
    let mut published = published();
    rig.net.put(&published);
    rig.refresh();
    rig.download("effect/tide").0.expect("a good file");
    let tide: PresetId = "effect/tide".parse().unwrap();
    let entry = published.index.presets.iter_mut().find(|e| e.id == tide);
    entry.unwrap().name = "Calm sea".into();
    rig.net.put(&published);
    rig.refresh();
    let (index, _) = rig.env.cached_index().unwrap();
    assert!(rig.env.cached(index.find(&tide).unwrap()).is_none());
    let (result, _) = rig.download("effect/tide");
    assert!(matches!(result, Err(Failure::Damaged)), "{result:?}");
}

#[test]
fn a_cancelled_download_ends_as_offline_and_keeps_nothing() {
    let rig = Rig::new();
    rig.net.put(&published());
    rig.refresh();
    let (index, _) = rig.env.cached_index().unwrap();
    let entry = index.find(&"effect/tide".parse().unwrap()).unwrap().clone();
    let cancel = Rig::cancel();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    rig.env.download(1, entry, index.commit.clone(), cancel);
    let msgs = rig.inbox.lock().unwrap();
    assert!(matches!(
        msgs.last(),
        Some(Msg::Downloaded { result, .. }) if matches!(**result, Err(Failure::Offline))
    ));
    assert!(rig.env.stored().is_empty());
}

/// GitHub as `net` has it, but the refresh is cancelled while it is answered: the list at its end, a 404 at once.
struct CancelledMeanwhile(Arc<FakeNet>, crate::sdk::backend::Cancel);

impl catalog::Transport for CancelledMeanwhile {
    fn get(&self, url: &str) -> Result<catalog::Response, catalog::FetchError> {
        let cancel = self.1.clone();
        let stop = move || cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        match self.0.get(url) {
            Ok(mut response) => {
                response.body = Box::new(AtItsEnd(response.body, Box::new(stop)));
                Ok(response)
            }
            Err(e) => {
                stop();
                Err(e)
            }
        }
    }
}

struct AtItsEnd(Box<dyn std::io::Read + Send>, Box<dyn Fn() + Send>);

impl std::io::Read for AtItsEnd {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(buf)?;
        if n == 0 {
            (self.1)();
        }
        Ok(n)
    }
}

/// The presets were left, or Stop: what that refresh brings must not replace or clear what a newer one stored.
#[test]
fn a_cancelled_refresh_writes_nothing() {
    let rig = Rig::new();
    rig.net.put(&published());
    rig.refresh();
    let newer = rig.env.cached_index().unwrap();
    for older in [Some(publish(&[TIDE])), None] {
        match &older {
            Some(p) => rig.net.put(p),
            None => rig.net.missing(fixture::INDEX_URL),
        }
        let cancel = Rig::cancel();
        let backend = Backend::new(
            Arc::new(CancelledMeanwhile(rig.net.clone(), cancel.clone())),
            rig._dir.path().join("presets"),
            fixture::INDEX_URL.into(),
            fixture::FILES_URL.into(),
        );
        job::refresh_index(&backend, &cancel, 9_000);
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert_eq!(rig.env.cached_index().unwrap(), newer);
    }
}

/// Against the real repository: `cargo test -p gui -- --ignored live`. Needs a connection; until the first presets
/// are pushed the server answers 404, which is a good outcome too.
#[test]
#[ignore = "talks to raw.githubusercontent.com"]
fn live_index_is_fetched_or_missing() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Backend::new(
        Arc::new(catalog::Http::new()),
        dir.path().to_path_buf(),
        work::INDEX_URL.into(),
        work::FILES_URL.into(),
    );
    let outcome = job::refresh_index(&backend, &Rig::cancel(), 1);
    assert!(
        matches!(outcome, IndexOutcome::Fresh { .. } | IndexOutcome::Missing),
        "{outcome:?}"
    );
}
