//! The Online group of the Presets view (`docs/PRESETS.md` §3, §4.1, §4.6): the cached index at once, a refresh when
//! it is missing or an hour old, a download once a row stays selected, and the words for every state in between.
//! What is fetched and checked is in `crate::online`; here is when it starts, what it changes on screen, and what
//! stops it. Nothing runs before the Presets view is opened, and leaving the view cancels what is running.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use led_core::{
    preset::{Preset, PresetId},
    preset_index::Index,
};
use slint::{Timer, TimerMode};

use super::{App, presets::sync_row};
use crate::{
    online::{Env, Failure, IndexOutcome, Msg, entries::entries},
    presets::{self, Entry, Fetch},
};

/// A row that stays selected this long is downloaded; arrowing through the list does not download every row.
const DWELL: Duration = Duration::from_millis(300);
/// A cached list younger than this is not fetched again when the view opens.
const FRESH_SECS: u64 = 60 * 60;

/// What a download was started for: the button the person pressed, run when the file is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Intent {
    Add,
    Try,
}

/// How the last refresh of the list went.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[default]
    Fine,
    Offline,
    Unreadable,
    Missing,
}

#[derive(Default)]
pub(crate) struct OnlineState {
    index: Option<Index>,
    /// When `index` was fetched, in unix seconds; 0 when unknown.
    at: u64,
    status: Status,
    refreshing: bool,
    /// The hashes of the files in the cache.
    stored: HashSet<String>,
    fetch: HashMap<PresetId, Fetch>,
    loaded: HashMap<PresetId, Preset>,
    /// The built-ins' ids: the online list hides them.
    hide: Vec<PresetId>,
    /// The entries of the Online group, rebuilt from the above.
    pub(crate) entries: Vec<Entry>,
    /// How many times `entries` was rebuilt.
    rebuilds: u64,
    intent: Option<(PresetId, Intent)>,
}

impl OnlineState {
    pub(crate) fn new(hide: Vec<PresetId>) -> Self {
        Self {
            hide,
            ..Self::default()
        }
    }

    /// The last refresh or download found no network: what is not downloaded cannot be added now.
    pub(crate) fn offline(&self) -> bool {
        self.status == Status::Offline
    }

    /// Counts up whenever `entries` is rebuilt.
    pub(super) fn generation(&self) -> u64 {
        self.rebuilds
    }

    fn rebuild(&mut self) {
        self.rebuilds += 1;
        self.entries = match &self.index {
            Some(index) => entries(index, &self.hide, &self.stored, &self.fetch, &self.loaded),
            None => Vec::new(),
        };
    }

    fn remote(&self, id: &PresetId) -> Option<&presets::Remote> {
        self.entries
            .iter()
            .filter_map(|e| e.online.as_ref())
            .find(|r| &r.index.id == id)
    }
}

/// The presets of the files of `index` that are in the cache, read and checked again.
fn cached_presets(env: &Env, index: &Index, stored: &HashSet<String>) -> HashMap<PresetId, Preset> {
    index
        .presets
        .iter()
        .filter(|e| stored.contains(&e.sha256))
        .filter_map(|e| Some((e.id.clone(), env.cached(e)?)))
        .collect()
}

/// The worker side: the environment and what stops it.
pub(crate) struct Ctl {
    /// Shared so a job can start with no borrow of the controller held: it may answer on the spot.
    env: Rc<Env>,
    /// Bumped on leaving the view: an answer of an older number is ignored.
    round: u64,
    cancel: Arc<AtomicBool>,
    dwell: Timer,
}

/// What the view shows about the online list.
#[derive(Default)]
pub(crate) struct OnlineView {
    /// "Online list updated 5 min ago", or "Updating the online list…".
    pub age: String,
    pub busy: bool,
    pub banner_subject: String,
    pub banner_message: String,
    /// Shown in the Online group when it has no rows.
    pub note: String,
    pub retry: bool,
}

/// "just now", "5 min ago", "3 h ago", "2 days ago".
pub(crate) fn age_text(secs: u64) -> String {
    match secs {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => {
            let days = secs / 86_400;
            format!("{days} {} ago", if days == 1 { "day" } else { "days" })
        }
    }
}

pub(crate) fn view(state: &OnlineState, now: Option<u64>) -> OnlineView {
    let Some(now) = now else {
        return OnlineView::default();
    };
    let since = now.saturating_sub(state.at);
    let mut v = OnlineView {
        busy: state.refreshing,
        ..OnlineView::default()
    };
    v.age = match (state.refreshing, &state.index) {
        (true, _) => "Updating the online list…".to_owned(),
        (false, Some(_)) if state.at > 0 => {
            format!("Online list updated {}", age_text(since))
        }
        _ => String::new(),
    };
    match (&state.index, state.status) {
        (Some(_), Status::Offline) => {
            v.banner_subject = "Can't reach GitHub.".into();
            v.banner_message = format!(
                "Online presets are the list from {}. Downloaded ones still work.",
                age_text(since)
            );
        }
        (Some(_), Status::Unreadable) => {
            v.banner_subject = "The online list could not be read.".into();
            v.banner_message = "Showing the last good one.".into();
        }
        (None, Status::Offline) => {
            v.note = "Online presets need a connection".into();
            v.retry = true;
        }
        (None, Status::Unreadable) => {
            v.note = "The online list could not be read.".into();
            v.retry = true;
        }
        (None, Status::Missing) => v.note = "No online presets yet.".into(),
        (None, Status::Fine) if state.refreshing => v.note = "Loading online presets…".into(),
        _ => {}
    }
    v
}

impl App {
    /// The environment of the online presets; without one the view has no Online group. What is in the cache shows
    /// at once (no network), so the gallery's tab can list the downloaded presets before the view was ever opened.
    pub fn enable_online(&self, env: Env) {
        *self.online.borrow_mut() = Some(Ctl {
            env: Rc::new(env),
            round: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            dwell: Timer::default(),
        });
        self.online_load_cached();
        self.sync_presets_ui();
    }

    pub(crate) fn online_now(&self) -> Option<u64> {
        self.online.borrow().as_ref().map(|c| c.env.now())
    }

    /// The cached list, its time and the presets of the files in the cache, read without the network. Nothing
    /// changes when there is no cached list.
    fn online_load_cached(&self) {
        let Some(env) = self.online.borrow().as_ref().map(|c| c.env.clone()) else {
            return;
        };
        let Some((index, at)) = env.cached_index() else {
            return;
        };
        let stored = env.stored();
        let loaded = cached_presets(&env, &index, &stored);
        let mut s = self.state.borrow_mut();
        let online = &mut s.presets.online;
        online.index = Some(index);
        online.at = at;
        online.stored = stored;
        online.loaded = loaded;
        online.rebuild();
    }

    /// The Presets view opened: the cached list shows now, and a refresh starts when it is missing or old.
    pub(crate) fn online_opened(&self) {
        let Some(env) = self.online.borrow().as_ref().map(|c| c.env.clone()) else {
            // No Online group: the folder was read again, so the list shows it.
            return self.sync_presets_ui();
        };
        if self.state.borrow().presets.online.index.is_none() {
            self.online_load_cached();
        }
        let now = env.now();
        let due = {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.stored = env.stored();
            online.rebuild();
            online.index.is_none() || online.at > now || now - online.at >= FRESH_SECS
        };
        if due {
            self.online_refresh();
        } else {
            self.sync_presets_ui();
        }
        self.online_selection_changed();
    }

    /// Refresh, Retry and F5: fetches the list now.
    pub(crate) fn online_refresh(&self) {
        let job = self
            .online
            .borrow()
            .as_ref()
            .map(|c| (c.env.clone(), c.round, c.cancel.clone()));
        {
            let mut s = self.state.borrow_mut();
            if s.presets.online.refreshing {
                return;
            }
            s.presets.online.refreshing = job.is_some();
        }
        // The guard is gone before the job starts: a job that answers on the spot may reach back in.
        let Some((env, round, cancel)) = job else {
            return;
        };
        env.refresh(round, cancel);
        self.sync_presets_ui();
    }

    /// The window left the Presets view: what runs stops, and what was coming down is not downloaded any more.
    pub(crate) fn online_left(&self) {
        {
            let mut guard = self.online.borrow_mut();
            let Some(ctl) = guard.as_mut() else { return };
            ctl.cancel.store(true, Ordering::Relaxed);
            ctl.cancel = Arc::new(AtomicBool::new(false));
            ctl.round += 1;
            ctl.dwell.stop();
        }
        let mut s = self.state.borrow_mut();
        let online = &mut s.presets.online;
        online.refreshing = false;
        online.intent = None;
        online
            .fetch
            .retain(|_, f| !matches!(f, Fetch::Downloading(_)));
        online.rebuild();
    }

    /// The selection or the list changed: an online row that is not here starts its dwell, a cached one is read.
    pub(crate) fn online_selection_changed(&self) {
        let (selected, offline) = {
            let s = self.state.borrow();
            let selected = s
                .presets
                .selected
                .as_deref()
                .and_then(|k| s.presets.entry(k))
                .and_then(|e| {
                    e.online
                        .as_ref()
                        .map(|r| (r.index.id.clone(), r.fetch.clone()))
                });
            (selected, s.presets.online.offline())
        };
        let mut guard = self.online.borrow_mut();
        let Some(ctl) = guard.as_mut() else { return };
        ctl.dwell.stop();
        let Some((id, fetch)) = selected else { return };
        match fetch {
            Fetch::Cached => {
                drop(guard);
                self.online_read_cached(&id);
            }
            // Offline is known: the person retries from the banner, nothing is asked meanwhile.
            Fetch::Idle if !offline => {
                let weak = self.me.clone();
                ctl.dwell.start(TimerMode::SingleShot, DWELL, move || {
                    if let Some(app) = weak.upgrade() {
                        app.online_download(&id, None);
                    }
                });
            }
            _ => {}
        }
    }

    /// The file is in the cache: reads it (checked again) so the entry has its preset. `false` when it is not good.
    fn online_read_cached(&self, id: &PresetId) -> bool {
        let Some(remote) = self.state.borrow().presets.online.remote(id).cloned() else {
            return false;
        };
        let preset = self
            .online
            .borrow()
            .as_ref()
            .and_then(|c| c.env.cached(&remote.index));
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            match &preset {
                Some(p) => {
                    online.loaded.insert(id.clone(), p.clone());
                }
                None => {
                    // A file that no longer passes is not a download.
                    online.stored.remove(&remote.index.sha256);
                }
            }
            online.rebuild();
        }
        self.sync_presets_ui();
        preset.is_some()
    }

    /// Starts the download of `id` unless it is here or coming. `intent` runs when the file arrives.
    pub(crate) fn online_download(&self, id: &PresetId, intent: Option<Intent>) {
        let Some(remote) = self.state.borrow().presets.online.remote(id).cloned() else {
            return;
        };
        if matches!(remote.fetch, Fetch::Ready | Fetch::Downloading(_)) {
            if let Some(intent) = intent {
                self.state.borrow_mut().presets.online.intent = Some((id.clone(), intent));
            }
            return;
        }
        if remote.fetch == Fetch::Cached && self.online_read_cached(id) {
            if let Some(intent) = intent {
                self.run_intent(id, intent);
            }
            return;
        }
        let Some((env, round, cancel)) = self
            .online
            .borrow()
            .as_ref()
            .map(|c| (c.env.clone(), c.round, c.cancel.clone()))
        else {
            return;
        };
        let commit = {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.fetch.insert(id.clone(), Fetch::Downloading(0));
            online.intent = intent.map(|i| (id.clone(), i));
            online.rebuild();
            online
                .index
                .as_ref()
                .map(|i| i.commit.clone())
                .unwrap_or_default()
        };
        // No guard is held while the job starts: one that answers on the spot may reach back in.
        env.download(round, remote.index.clone(), commit, cancel);
        self.sync_presets_ui();
    }

    /// Add or Try of the selected row when its file is not here yet: starts the download and says so. `true` means
    /// the caller stops: the button runs again when the file has arrived.
    pub(crate) fn online_gate(&self, intent: Intent) -> bool {
        let selected = {
            let s = self.state.borrow();
            s.presets
                .selected
                .as_deref()
                .and_then(|k| s.presets.entry(k))
                .filter(|e| e.is_remote_only())
                .and_then(|e| e.online.clone())
        };
        let Some(remote) = selected else {
            return false;
        };
        if remote.index.needs_newer_app()
            || matches!(remote.fetch, Fetch::Failed(Failure::Newer(_)))
        {
            self.show_error("This preset needs a newer led-setter. Update the app to use it.");
            return true;
        }
        let id = remote.index.id.clone();
        if remote.fetch == Fetch::Cached && self.online_read_cached(&id) {
            return false;
        }
        // No network is known: the button is off, and so is the Enter that reaches it.
        if self.state.borrow().presets.online.offline()
            && !matches!(remote.fetch, Fetch::Downloading(_))
        {
            return true;
        }
        // A failure is tried again by the same button.
        if matches!(remote.fetch, Fetch::Failed(_)) {
            self.state.borrow_mut().presets.online.fetch.remove(&id);
            self.state.borrow_mut().presets.online.rebuild();
        }
        self.online_download(&id, Some(intent));
        true
    }

    fn run_intent(&self, id: &PresetId, intent: Intent) {
        let still_selected = {
            let s = self.state.borrow();
            s.presets.selected.as_deref() == Some(format!("online/{id}").as_str())
        };
        if !still_selected {
            return;
        }
        match intent {
            Intent::Add => self.add_selected(),
            Intent::Try => self.try_selected(),
        }
    }

    /// A worker's report.
    pub fn online_msg(&self, msg: Msg) {
        let current = self.online.borrow().as_ref().map(|c| c.round);
        match msg {
            Msg::Index { round, outcome } if Some(round) == current => self.index_arrived(outcome),
            Msg::Progress { round, id, pct } if Some(round) == current => {
                self.progress_arrived(&id, pct)
            }
            Msg::Downloaded {
                round,
                id,
                sha,
                result,
            } if Some(round) == current => self.download_arrived(&id, &sha, *result),
            _ => {}
        }
    }

    fn index_arrived(&self, outcome: IndexOutcome) {
        let env = self.online.borrow().as_ref().map(|c| c.env.clone());
        let stored = env.as_ref().map(|e| e.stored()).unwrap_or_default();
        // A new list may name other files: the ones in the cache are read again, so the gallery keeps listing them.
        let loaded = match (&outcome, &env) {
            (IndexOutcome::Fresh { index, .. }, Some(env)) => cached_presets(env, index, &stored),
            _ => HashMap::new(),
        };
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.refreshing = false;
            match outcome {
                IndexOutcome::Fresh { index, at } => {
                    online.index = Some(*index);
                    online.at = at;
                    online.status = Status::Fine;
                    online.stored = stored;
                    online.loaded = loaded;
                    online
                        .fetch
                        .retain(|_, f| matches!(f, Fetch::Downloading(_)));
                }
                IndexOutcome::Offline => online.status = Status::Offline,
                IndexOutcome::Unreadable => online.status = Status::Unreadable,
                IndexOutcome::Missing => {
                    // The job deleted the list and its files: nothing of them is shown or remembered.
                    online.index = None;
                    online.at = 0;
                    online.status = Status::Missing;
                    online.stored = stored;
                    online.loaded.clear();
                    online.fetch.clear();
                }
            }
            online.rebuild();
        }
        self.sync_presets_ui();
        self.online_selection_changed();
    }

    fn progress_arrived(&self, id: &PresetId, pct: u8) {
        let key = {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            if !matches!(online.fetch.get(id), Some(Fetch::Downloading(_))) {
                return;
            }
            online.fetch.insert(id.clone(), Fetch::Downloading(pct));
            let Some(entry) = online
                .entries
                .iter_mut()
                .find(|e| e.online.as_ref().is_some_and(|r| &r.index.id == id))
            else {
                return;
            };
            if let Some(r) = entry.online.as_mut() {
                r.fetch = Fetch::Downloading(pct);
            }
            entry.key.clone()
        };
        // Only the row's bar moves: the rest of the view is not drawn again for every percent.
        sync_row(&self.preset_models, &key, i32::from(pct));
    }

    /// `sha` is the file the job was started for. A refresh in between may list another one under the same id: the
    /// answer is for a file nobody asked for, so the row goes back to not downloaded and may be asked again.
    fn download_arrived(&self, id: &PresetId, sha: &str, result: Result<Preset, Failure>) {
        let stale = {
            let s = self.state.borrow();
            s.presets
                .online
                .remote(id)
                .is_none_or(|r| r.index.sha256 != sha)
        };
        if stale {
            {
                let mut s = self.state.borrow_mut();
                let online = &mut s.presets.online;
                online.intent.take_if(|t| &t.0 == id);
                online.fetch.remove(id);
                online.rebuild();
            }
            self.sync_presets_ui();
            return self.online_selection_changed();
        }
        let intent = {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            let intent = online.intent.take_if(|t| &t.0 == id).map(|(_, i)| i);
            match &result {
                Ok(preset) => {
                    online.fetch.remove(id);
                    online.loaded.insert(id.clone(), preset.clone());
                    online.stored.insert(sha.to_owned());
                }
                Err(failure) => {
                    online
                        .fetch
                        .insert(id.clone(), Fetch::Failed(failure.clone()));
                    if *failure == Failure::Offline && online.index.is_some() {
                        online.status = Status::Offline;
                    }
                }
            }
            online.rebuild();
            intent
        };
        self.sync_presets_ui();
        match (result, intent) {
            (Ok(_), Some(intent)) => self.run_intent(id, intent),
            (Err(failure), Some(_)) => self.show_error(&failure.text()),
            _ => {}
        }
    }

    /// For tests: the state words of the Online rows, `name: state` in order.
    #[doc(hidden)]
    pub fn online_states(&self) -> Vec<String> {
        self.state
            .borrow()
            .presets
            .online
            .entries
            .iter()
            .filter_map(|e| {
                let r = e.online.as_ref()?;
                Some(format!("{}: {:?}", e.title, r.fetch))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_are_said_in_the_largest_unit() {
        assert_eq!(age_text(5), "just now");
        assert_eq!(age_text(60), "1 min ago");
        assert_eq!(age_text(59 * 60 + 59), "59 min ago");
        assert_eq!(age_text(3600), "1 h ago");
        assert_eq!(age_text(86_400), "1 day ago");
        assert_eq!(age_text(2 * 86_400 + 5), "2 days ago");
    }

    fn state(listed: bool, status: Status, at: u64) -> OnlineState {
        OnlineState {
            index: listed
                .then(|| Index::new("2026-12-20T10:12:00Z".into(), "0".repeat(40), vec![])),
            at,
            status,
            ..OnlineState::default()
        }
    }

    #[test]
    fn a_list_that_was_never_fetched_and_no_network_says_so_and_offers_retry() {
        let v = view(&state(false, Status::Offline, 0), Some(1_000));
        assert_eq!(v.note, "Online presets need a connection");
        assert!(v.retry && v.banner_subject.is_empty() && v.age.is_empty());
    }

    #[test]
    fn a_cached_list_without_network_shows_how_old_it_is() {
        let now = 3 * 86_400;
        let v = view(&state(true, Status::Offline, now - 2 * 86_400), Some(now));
        assert_eq!(v.banner_subject, "Can't reach GitHub.");
        assert_eq!(
            v.banner_message,
            "Online presets are the list from 2 days ago. Downloaded ones still work."
        );
        assert_eq!(v.age, "Online list updated 2 days ago");
        assert!(v.note.is_empty() && !v.retry);
    }

    #[test]
    fn a_list_that_cannot_be_read_keeps_the_last_good_one_and_says_so() {
        let v = view(&state(true, Status::Unreadable, 900), Some(1_000));
        assert_eq!(v.banner_subject, "The online list could not be read.");
        assert_eq!(v.banner_message, "Showing the last good one.");
    }

    #[test]
    fn no_list_on_the_server_is_a_quiet_note_not_a_banner() {
        let v = view(&state(false, Status::Missing, 0), Some(1_000));
        assert_eq!(v.note, "No online presets yet.");
        assert!(v.banner_subject.is_empty() && !v.retry);
    }

    #[test]
    fn the_header_says_when_it_updates_and_nothing_without_the_online_env() {
        let mut s = state(true, Status::Fine, 700);
        assert_eq!(view(&s, Some(1_000)).age, "Online list updated 5 min ago");
        s.refreshing = true;
        assert_eq!(view(&s, Some(1_000)).age, "Updating the online list…");
        assert!(view(&s, None).age.is_empty());
    }
}
