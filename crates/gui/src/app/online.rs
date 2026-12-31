//! The presets other people shared (`docs/PRESETS.md` 3): nothing is asked of the network before the person said yes,
//! once; then the cached list at once, a refresh when it is missing or an hour old as the Presets page opens, a
//! download once a preset is open for a moment or used, and how all that stands. What is fetched and checked is in
//! `crate::online`; here is when it starts, what it changes on screen, and what stops it. Leaving the presets cancels
//! what is running.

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
    preset_index::{Index, IndexEntry},
};
use slint::{Timer, TimerMode};

use super::App;
use crate::{
    Screen,
    online::{
        Env, Failure, IndexOutcome, Msg,
        answer::{self, Answer},
        entries::entries,
    },
    presets::{self, Entry, Fetch},
};

/// A preset that stays open this long is downloaded; stepping through the list does not download every one.
const DWELL: Duration = Duration::from_millis(300);
/// A cached list younger than this is not fetched again when the Presets page opens.
const FRESH_SECS: u64 = 60 * 60;

/// What a download was started for: the button the person pressed, run when the file is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Intent {
    Use,
    Save,
    ChooseKeys,
}

/// How the last refresh of the list went.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Status {
    #[default]
    Fine,
    Offline,
    Unreadable,
    Missing,
    /// The person stopped it.
    Stopped,
}

/// The list, without a copy of it for every screen that reads it.
struct Listed {
    commit: String,
    presets: Vec<Arc<IndexEntry>>,
}

impl From<Index> for Listed {
    fn from(index: Index) -> Self {
        Self {
            commit: index.commit,
            presets: index.presets.into_iter().map(Arc::new).collect(),
        }
    }
}

#[derive(Default)]
pub(crate) struct OnlineState {
    list: Option<Listed>,
    /// When `list` was fetched, in unix seconds; 0 when unknown.
    at: u64,
    status: Status,
    refreshing: bool,
    /// Without a yes nothing is fetched.
    answer: Answer,
    /// The hashes of the files in the cache.
    stored: HashSet<String>,
    fetch: HashMap<PresetId, Fetch>,
    loaded: HashMap<PresetId, Arc<Preset>>,
    /// The cached files a worker is reading.
    loading: HashSet<PresetId>,
    /// The built-ins' ids: they are not listed twice.
    hide: HashSet<PresetId>,
    /// The entries of the shared presets, rebuilt from the above. Read them through [`OnlineState::listed`].
    entries: Vec<Entry>,
    intent: Option<(PresetId, Intent)>,
}

impl OnlineState {
    pub(crate) fn new(hide: Vec<PresetId>, answer: Answer) -> Self {
        Self {
            hide: hide.into_iter().collect(),
            answer,
            ..Self::default()
        }
    }

    pub(crate) fn wanted(&self) -> bool {
        self.answer == Answer::Yes
    }

    /// The shared presets, for whatever reads them: none without a yes, also when some are in the cache.
    pub(crate) fn listed(&self) -> &[Entry] {
        if self.wanted() { &self.entries } else { &[] }
    }

    /// What is not downloaded cannot be had now: the last refresh or download found no network, or Lampkey may not go
    /// online.
    pub(crate) fn offline(&self) -> bool {
        !self.wanted() || self.status == Status::Offline
    }

    /// A button was pressed that runs when the file of `id` is here.
    pub(crate) fn awaited(&self, id: &PresetId) -> bool {
        self.intent.as_ref().is_some_and(|(of, _)| of == id)
    }

    /// How the list stands. `now` is `None` in a build without it.
    pub(crate) fn standing(&self, now: Option<u64>) -> Standing {
        let now = match (now, self.answer) {
            (None, _) => return Standing::Declined,
            (_, Answer::NotAsked) => return Standing::Ask,
            (_, Answer::No) => return Standing::Declined,
            (Some(now), Answer::Yes) => now,
        };
        let age = || age_text(now.saturating_sub(self.at));
        match (&self.list, self.status) {
            (None, _) if self.refreshing => Standing::Waiting,
            (Some(_), Status::Offline) => Standing::Old {
                offline: true,
                age: age(),
            },
            (Some(_), Status::Unreadable) => Standing::Old {
                offline: false,
                age: age(),
            },
            (Some(_), _) => Standing::List,
            (None, Status::Offline) => Standing::Offline,
            (None, Status::Unreadable) => Standing::Unreadable,
            (None, Status::Missing) => Standing::Missing,
            (None, Status::Fine | Status::Stopped) => Standing::Stopped,
        }
    }

    fn rebuild(&mut self) {
        self.entries = match &self.list {
            Some(list) => entries(
                &list.presets,
                &self.hide,
                &self.stored,
                &self.fetch,
                &self.loaded,
            ),
            None => Vec::new(),
        };
    }

    /// The list has `entry` as it is: what a file was checked against is still what is said of it.
    fn lists(&self, entry: &IndexEntry) -> bool {
        let mut presets = self.list.iter().flat_map(|l| &l.presets);
        presets.any(|e| **e == *entry)
    }

    fn remote(&self, id: &PresetId) -> Option<&presets::Remote> {
        self.listed()
            .iter()
            .filter_map(|e| e.online.as_ref())
            .find(|r| &r.index.id == id)
    }
}

/// The worker side: the environment and what stops it.
pub(crate) struct Ctl {
    /// Shared so a job can start with no borrow of the controller held: it may answer on the spot.
    env: Rc<Env>,
    /// Bumped when what runs is stopped: an answer of an older number is ignored.
    round: u64,
    cancel: Arc<AtomicBool>,
    dwell: Timer,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Lampkey was not asked to go online yet.
    Ask,
    /// It may not, or cannot in this build.
    Declined,
    /// The first list is on its way.
    Waiting,
    List,
    /// The last good list: GitHub cannot be reached, or what it sent cannot be read.
    Old {
        offline: bool,
        age: String,
    },
    // No list, because:
    Offline,
    Unreadable,
    Missing,
    Stopped,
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

impl App {
    /// The environment of the online presets; without one there are none. The cached list is read (no network), so
    /// Presets can list the shared ones before the screen was ever opened.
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

    /// The cached list, its time and which files are in the cache, read without the network. Nothing changes when
    /// there is no cached list. No preset file is read here: [`App::online_load`] does that when one is needed.
    fn online_load_cached(&self) {
        let Some(env) = self.online.borrow().as_ref().map(|c| c.env.clone()) else {
            return;
        };
        let Some((index, at)) = env.cached_index() else {
            return;
        };
        let stored = env.stored();
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.list = Some(index.into());
            online.at = at;
            online.stored = stored;
            online.rebuild();
        }
    }

    /// Reads the cached files of the shared presets `needed` picks, on a worker: each is listed from the index
    /// meanwhile. None without a yes.
    pub(crate) fn online_load(&self, needed: impl Fn(&PresetId) -> bool) {
        let Some(env) = self.online.borrow().as_ref().map(|c| c.env.clone()) else {
            return;
        };
        let missing: Vec<IndexEntry> = {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            let listed = online.listed().iter().filter_map(|e| e.online.as_ref());
            let missing: Vec<_> = listed
                .filter(|r| r.fetch == Fetch::Cached && !r.index.needs_newer_app())
                .filter(|r| !online.loading.contains(&r.index.id) && needed(&r.index.id))
                .map(|r| IndexEntry::clone(&r.index))
                .collect();
            online.loading.extend(missing.iter().map(|e| e.id.clone()));
            missing
        };
        if !missing.is_empty() {
            env.load_cached(missing);
        }
    }

    fn cached_arrived(&self, presets: Vec<(IndexEntry, Option<Preset>)>) {
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            for (entry, preset) in presets {
                online.loading.remove(&entry.id);
                // The list may have changed since: then this was not checked against what it says now.
                if !online.lists(&entry) {
                    continue;
                }
                match preset {
                    Some(preset) => {
                        online.loaded.insert(entry.id, Arc::new(preset));
                    }
                    // A file that no longer passes is not a download.
                    None => {
                        online.stored.remove(&entry.sha256);
                    }
                }
            }
            online.rebuild();
        }
        self.sync_presets_ui();
        self.sync_offers();
        self.share_known_changed();
    }

    /// The presets opened: what is in the cache is looked at again.
    pub(crate) fn online_opened(&self) {
        let Some(env) = self.online.borrow().as_ref().map(|c| c.env.clone()) else {
            return;
        };
        if self.state.borrow().presets.online.list.is_none() {
            self.online_load_cached();
        }
        let mut s = self.state.borrow_mut();
        let online = &mut s.presets.online;
        online.stored = env.stored();
        online.rebuild();
    }

    /// The Presets page opened: a refresh starts when the list is missing or old.
    pub(crate) fn online_visit(&self) {
        let Some(now) = self.online_now() else { return };
        let due = {
            let s = self.state.borrow();
            let online = &s.presets.online;
            online.list.is_none() || online.at > now || now - online.at >= FRESH_SECS
        };
        if due {
            self.online_refresh();
        }
    }

    /// "Show them", "No thanks" and the switch in Settings: the answer holds from now on, also in the next run.
    pub(crate) fn answer_online(&self, yes: bool) {
        self.state.borrow_mut().presets.online.answer = if yes { Answer::Yes } else { Answer::No };
        let kept = match self.host.data_dir() {
            Some(dir) => answer::write(&dir, yes),
            None => Ok(()),
        };
        if let Err(lost) = kept {
            log::warn!(
                "cannot remember the answer about shared presets: {}",
                lost.error
            );
            self.show_error(if lost.old_yes {
                "Couldn't save your no. Next time, turn Shared presets off again in Settings."
            } else {
                "Couldn't remember this. Lampkey will ask you again next time."
            });
        }
        if !yes {
            self.online_left();
        } else if self.state.borrow().screen == Screen::Presets {
            self.online_visit();
        }
        self.sync_presets_ui();
        self.settings_changed();
    }

    /// "Stop", while the first list is on its way.
    pub(crate) fn online_stop(&self) {
        self.online_left();
        self.state.borrow_mut().presets.online.status = Status::Stopped;
        self.sync_presets_ui();
    }

    /// Try again and F5: fetches the list now. Nothing without a yes.
    pub(crate) fn online_refresh(&self) {
        let job = self
            .online
            .borrow()
            .as_ref()
            .map(|c| (c.env.clone(), c.round, c.cancel.clone()));
        {
            let mut s = self.state.borrow_mut();
            if s.presets.online.refreshing || !s.presets.online.wanted() {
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

    /// The window left the presets, or Stop: what runs stops, and what was coming down is not downloaded any more.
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

    /// Another preset is open, or the list changed: an online one that is not here starts its dwell, a cached one is
    /// read.
    pub(crate) fn online_selection_changed(&self) {
        let (selected, offline) = {
            let s = self.state.borrow();
            let open = matches!(s.screen, Screen::Preset | Screen::Match);
            let selected = s
                .presets
                .selected
                .as_deref()
                .filter(|_| open)
                .and_then(|k| s.presets.entry(k))
                .and_then(|e| {
                    e.online
                        .as_ref()
                        // This Lampkey could not use the file.
                        .filter(|r| !r.index.needs_newer_app())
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
            // Offline is known, or there is no yes: nothing is asked meanwhile.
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
                    online.loaded.insert(id.clone(), Arc::new(p.clone()));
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
        // None without a yes, also not one whose file is in the cache: a damaged file there is fetched again.
        let Some(remote) = self.state.borrow().presets.online.remote(id).cloned() else {
            return;
        };
        if matches!(remote.fetch, Fetch::Ready | Fetch::Downloading(_)) {
            if let Some(intent) = intent {
                self.state.borrow_mut().presets.online.intent = Some((id.clone(), intent));
                self.sync_presets_ui();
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
            // Once more, right before the worker that goes online.
            if !online.wanted() {
                return;
            }
            online.fetch.insert(id.clone(), Fetch::Downloading(0));
            online.intent = intent.map(|i| (id.clone(), i));
            online.rebuild();
            online
                .list
                .as_ref()
                .map(|l| l.commit.clone())
                .unwrap_or_default()
        };
        // No guard is held while the job starts: one that answers on the spot may reach back in.
        env.download(round, IndexEntry::clone(&remote.index), commit, cancel);
        self.sync_presets_ui();
    }

    /// A button of the preset when its file is not here yet: starts the download and says so. `true` means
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
            self.show_error("This preset needs a newer Lampkey. Update the app to use it.");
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

    /// "Try again" on the page of a preset: its download once more, also after the network was gone.
    pub(crate) fn online_again(&self) {
        let id = {
            let mut s = self.state.borrow_mut();
            let p = &mut s.presets;
            let entry = p.selected.as_deref().and_then(|k| p.entry(k));
            let Some(id) = entry.and_then(|e| Some(e.online.as_ref()?.index.id.clone())) else {
                return;
            };
            p.online.fetch.remove(&id);
            p.online.rebuild();
            id
        };
        self.online_download(&id, None);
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
            Intent::Use => self.use_selected(),
            Intent::Save => self.save_selected(),
            Intent::ChooseKeys => self.choose_keys(),
        }
    }

    /// A worker's report.
    pub fn online_msg(&self, msg: Msg) {
        let current = self.online.borrow().as_ref().map(|c| c.round);
        match msg {
            // Not of a round: what is in the cache holds also after what ran was stopped.
            Msg::Cached(presets) => self.cached_arrived(presets),
            Msg::Index { round, outcome } if Some(round) == current => self.index_arrived(outcome),
            Msg::Progress { round, id, pct } if Some(round) == current => {
                self.progress_arrived(&id, pct)
            }
            Msg::Downloaded {
                round,
                entry,
                result,
            } if Some(round) == current => self.download_arrived(&entry, *result),
            _ => {}
        }
    }

    fn index_arrived(&self, outcome: IndexOutcome) {
        let env = self.online.borrow().as_ref().map(|c| c.env.clone());
        let stored = env.as_ref().map(|e| e.stored()).unwrap_or_default();
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.refreshing = false;
            match outcome {
                IndexOutcome::Fresh { index, at } => {
                    // What is in memory was checked against its entry of the old list: where the new one says
                    // anything else, the file is checked anew.
                    let old = online.list.replace((*index).into());
                    let old = old.iter().flat_map(|l| &l.presets);
                    let changed = old.filter(|e| !online.lists(e));
                    let changed: Vec<PresetId> = changed.map(|e| e.id.clone()).collect();
                    for id in changed {
                        online.loaded.remove(&id);
                    }
                    online.loading.clear();
                    online.at = at;
                    online.status = Status::Fine;
                    online.stored = stored;
                    online
                        .fetch
                        .retain(|_, f| matches!(f, Fetch::Downloading(_)));
                }
                IndexOutcome::Offline => online.status = Status::Offline,
                IndexOutcome::Unreadable => online.status = Status::Unreadable,
                IndexOutcome::Missing => {
                    // The job deleted the list and its files: nothing of them is shown or remembered.
                    online.list = None;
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
        // Only its line changes: the rest of the page is not built again for every percent.
        self.download_moved(&key, pct);
    }

    /// `entry` is what the job was started for. A refresh in between may say something else under the same id: the
    /// answer is for what nobody asks for now, so the row goes back to not downloaded and may be asked again.
    fn download_arrived(&self, entry: &IndexEntry, result: Result<Preset, Failure>) {
        let id = &entry.id;
        let stale = {
            let s = self.state.borrow();
            s.presets
                .online
                .remote(id)
                .is_none_or(|r| *r.index != *entry)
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
                    online.loaded.insert(id.clone(), Arc::new(preset.clone()));
                    online.stored.insert(entry.sha256.clone());
                }
                Err(failure) => {
                    online
                        .fetch
                        .insert(id.clone(), Fetch::Failed(failure.clone()));
                    if *failure == Failure::Offline && online.list.is_some() {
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

    /// For tests: the state words of the shared presets, `name: state` in order.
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
            list: listed
                .then(|| Index::new("2026-12-20T10:12:00Z".into(), "0".repeat(40), vec![]).into()),
            at,
            status,
            answer: Answer::Yes,
            ..OnlineState::default()
        }
    }

    #[test]
    fn nothing_is_listed_or_fetched_without_a_yes_also_not_a_kept_list() {
        let mut s = state(true, Status::Fine, 900);
        for (answer, standing) in [
            (Answer::NotAsked, Standing::Ask),
            (Answer::No, Standing::Declined),
        ] {
            s.answer = answer;
            assert_eq!(s.standing(Some(1_000)), standing);
            assert!(s.offline() && s.listed().is_empty());
        }
        s.answer = Answer::Yes;
        assert_eq!(s.standing(Some(1_000)), Standing::List);
        assert_eq!(s.standing(None), Standing::Declined, "a build without it");
    }

    #[test]
    fn the_last_good_list_stays_and_tells_its_age() {
        let now = 3 * 86_400;
        let old = |status| state(true, status, now - 2 * 86_400).standing(Some(now));
        let age = || "2 days ago".to_owned();
        let kept = |offline| Standing::Old {
            offline,
            age: age(),
        };
        assert_eq!(old(Status::Offline), kept(true));
        assert_eq!(old(Status::Unreadable), kept(false));
    }

    #[test]
    fn without_a_list_it_says_why() {
        let of = |status| state(false, status, 0).standing(Some(1_000));
        assert_eq!(of(Status::Offline), Standing::Offline);
        assert_eq!(of(Status::Unreadable), Standing::Unreadable);
        assert_eq!(of(Status::Missing), Standing::Missing);
        assert_eq!(of(Status::Stopped), Standing::Stopped);
    }

    #[test]
    fn a_refresh_is_only_seen_when_there_is_no_list_yet() {
        let mut s = state(false, Status::Fine, 0);
        s.refreshing = true;
        assert_eq!(s.standing(Some(1_000)), Standing::Waiting);
        s.list = state(true, Status::Fine, 0).list;
        assert_eq!(s.standing(Some(1_000)), Standing::List);
    }
}
