//! Switch colour correction on the UI thread (`docs/SWITCHES.md` §6): the list of switches, the user's own ones and
//! import. Single keys with other switches are in `switches/keys.rs`. The rules (lists, files, settings) are in
//! `crate::switches`; this file puts them on screen and sends `Request::SetSwitch`. The preview and every colour the
//! GUI draws stay uncorrected: only the keyboard gets the correction, in the daemon.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    rc::Rc,
    time::SystemTime,
};

use led_core::{
    DeviceId, KeyId,
    device::DeviceEntry,
    ipc::{Request, Response},
    switch_index::Index,
    switches::{Status, SwitchSetting},
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App, Tag,
    calibrate::{Cal, Models as CalModels},
    sync_model,
};
use crate::{
    PickKind, PickRow as SlintRow, SwitchBadge, Switches,
    switches::{
        assign,
        line::{self, Line},
        lists::{self, Lists, RowKind, step_highlight},
        online::{Fetched, Fetcher, SwitchSetup, cache_is_stale, load_cache},
        yours::{Signature, Store},
    },
};
use keys::Keys;

pub(super) mod keys;

/// Row heights of the list, in logical pixels.
const HEADER_H: f32 = 32.0;
const ITEM_H: f32 = 40.0;
const NOTE_H: f32 = 30.0;

/// What a pick in the picker is for.
#[derive(Debug, Clone)]
enum Target {
    /// The whole board of this device.
    Board(DeviceId),
    /// The keys chosen on the page "Keys with other switches".
    Keys,
}

struct Picker {
    target: Target,
    shown: Vec<lists::PickRow>,
    highlight: Option<usize>,
    /// What the footer says instead of the list's age (an import that failed or worked), and whether it is a warning.
    notice: Option<(String, bool)>,
}

pub(crate) struct SwitchCtl {
    pub(super) store: Store,
    pub(super) lists: Lists,
    /// The folder of Yours as `lists.yours` was made from it.
    yours_seen: Signature,
    /// The list in `lists`, kept to judge a download against.
    index: Index,
    cache: PathBuf,
    fetcher: Option<Fetcher>,
    /// The online list is asked for once per run, the first time the picker opens.
    fetch_started: bool,
    rows: Rc<VecModel<SlintRow>>,
    picker: Option<Picker>,
    /// The page of the single keys, and the device whose layout it waits for.
    keys: Option<Keys>,
    pub(super) keys_waiting: Option<DeviceId>,
    /// The calibration (`calibrate.rs`) and the device whose layout it waits for.
    pub(super) cal: Option<Cal>,
    pub(super) cal_waiting: Option<DeviceId>,
    pub(super) cal_models: CalModels,
    /// How many `SetSwitch` of each board have no reply yet.
    unanswered: BTreeMap<DeviceId, u32>,
}

impl SwitchCtl {
    /// Lists the folder of Yours again when a file came, went or changed since the last listing; every file is read
    /// and parsed by a listing, and the picker asks each time it opens.
    pub(super) fn refresh_yours(&mut self) {
        let seen = self.store.signature();
        if seen == self.yours_seen {
            return;
        }
        let listing = self.store.list();
        self.lists.yours = listing.entries;
        self.lists.broken = listing.broken;
        self.yours_seen = seen;
    }
}

fn badge(status: Option<Status>) -> SwitchBadge {
    match status {
        None => SwitchBadge::None,
        Some(Status::Unmeasured) => SwitchBadge::Unmeasured,
        Some(Status::Unverified) => SwitchBadge::Unverified,
        Some(Status::Verified) => SwitchBadge::Verified,
    }
}

/// The picker rows with their place in the scroll area, and the height of all of them.
fn slint_rows(rows: &[lists::PickRow]) -> (Vec<SlintRow>, f32) {
    let mut y = 0.0;
    let out = rows
        .iter()
        .map(|r| {
            let (kind, h) = match r.kind {
                RowKind::Header => (PickKind::Header, HEADER_H),
                RowKind::None => (PickKind::None, ITEM_H),
                RowKind::Item => (PickKind::Item, ITEM_H),
                RowKind::Note => (PickKind::Note, NOTE_H),
            };
            let row = SlintRow {
                kind,
                id: r.id.as_str().into(),
                title: r.title.as_str().into(),
                detail: r.detail.as_str().into(),
                badge: badge(r.status),
                current: r.current,
                y,
                h,
            };
            y += h;
            row
        })
        .collect();
    (out, y)
}

/// The id the picker marks as in use for the chosen keys: the switch they share, the board's when
/// none has another one, nothing when they differ.
fn keys_current(draft: &SwitchSetting, keys: &BTreeSet<KeyId>) -> String {
    let mut ids = keys.iter().map(|k| {
        draft
            .keys
            .get(k)
            .map_or(draft.id.as_str(), |ks| ks.id.as_str())
    });
    match ids.next() {
        Some(first) if ids.all(|id| id == first) => first.to_owned(),
        _ => "?".to_owned(),
    }
}

fn count_text(n: usize) -> String {
    if n == 1 {
        "1 key".into()
    } else {
        format!("{n} keys")
    }
}

impl App {
    /// Turns the switch screens on. `yours` is the folder of the user's own switch files
    /// (`Paths::switches_dir()`).
    pub fn enable_switches(&self, setup: SwitchSetup) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let store = Store::new(setup.yours);
        // A cached online list newer than the one in the app is the list in use from the first frame on.
        let cached = load_cache(&setup.cache, &setup.builtin);
        let mut lists = Lists::new(&setup.builtin);
        if let Some(index) = &cached {
            lists.use_index(index, true);
        }
        let yours_seen = store.signature();
        let listing = store.list();
        lists.yours = listing.entries;
        lists.broken = listing.broken;
        let ctl = SwitchCtl {
            store,
            lists,
            yours_seen,
            index: cached.unwrap_or(setup.builtin),
            cache: setup.cache,
            fetcher: setup.online,
            fetch_started: false,
            rows: Rc::new(VecModel::default()),
            picker: None,
            keys: None,
            keys_waiting: None,
            cal: None,
            cal_waiting: None,
            cal_models: CalModels::default(),
            unanswered: BTreeMap::new(),
        };
        let sw = window.global::<Switches>();
        ctl.cal_models.attach(&sw);
        self.wire_calibration(&sw);
        sw.set_rows(ModelRc::from(ctl.rows.clone()));
        let weak = self.me.clone();
        macro_rules! on {
            ($register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = weak.clone();
                sw.$register(move |$($arg),*| {
                    if let Some($a) = weak.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_close_picker, |a| a.close_switch_picker());
        on!(on_query_edited, |a, _text| a.switch_query_edited());
        on!(on_pick, |a, id| a.switch_picked(&id));
        on!(on_move_highlight, |a, dir| a.switch_highlight_moved(dir));
        on!(on_pick_highlighted, |a| a.switch_pick_highlighted());
        on!(on_import_switch, |a| a.switch_import());
        on!(on_some_differ, |a| a.some_keys_differ());
        *self.switches.borrow_mut() = Some(ctl);
        self.sync_device_rows();
    }

    pub(super) fn with_ctl<R>(&self, f: impl FnOnce(&mut SwitchCtl) -> R) -> Option<R> {
        self.switches.borrow_mut().as_mut().map(f)
    }

    pub(super) fn with_switches<R>(&self, f: impl FnOnce(&Switches<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        let sw = window.global::<Switches>();
        Some(f(&sw))
    }

    /// What the setup says about the switches of `entry`; `None` while the switch screens are off.
    pub(super) fn switch_line(&self, entry: &DeviceEntry) -> Option<Line> {
        self.with_ctl(|c| line::line(entry, &c.lists))
    }

    // ---- the picker ----

    pub(crate) fn open_switch_picker(&self, device: &DeviceId) {
        let Some(entry) = self.entry(device) else {
            return;
        };
        self.show_picker(
            Target::Board(device.clone()),
            "Which switches are inside?".into(),
            entry.layout.is_some(),
        );
    }

    /// Starts the one fetch of the online list of this run (not when the cache is fresh). The worker answers through
    /// [`App::switch_list_fetched`].
    fn start_list_fetch(&self) {
        let job = self.with_ctl(|c| {
            if c.fetch_started || c.fetcher.is_none() {
                return None;
            }
            c.fetch_started = true;
            cache_is_stale(&c.cache, SystemTime::now()).then(|| (c.index.clone(), c.cache.clone()))
        });
        // Outside the borrow: a fetcher that works on the spot answers into `switch_list_fetched`.
        if let Some(Some((index, cache))) = job
            && let Some(fetcher) = self.with_ctl(|c| c.fetcher.take()).flatten()
        {
            fetcher.start(index, cache);
            self.with_ctl(|c| c.fetcher = Some(fetcher));
        }
    }

    /// What the worker brought (UI thread).
    pub fn switch_list_fetched(&self, fetched: Fetched) {
        self.with_ctl(|c| match fetched {
            Fetched::Newer(index) => {
                c.lists.use_index(&index, true);
                c.index = index;
            }
            Fetched::NotNewer | Fetched::Missing => {}
            Fetched::Failed(why) => {
                log::info!("online switch list unavailable: {why}");
                c.lists.unavailable = !c.lists.online;
            }
        });
        self.sync_switch_rows(Highlight::Same);
        self.sync_device_rows();
    }

    fn show_picker(&self, target: Target, title: String, keys_can_differ: bool) {
        self.start_list_fetch();
        let opened = self.with_ctl(|c| {
            c.refresh_yours();
            c.picker = Some(Picker {
                target,
                shown: Vec::new(),
                highlight: None,
                notice: None,
            });
        });
        if opened.is_none() {
            return;
        }
        self.with_switches(|s| {
            s.set_query(SharedString::new());
            s.set_picker_title(title.into());
            s.set_keys_can_differ(keys_can_differ);
        });
        self.sync_switch_rows(Highlight::Current);
        self.with_switches(|s| s.set_picker_open(true));
    }

    pub(crate) fn close_switch_picker(&self) {
        self.with_switches(|s| s.set_picker_open(false));
        self.with_ctl(|c| c.picker = None);
    }

    /// The id the picker marks as in use.
    fn picker_current(&self) -> String {
        let guard = self.switches.borrow();
        let Some(ctl) = guard.as_ref() else {
            return String::new();
        };
        match ctl.picker.as_ref().map(|p| &p.target) {
            Some(Target::Board(device)) => self
                .entry(device)
                .and_then(|e| e.switch.as_ref().map(|s| s.id.clone()))
                .unwrap_or_default(),
            Some(Target::Keys) => ctl
                .keys
                .as_ref()
                .map(|k| keys_current(&k.draft, k.selection.keys()))
                .unwrap_or_default(),
            None => String::new(),
        }
    }

    /// Rebuilds the rows for the query in the search field.
    fn sync_switch_rows(&self, highlight: Highlight) {
        let current = self.picker_current();
        let Some(query) = self.with_switches(|s| s.get_query().to_string()) else {
            return;
        };
        let built = {
            let mut guard = self.switches.borrow_mut();
            let Some(SwitchCtl {
                lists,
                picker: Some(picker),
                rows,
                ..
            }) = guard.as_mut()
            else {
                return;
            };
            let shown = lists.rows(&query, &current);
            let held = picker
                .highlight
                .and_then(|i| picker.shown.get(i))
                .map(|r| r.id.clone());
            let in_use = || shown.iter().position(|r| r.current && r.selectable());
            picker.highlight = match highlight {
                Highlight::Current => in_use(),
                Highlight::Same => held
                    .and_then(|id| shown.iter().position(|r| r.id == id && r.selectable()))
                    .or_else(in_use),
                Highlight::First if !query.trim().is_empty() => step_highlight(&shown, None, 1),
                Highlight::First | Highlight::Clear => None,
            };
            let (out, list_h) = slint_rows(&shown);
            picker.shown = shown;
            let (text, warn) = picker
                .notice
                .clone()
                .unwrap_or_else(|| (lists.age_text(), lists.unavailable));
            (rows.clone(), out, list_h, picker.highlight, text, warn)
        };
        let (model, rows, list_h, highlight, footer, warn) = built;
        sync_model(&model, rows);
        self.with_switches(|s| {
            s.set_list_h(list_h);
            s.set_highlight(highlight.map_or(-1, |i| i as i32));
            s.set_footer(footer.into());
            s.set_footer_warn(warn);
        });
    }

    pub(crate) fn switch_query_edited(&self) {
        self.with_ctl(|c| {
            if let Some(p) = c.picker.as_mut() {
                p.notice = None;
            }
        });
        self.sync_switch_rows(Highlight::First);
    }

    pub(crate) fn switch_highlight_moved(&self, dir: i32) {
        let hi = {
            let mut guard = self.switches.borrow_mut();
            let Some(p) = guard.as_mut().and_then(|c| c.picker.as_mut()) else {
                return;
            };
            p.highlight = step_highlight(&p.shown, p.highlight, dir);
            p.highlight
        };
        self.with_switches(|s| s.set_highlight(hi.map_or(-1, |i| i as i32)));
    }

    pub(crate) fn switch_pick_highlighted(&self) {
        let id = {
            let guard = self.switches.borrow();
            let Some(p) = guard.as_ref().and_then(|c| c.picker.as_ref()) else {
                return;
            };
            p.highlight
                .and_then(|i| p.shown.get(i))
                .filter(|r| r.selectable())
                .map(|r| r.id.clone())
        };
        if let Some(id) = id {
            self.switch_picked(&id);
        }
    }

    /// A row was picked; `""` is "No correction".
    pub(crate) fn switch_picked(&self, id: &str) {
        let picked = self.with_ctl(|c| {
            let target = c.picker.as_ref()?.target.clone();
            let entry = if id.is_empty() {
                None
            } else {
                Some(c.lists.find(id)?.clone())
            };
            Some((target, entry))
        });
        let Some(Some((target, entry))) = picked else {
            return;
        };
        self.close_switch_picker();
        match target {
            Target::Board(device) => {
                let measured = entry
                    .as_ref()
                    .is_none_or(|e| e.status != Status::Unmeasured);
                // An unmeasured switch has its own message.
                if self.set_board_switch(&device, entry.as_ref(), None) && measured {
                    self.toast(&match &entry {
                        Some(e) => format!("Corrected for {}", e.name),
                        None => assign::NONE_NAME.to_owned(),
                    });
                }
            }
            Target::Keys => self.keys_switch_picked(entry.as_ref()),
        }
    }

    /// Says whether the setting of the board changed. `out` are the keys left out of the correction; without it they
    /// stay as they are.
    pub(super) fn set_board_switch(
        &self,
        device: &DeviceId,
        pick: Option<&lists::Entry>,
        out: Option<&BTreeSet<KeyId>>,
    ) -> bool {
        let Some(entry) = self.entry(device) else {
            return false;
        };
        let mut setting = assign::with_base(entry.switch.as_deref(), pick);
        if let (Some(setting), Some(out)) = (setting.as_mut(), out) {
            assign::leave_out(setting, out);
        }
        if setting.as_ref() == entry.switch.as_deref() {
            return false;
        }
        self.send_switch(device.clone(), setting);
        if let Some(e) = pick.filter(|e| e.status == Status::Unmeasured) {
            self.toast(&format!(
                "{} has no measured correction yet: colours are sent as they are until you calibrate it.",
                e.name
            ));
        }
        true
    }

    pub(super) fn send_switch(&self, device: DeviceId, switch: Option<SwitchSetting>) {
        // It offers to go back to a setting from before this one.
        self.drop_switch_undo(&device);
        self.with_ctl(|c| *c.unanswered.entry(device.clone()).or_default() += 1);
        self.send(
            Request::SetSwitch {
                device: device.clone(),
                switch,
            },
            Tag::SetSwitch(device),
        );
    }

    /// Copies a switch file into Yours and lists it.
    pub(crate) fn switch_import(&self) {
        let Some(path) = self.host.pick_open() else {
            return;
        };
        let result = self.with_ctl(|c| {
            let imported = c.store.import(&path);
            c.refresh_yours();
            imported
        });
        match result {
            Some(Ok(entry)) => {
                self.with_ctl(|c| {
                    if let Some(p) = c.picker.as_mut() {
                        p.notice = None;
                    }
                });
                self.sync_switch_rows(Highlight::Clear);
                self.highlight_row_of(&entry.id);
                self.sync_device_rows();
                self.toast(&format!("Added {} to Yours", entry.name));
            }
            Some(Err(e)) => {
                self.with_ctl(|c| {
                    if let Some(p) = c.picker.as_mut() {
                        p.notice = Some(("Couldn't import that file".into(), true));
                    }
                });
                self.sync_switch_rows(Highlight::Clear);
                self.toast(&format!("Couldn't import the switch: {e}"));
            }
            None => {}
        }
    }

    fn highlight_row_of(&self, id: &str) {
        let hi = self.with_ctl(|c| {
            let p = c.picker.as_mut()?;
            p.highlight = p.shown.iter().position(|r| r.id == id);
            p.highlight
        });
        if let Some(Some(i)) = hi {
            self.with_switches(|s| s.set_highlight(i as i32));
        }
    }

    /// The daemon's answer to one `SetSwitch`. Answers come in the order of the requests, so this one is about the
    /// newest change of the board (the one an "Undo" is for) only when no other is still on its way.
    pub(super) fn switch_replied(&self, device: &DeviceId, response: Response) {
        let newest = self
            .with_ctl(|c| {
                let left = c.unanswered.get_mut(device)?;
                *left = left.saturating_sub(1);
                Some(*left == 0)
            })
            .flatten()
            .unwrap_or(true);
        match response {
            Response::Ok => {}
            Response::Applied(message) => {
                log::warn!("switch of {device} changed, but {message}");
                self.show_error(&format!("The switch correction changed, but {message}"));
            }
            Response::Error(message) => {
                log::warn!("daemon refused the switch of {device}: {message}");
                if newest {
                    self.drop_switch_undo(device);
                    self.keys_refused();
                }
                self.switch_refused(&message);
            }
            other => log::warn!("unexpected reply to SetSwitch of {device}: {other:?}"),
        }
    }

    /// The daemon refused `SetSwitch`. An older background app doesn't know the request: say that plainly.
    fn switch_refused(&self, message: &str) {
        let text = if message.contains("not supported yet") {
            "Switch colour correction isn't available in this version of the background app yet."
                .to_owned()
        } else {
            format!("Couldn't change the switch correction: {message}")
        };
        self.show_error(&text);
    }
}

/// Where the picker's highlight goes when its rows are rebuilt.
#[derive(Clone, Copy)]
enum Highlight {
    /// On the switch in use.
    Current,
    /// On the first match of a search.
    First,
    /// On the row that has it now (a list that arrives while the picker is open must not move the user's place);
    /// the switch in use when that row is gone.
    Same,
    /// Nowhere.
    Clear,
}
