//! The online presets (`docs/PRESETS.md` 3 and 4.6): nothing is asked of the network before "Show online presets" is
//! pressed; then the cached list at once, a refresh when it is missing or an hour old, a download once a preset is
//! open for a moment or used, and how all that stands. What is fetched and checked is in `crate::online`; here is
//! when it starts, what it changes on screen, and what stops it. Leaving the presets cancels what is running.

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

use super::App;
use crate::{
    Screen,
    online::{Env, Failure, IndexOutcome, Msg, entries::entries},
    presets::{self, Entry, Fetch},
};

/// A preset that stays open this long is downloaded; stepping through the list does not download every one.
const DWELL: Duration = Duration::from_millis(300);
/// A cached list younger than this is not fetched again when Online is chosen.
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
}

#[derive(Default)]
pub(crate) struct OnlineState {
    index: Option<Index>,
    /// When `index` was fetched, in unix seconds; 0 when unknown.
    at: u64,
    status: Status,
    refreshing: bool,
    /// "Show online presets" was pressed. Without it nothing is fetched; it is asked again in every run.
    asked: bool,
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

    /// What is not downloaded cannot be had now: the last refresh or download found no network, or led-setter was not
    /// asked to go online.
    pub(crate) fn offline(&self) -> bool {
        !self.asked || self.status == Status::Offline
    }

    /// A button was pressed that runs when the file of `id` is here.
    pub(crate) fn awaited(&self, id: &PresetId) -> bool {
        self.intent.as_ref().is_some_and(|(of, _)| of == id)
    }

    /// What the page shows while Online is chosen.
    pub(crate) fn standing(&self, now: Option<u64>) -> Standing {
        let coming = || Band {
            text: "Getting the online list".into(),
            action: "Stop",
            alert: false,
        };
        let Some(now) = now.filter(|_| self.asked) else {
            return Standing::Ask;
        };
        let trouble = |text: String| {
            Standing::List(Some(Band {
                text,
                action: "Try again",
                alert: true,
            }))
        };
        let age = age_text(now.saturating_sub(self.at));
        match (&self.index, self.status) {
            (Some(_), _) if self.refreshing => Standing::List(Some(coming())),
            (None, _) if self.refreshing => Standing::Waiting(coming()),
            (Some(_), Status::Offline) => trouble(format!(
                "Can't reach GitHub. These are the presets from your last visit, {age}."
            )),
            (Some(_), Status::Unreadable) => trouble(format!(
                "The online list can't be read. These are the presets from your last visit, {age}."
            )),
            (Some(_), _) => Standing::List(None),
            (None, Status::Offline) => Standing::Offline,
            (None, Status::Unreadable) => Standing::Unreadable,
            (None, Status::Missing) => Standing::Missing,
            (None, Status::Fine) => Standing::Ask,
        }
    }

    /// There is a list and this app has all of it built in.
    pub(crate) fn lists_built_in(&self) -> bool {
        self.entries.is_empty() && self.index.as_ref().is_some_and(|i| !i.presets.is_empty())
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

/// The worker side: the environment and what stops it.
pub(crate) struct Ctl {
    /// Shared so a job can start with no borrow of the controller held: it may answer on the spot.
    env: Rc<Env>,
    /// Bumped when what runs is stopped: an answer of an older number is ignored.
    round: u64,
    cancel: Arc<AtomicBool>,
    dwell: Timer,
}

/// A sentence over the cards.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Band {
    pub text: String,
    pub action: &'static str,
    /// It is trouble, not news.
    pub alert: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// led-setter was not asked to go online yet.
    Ask,
    /// The first list is on its way.
    Waiting(Band),
    /// There is a list, and maybe something to say about it.
    List(Option<Band>),
    // No list, because:
    Offline,
    Unreadable,
    Missing,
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
    /// The environment of the online presets; without one there are none. What is in the cache is read (no network),
    /// so Presets can list the downloaded ones before the screen was ever opened.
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
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.index = Some(index);
            online.at = at;
            online.stored = stored;
            online.rebuild();
        }
        self.online_load_presets();
    }

    /// The presets of the files in the cache are read on a worker: each entry is listed meanwhile from the index.
    fn online_load_presets(&self) {
        let Some(env) = self.online.borrow().as_ref().map(|c| c.env.clone()) else {
            return;
        };
        let missing: Vec<_> = {
            let s = self.state.borrow();
            let online = &s.presets.online;
            let wanted = online.index.iter().flat_map(|i| &i.presets);
            wanted
                .filter(|e| online.stored.contains(&e.sha256) && !online.loaded.contains_key(&e.id))
                .cloned()
                .collect()
        };
        if !missing.is_empty() {
            env.load_cached(missing);
        }
    }

    fn cached_arrived(&self, presets: Vec<(PresetId, String, Preset)>) {
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            for (id, sha, preset) in presets {
                // The list may name another file by now.
                if online.remote(&id).is_some_and(|r| r.index.sha256 == sha) {
                    online.loaded.insert(id, preset);
                }
            }
            online.rebuild();
        }
        self.sync_presets_ui();
        self.sync_offers();
    }

    /// The presets opened: what is in the cache is looked at again, and the list is refreshed when Online is chosen.
    pub(crate) fn online_opened(&self) {
        let Some(env) = self.online.borrow().as_ref().map(|c| c.env.clone()) else {
            return;
        };
        if self.state.borrow().presets.online.index.is_none() {
            self.online_load_cached();
        }
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.stored = env.stored();
            online.rebuild();
        }
        if self.state.borrow().presets.page.source == presets::Source::Online {
            self.online_visit();
        }
    }

    /// Online is chosen: a refresh starts when the list is missing or old.
    pub(crate) fn online_visit(&self) {
        let Some(now) = self.online_now() else { return };
        let due = {
            let s = self.state.borrow();
            let online = &s.presets.online;
            online.index.is_none() || online.at > now || now - online.at >= FRESH_SECS
        };
        if due {
            self.online_refresh();
        }
    }

    /// "Show online presets", or "Try again" on a page without a list.
    pub(crate) fn go_online(&self) {
        self.state.borrow_mut().presets.online.asked = true;
        self.online_visit();
        self.sync_presets_ui();
    }

    /// The band's button: Stop while something is on its way, else Try again.
    pub(crate) fn online_band_clicked(&self) {
        if !self.state.borrow().presets.online.refreshing {
            return self.online_refresh();
        }
        self.online_left();
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            // Stopped before there was a list: back to the question.
            online.asked = online.index.is_some();
        }
        self.sync_presets_ui();
    }

    /// Try again and F5: fetches the list now. Nothing before led-setter was asked to go online.
    pub(crate) fn online_refresh(&self) {
        let job = self
            .online
            .borrow()
            .as_ref()
            .map(|c| (c.env.clone(), c.round, c.cancel.clone()));
        {
            let mut s = self.state.borrow_mut();
            if s.presets.online.refreshing || !s.presets.online.asked {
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
            // Offline is known, or it was never asked to go online: nothing is asked meanwhile.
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
        if !self.state.borrow().presets.online.asked && remote.fetch != Fetch::Cached {
            return;
        }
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

    /// "Try again" on the page of a preset: its download once more, also after the network was gone.
    pub(crate) fn online_again(&self) {
        let id = {
            let mut s = self.state.borrow_mut();
            let p = &mut s.presets;
            let entry = p.selected.as_deref().and_then(|k| p.entry(k));
            let Some(id) = entry.and_then(|e| Some(e.online.as_ref()?.index.id.clone())) else {
                return;
            };
            // Pressing it asks to go online, like "Show online presets".
            p.online.asked = true;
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
        {
            let mut s = self.state.borrow_mut();
            let online = &mut s.presets.online;
            online.refreshing = false;
            match outcome {
                IndexOutcome::Fresh { index, at } => {
                    // A new list may name other files: those are read again, the others stay as they are.
                    let old = online.index.take();
                    online.loaded.retain(|id, _| {
                        let hash = |i: &Index| {
                            let found = i.presets.iter().find(|e| &e.id == id);
                            found.map(|e| e.sha256.clone())
                        };
                        old.as_ref().and_then(hash) == hash(&index)
                    });
                    online.index = Some(*index);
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
        self.online_load_presets();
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
            asked: true,
            ..OnlineState::default()
        }
    }

    #[test]
    fn nothing_shows_before_it_is_asked_to_go_online_also_not_a_kept_list() {
        let mut s = state(true, Status::Fine, 900);
        s.asked = false;
        assert_eq!(s.standing(Some(1_000)), Standing::Ask);
        assert!(s.offline());
        s.asked = true;
        assert_eq!(s.standing(Some(1_000)), Standing::List(None));
        assert_eq!(s.standing(None), Standing::Ask, "a build without it");
    }

    #[test]
    fn a_kept_list_without_network_shows_how_old_it_is() {
        let now = 3 * 86_400;
        let Standing::List(Some(band)) =
            state(true, Status::Offline, now - 2 * 86_400).standing(Some(now))
        else {
            panic!("a list with a band");
        };
        assert_eq!(
            band.text,
            "Can't reach GitHub. These are the presets from your last visit, 2 days ago."
        );
        assert!(band.alert && band.action == "Try again");
    }

    #[test]
    fn a_list_that_cannot_be_read_keeps_the_last_good_one_and_says_so() {
        let Standing::List(Some(band)) = state(true, Status::Unreadable, 900).standing(Some(1_000))
        else {
            panic!("a list with a band");
        };
        assert!(band.text.starts_with("The online list can't be read."));
    }

    #[test]
    fn without_a_list_it_says_why() {
        let of = |status| state(false, status, 0).standing(Some(1_000));
        assert_eq!(of(Status::Offline), Standing::Offline);
        assert_eq!(of(Status::Unreadable), Standing::Unreadable);
        assert_eq!(of(Status::Missing), Standing::Missing);
    }

    #[test]
    fn a_list_on_its_way_can_be_stopped() {
        let mut s = state(false, Status::Fine, 0);
        s.refreshing = true;
        let Standing::Waiting(band) = s.standing(Some(1_000)) else {
            panic!("the first list is on its way");
        };
        assert!(band.action == "Stop" && !band.alert);
        s.index = state(true, Status::Fine, 0).index;
        assert_eq!(s.standing(Some(1_000)), Standing::List(Some(band)));
    }
}
