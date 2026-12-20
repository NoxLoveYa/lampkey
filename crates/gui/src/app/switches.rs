//! Switch colour correction on the UI thread (`docs/SWITCHES.md` §6): the picker popover, the user's own switches,
//! import, and the dialog that gives some keys another switch. The rules (lists, files, settings) are in
//! `crate::switches`; this file puts them on screen and sends `Request::SetSwitch`. The preview and every colour the
//! GUI draws stay uncorrected: only the keyboard gets the correction, in the daemon.

use std::{collections::BTreeSet, path::PathBuf, rc::Rc, time::SystemTime};

use led_core::{
    DeviceId, KeyId, Layout, Rgb,
    device::DeviceEntry,
    ipc::Request,
    switch_index::Index,
    switches::{Status, SwitchSetting},
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App, Tag,
    calibrate::{Cal, Models as CalModels},
    lighting, sync_model,
};
use crate::{
    KeyCap, OverrideRow, PickKind, PickRow as SlintRow, SwitchBadge, SwitchLine, Switches,
    geometry::{self, Dir},
    selection::Selection,
    switches::{
        assign,
        line::{self, Line},
        lists::{self, Lists, RowKind, step_highlight},
        online::{Fetched, Fetcher, SwitchSetup, cache_is_stale, load_cache},
        yours::{Signature, Store},
    },
};

/// Colours that tell the switches of the per-key dialog apart on the keyboard drawing (not LED colours). None is
/// the blue of a selected key.
const PALETTE: [Rgb; 5] = [
    Rgb::new(220, 160, 60),
    Rgb::new(110, 190, 120),
    Rgb::new(200, 120, 180),
    Rgb::new(150, 130, 220),
    Rgb::new(200, 110, 90),
];

/// Row heights of the picker, in logical pixels.
const HEADER_H: f32 = 34.0;
const ITEM_H: f32 = 52.0;
const NOTE_H: f32 = 36.0;

/// What a pick in the picker is for.
#[derive(Debug, Clone)]
enum Target {
    /// The whole board of this device.
    Board(DeviceId),
    /// The keys selected in the dialog.
    Keys,
}

struct Picker {
    target: Target,
    shown: Vec<lists::PickRow>,
    highlight: Option<usize>,
    /// What the footer says instead of the list's age (an import that failed or worked), and whether it is a warning.
    notice: Option<(String, bool)>,
}

/// The per-key dialog: a copy of the setting that Apply sends.
struct Dialog {
    device: DeviceId,
    layout: Layout,
    draft: SwitchSetting,
    selection: Selection,
    cursor: Option<KeyId>,
    pointer: (f32, f32),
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
    caps: Rc<VecModel<KeyCap>>,
    overrides: Rc<VecModel<OverrideRow>>,
    picker: Option<Picker>,
    dialog: Option<Dialog>,
    /// The device whose layout the dialog waits for.
    waiting: Option<DeviceId>,
    /// The calibration dialog (`calibrate.rs`) and the device whose layout it waits for.
    pub(super) cal: Option<Cal>,
    pub(super) cal_waiting: Option<DeviceId>,
    pub(super) cal_models: CalModels,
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

fn slint_line(l: Line) -> SwitchLine {
    SwitchLine {
        shown: l.shown,
        name: l.name.into(),
        badge: badge(l.status),
        yours: l.yours,
        gains: l.gains.into(),
        note: l.note.into(),
        note_warn: l.note_warn,
        keys_link: l.keys_link.into(),
        can_calibrate: l.can_calibrate,
        calibrate_primary: l.calibrate_primary,
    }
}

/// The picker rows with their place in the scroll area, and the height of all of them.
fn slint_rows(rows: &[lists::PickRow]) -> (Vec<SlintRow>, f32) {
    let mut y = 4.0;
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
    (out, y + 4.0)
}

/// The id the picker marks as in use for the selected keys of the dialog: the switch they share, the board's when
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
            caps: Rc::new(VecModel::default()),
            overrides: Rc::new(VecModel::default()),
            picker: None,
            dialog: None,
            waiting: None,
            cal: None,
            cal_waiting: None,
            cal_models: CalModels::default(),
        };
        let sw = window.global::<Switches>();
        sw.set_available(true);
        ctl.cal_models.attach(&sw);
        self.wire_calibration(&sw);
        sw.set_rows(ModelRc::from(ctl.rows.clone()));
        sw.set_keys(ModelRc::from(ctl.caps.clone()));
        sw.set_overrides(ModelRc::from(ctl.overrides.clone()));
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
        on!(on_open_picker, |a, id| a
            .open_switch_picker(&DeviceId(id.to_string())));
        on!(on_close_picker, |a| a.close_switch_picker());
        on!(on_query_edited, |a, _text| a.switch_query_edited());
        on!(on_pick, |a, id| a.switch_picked(&id));
        on!(on_move_highlight, |a, dir| a.switch_highlight_moved(dir));
        on!(on_pick_highlighted, |a| a.switch_pick_highlighted());
        on!(on_import_switch, |a| a.switch_import());
        on!(on_open_keys, |a, id| a
            .open_switch_keys(&DeviceId(id.to_string())));
        on!(on_keys_down, |a, x, y, shift, ctrl| a
            .keys_down((x, y), shift || ctrl));
        on!(on_keys_move, |a, x, y, pressed| a
            .keys_move((x, y), pressed));
        on!(on_keys_up, |a, x, y| a.keys_up((x, y)));
        on!(on_keys_arrow, |a, dir| a.keys_arrow(dir));
        on!(on_keys_activate, |a| a.keys_activate());
        on!(on_choose_for_selected, |a| a.choose_for_selected());
        on!(on_use_boards_switch, |a| a.use_boards_switch());
        on!(on_remove_override, |a, id| a.remove_override(&id));
        on!(on_keys_apply, |a| a.keys_apply());
        on!(on_keys_cancel, |a| a.keys_cancel());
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

    /// The switch line of each keyboard of `devices`, in order.
    pub(crate) fn switch_lines(&self, devices: &[DeviceEntry]) -> Vec<SwitchLine> {
        let guard = self.switches.borrow();
        let none = Lists::default();
        let lists = guard.as_ref().map_or(&none, |c| &c.lists);
        devices
            .iter()
            .map(|d| slint_line(line::line(d, lists)))
            .collect()
    }

    // ---- the picker ----

    pub(crate) fn open_switch_picker(&self, device: &DeviceId) {
        let Some(entry) = self.entry(device) else {
            return;
        };
        self.show_picker(
            Target::Board(device.clone()),
            format!("Switches of {}", entry.name),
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

    fn show_picker(&self, target: Target, title: String) {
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
                .dialog
                .as_ref()
                .map(|d| keys_current(&d.draft, d.selection.keys()))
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
                .unwrap_or_else(|| (lists.age_text(), false));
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
            Target::Board(device) => self.set_board_switch(&device, entry.as_ref()),
            Target::Keys => {
                self.with_ctl(|c| {
                    if let Some(d) = c.dialog.as_mut() {
                        assign::assign(&mut d.draft, d.selection.keys(), entry.as_ref());
                    }
                });
                self.refresh_dialog();
            }
        }
    }

    pub(super) fn set_board_switch(&self, device: &DeviceId, pick: Option<&lists::Entry>) {
        let Some(entry) = self.entry(device) else {
            return;
        };
        let setting = assign::with_base(entry.switch.as_deref(), pick);
        if setting.as_ref() == entry.switch.as_deref() {
            return;
        }
        self.send(
            Request::SetSwitch {
                device: device.clone(),
                switch: setting,
            },
            Tag::SetSwitch(device.clone()),
        );
        if let Some(e) = pick.filter(|e| e.status == Status::Unmeasured) {
            self.show_snack(&format!(
                "{} has no measured correction yet: colours are sent as they are until you calibrate it.",
                e.name
            ));
        }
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
                self.show_snack(&format!("Added {} to Yours", entry.name));
            }
            Some(Err(e)) => {
                self.with_ctl(|c| {
                    if let Some(p) = c.picker.as_mut() {
                        p.notice = Some(("Couldn't import that file".into(), true));
                    }
                });
                self.sync_switch_rows(Highlight::Clear);
                self.show_snack(&format!("Couldn't import the switch: {e}"));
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

    /// The daemon refused `SetSwitch`. An older background app doesn't know the request: say that plainly.
    pub(crate) fn switch_refused(&self, message: &str) {
        let text = if message.contains("not supported yet") {
            "Switch colour correction isn't available in this version of the background app yet."
                .to_owned()
        } else {
            format!("Couldn't change the switch correction: {message}")
        };
        self.show_error(&text);
    }

    // ---- the per-key dialog ----

    /// Asks for the layout in use, then opens the dialog on it.
    pub(crate) fn open_switch_keys(&self, device: &DeviceId) {
        let asked = self.with_ctl(|c| c.waiting = Some(device.clone()));
        if asked.is_none() {
            return;
        }
        self.send(
            Request::GetLayout {
                device: device.clone(),
                layout_id: None,
            },
            Tag::SwitchLayout(device.clone()),
        );
    }

    pub(crate) fn switch_layout_arrived(&self, device: &DeviceId, layout: Layout) {
        let wanted = self
            .with_ctl(|c| c.waiting.take_if(|w| w == device))
            .flatten();
        let (Some(_), Some(entry)) = (wanted, self.entry(device)) else {
            return;
        };
        // The dialog is about the switch under each physical key: the space bar is one key, stored as `Space`.
        let layout = geometry::whole_keys(&layout);
        let [w, h] = layout.size;
        let draft = assign::draft_of(entry.switch.as_deref());
        self.with_ctl(|c| {
            c.dialog = Some(Dialog {
                device: device.clone(),
                layout,
                draft,
                selection: Selection::default(),
                cursor: None,
                pointer: (0.0, 0.0),
            });
        });
        self.with_switches(|s| {
            s.set_keys_title(format!("Switches of {}", entry.name).into());
            s.set_keys_w(w);
            s.set_keys_h(h);
            s.set_keys_open(true);
        });
        self.refresh_dialog();
    }

    /// Redraws the dialog from its draft, selection and cursor.
    fn refresh_dialog(&self) {
        let built = {
            let guard = self.switches.borrow();
            let Some(d) = guard.as_ref().and_then(|c| c.dialog.as_ref()) else {
                return;
            };
            let groups = assign::groups(&d.draft);
            let colour = |id: &str| {
                let at = groups.iter().position(|g| g.id == id).unwrap_or(0);
                PALETTE[at % PALETTE.len()]
            };
            let mut caps = lighting::caps(&d.layout, |i| {
                d.draft
                    .keys
                    .get(&d.layout.keys[i].id)
                    .map_or(lighting::CHECK_CAP, |ks| colour(&ks.id))
            });
            for (cap, key) in caps.iter_mut().zip(&d.layout.keys) {
                cap.selected = d.selection.contains(key.id);
                cap.focused = d.cursor == Some(key.id);
            }
            let overrides: Vec<OverrideRow> = groups
                .iter()
                .map(|g| OverrideRow {
                    id: g.id.as_str().into(),
                    name: g.name.as_str().into(),
                    count: count_text(g.keys.len()).into(),
                    swatch: lighting::to_color(colour(&g.id)),
                })
                .collect();
            let board = if d.draft.id == assign::NONE_ID {
                "No correction"
            } else {
                d.draft.name.as_str()
            };
            let hint = format!(
                "Select the keys, then choose the switch they have. The other keys use {board}."
            );
            let corners = d.selection.box_corners(d.pointer);
            (
                caps,
                overrides,
                hint,
                d.selection.keys().len(),
                d.selection.is_boxing(),
                corners,
            )
        };
        let (caps, overrides, hint, count, boxing, corners) = built;
        let models = self
            .with_ctl(|c| (c.caps.clone(), c.overrides.clone()))
            .expect("the dialog exists only while the switch screens are on");
        sync_model(&models.0, caps);
        sync_model(&models.1, overrides);
        self.with_switches(|s| {
            s.set_keys_hint(hint.into());
            s.set_selected_count(count as i32);
            s.set_boxing(boxing);
            if let Some((x1, y1, x2, y2)) = corners {
                s.set_box_x1(x1);
                s.set_box_y1(y1);
                s.set_box_x2(x2);
                s.set_box_y2(y2);
            }
        });
    }

    /// Runs `f` on the dialog; redraws it when `f` says something changed.
    fn on_dialog(&self, f: impl FnOnce(&mut Dialog) -> bool) {
        if self.with_ctl(|c| c.dialog.as_mut().map(f)).flatten() == Some(true) {
            self.refresh_dialog();
        }
    }

    pub(crate) fn keys_down(&self, at: (f32, f32), additive: bool) {
        self.on_dialog(|d| {
            d.pointer = at;
            d.selection.press(at, additive);
            false
        });
    }

    pub(crate) fn keys_move(&self, at: (f32, f32), pressed: bool) {
        self.on_dialog(|d| {
            d.pointer = at;
            pressed && d.selection.drag_to(&d.layout, at) || d.selection.is_boxing()
        });
    }

    pub(crate) fn keys_up(&self, at: (f32, f32)) {
        self.on_dialog(|d| {
            d.pointer = at;
            d.selection.release(&d.layout);
            true
        });
    }

    pub(crate) fn keys_arrow(&self, dir: i32) {
        let dir = match dir {
            0 => Dir::Up,
            1 => Dir::Down,
            2 => Dir::Left,
            _ => Dir::Right,
        };
        self.on_dialog(|d| match geometry::neighbor(&d.layout, d.cursor, dir) {
            Some(key) => {
                d.cursor = Some(key);
                true
            }
            None => false,
        });
    }

    /// Space or Enter on the cursor key picks or drops it.
    pub(crate) fn keys_activate(&self) {
        self.on_dialog(|d| match d.cursor {
            Some(key) => {
                d.selection.toggle(key);
                true
            }
            None => false,
        });
    }

    /// "Choose a switch…": the picker, for the selected keys.
    pub(crate) fn choose_for_selected(&self) {
        let count = self
            .with_ctl(|c| c.dialog.as_ref().map(|d| d.selection.keys().len()))
            .flatten()
            .unwrap_or(0);
        if count > 0 {
            self.show_picker(Target::Keys, format!("Switch for {}", count_text(count)));
        }
    }

    pub(crate) fn use_boards_switch(&self) {
        self.on_dialog(|d| {
            assign::clear(&mut d.draft, d.selection.keys());
            true
        });
    }

    pub(crate) fn remove_override(&self, id: &str) {
        self.on_dialog(|d| {
            d.draft.keys.retain(|_, ks| ks.id != id);
            true
        });
    }

    /// Apply: one `SetSwitch` with the whole setting.
    pub(crate) fn keys_apply(&self) {
        let dialog = self.with_ctl(|c| c.dialog.take()).flatten();
        self.close_keys_dialog();
        let Some(d) = dialog else {
            return;
        };
        let Some(entry) = self.entry(&d.device) else {
            return;
        };
        let setting = assign::simplify(d.draft);
        if setting.as_ref() == entry.switch.as_deref() {
            return;
        }
        self.send(
            Request::SetSwitch {
                device: d.device.clone(),
                switch: setting,
            },
            Tag::SetSwitch(d.device),
        );
    }

    pub(crate) fn keys_cancel(&self) {
        self.with_ctl(|c| c.dialog = None);
        self.close_keys_dialog();
    }

    fn close_keys_dialog(&self) {
        self.close_switch_picker();
        self.with_switches(|s| s.set_keys_open(false));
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
