//! The key mapping window (`docs/PRESETS.md` §5): fits a preset that paints keys the keyboard lacks.
//!
//! `state` holds the plan and the user's edits without Slint. This file turns it into what `ui/mapping.slint`
//! shows (two boards, a list of chips, the footer) and answers the window's callbacks.
//!
//! Entry: [`App::open_mapping`] with a [`MapRequest`]. `on_done` gets `Some(Fitted)` on Apply (the caller runs
//! `Fitted::apply` or `apply_map`) and `None` on Cancel.

mod state;

use std::rc::Rc;

use led_core::{KeyId, Layer, Layout, Rgb, preset::Preset};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, VecModel};

use state::{Counts, Fit, Region, Status};
pub use state::{Fitted, Target};

use super::{
    App,
    lighting::{caps, to_color},
    sync_model,
};
use crate::{
    KeyCap, MapChip, MapChipState, MapLabel, MapMark, MapMarkKind, MapStat, Mapping,
    geometry::{self, Dir},
    thumbs,
};

/// What the window needs to open.
pub struct MapRequest {
    /// The preset's name, for the title.
    pub name: String,
    pub layers: Vec<Layer>,
    /// The keyboard the preset was made on.
    pub source: Layout,
    /// The keyboards it can be fitted to; `current` is the one shown first. More than one shows the select.
    pub targets: Vec<Target>,
    pub current: usize,
    /// The primary button: "Add profile" or "Add layer".
    pub confirm: String,
}

impl MapRequest {
    pub fn for_preset(preset: &Preset, source: Layout, target: Target, confirm: &str) -> Self {
        Self {
            name: preset.name.clone(),
            layers: preset.layers.clone(),
            source,
            targets: vec![target],
            current: 0,
            confirm: confirm.to_string(),
        }
    }
}

type Done = Box<dyn FnOnce(Option<Fitted>)>;

/// The models the window reads; rows are rewritten in place so a focused chip keeps its focus.
#[derive(Clone, Default)]
struct Models {
    src_keys: Rc<VecModel<KeyCap>>,
    dst_keys: Rc<VecModel<KeyCap>>,
    src_marks: Rc<VecModel<MapMark>>,
    dst_marks: Rc<VecModel<MapMark>>,
    chips: Rc<VecModel<MapChip>>,
    labels: Rc<VecModel<MapLabel>>,
    stats: Rc<VecModel<MapStat>>,
    targets: Rc<VecModel<SharedString>>,
}

pub(crate) struct Session {
    fit: Fit,
    title: String,
    subtitle: String,
    confirm: String,
    on_done: Option<Done>,
    /// The keyboard cursor of each board (source, target).
    cursor: [Option<KeyId>; 2],
    /// The last result `apply_map` accepted: the target board keeps showing it while Apply is blocked.
    good: Vec<Layer>,
    /// Width of the list in px, to wrap the chips.
    list_w: f32,
    /// The region behind each label of the list, for the group buttons.
    groups: Vec<Option<Region>>,
    models: Models,
}

/// Everything the window shows, computed from the session.
struct View {
    src_keys: Vec<KeyCap>,
    dst_keys: Vec<KeyCap>,
    src_marks: Vec<MapMark>,
    dst_marks: Vec<MapMark>,
    src_status: String,
    src_warn: bool,
    hint_key: String,
    hint_rest: String,
    accept_label: &'static str,
    drop_label: &'static str,
    list_title: String,
    lists_missing: bool,
    show_fill: bool,
    can_accept_all: bool,
    can_drop_all: bool,
    chips: Vec<MapChip>,
    labels: Vec<MapLabel>,
    list_height: f32,
    stats: Vec<MapStat>,
    error: String,
    ok_note: String,
}

// The boards' plate is dark in both themes, so these are fixed colors.
const OFF_CAP: Rgb = Rgb::new(26, 29, 36);
const OFF_INK: Rgb = Rgb::new(155, 162, 174);
const EMPTY_CAP: Rgb = Rgb::new(18, 20, 25);
const EMPTY_INK: Rgb = Rgb::new(74, 81, 96);
/// How much of its color a dropped key keeps.
const DROPPED_KEEP: f32 = 0.28;

const CHIPS_X: f32 = 154.0;
const CHIP_H: f32 = 26.0;
const LINE: f32 = 32.0;
const GROUP_GAP: f32 = 8.0;
const GROUP_BUTTON_W: f32 = 84.0;
const DEFAULT_LIST_W: f32 = 980.0;

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |x: u8, y: u8| (f32::from(x) * t + f32::from(y) * (1.0 - t)).round() as u8;
    Rgb::new(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
}

fn label_of(layout: &Layout, key: KeyId) -> String {
    match layout.key(key) {
        Some(def) if !def.label.is_empty() => def.label.clone(),
        _ => key.to_string(),
    }
}

/// The color a key has in `colors` (one per key of `layout`, from `thumbs::still`).
fn color_in(layout: &Layout, colors: &[Rgb], key: KeyId) -> Rgb {
    layout
        .keys
        .iter()
        .position(|k| k.id == key)
        .and_then(|i| colors.get(i).copied())
        .unwrap_or(Rgb::BLACK)
}

/// A rough width of `text` set at `size` px: the chips wrap by it, and Slint has no flow layout.
// shortcut: an estimate, not a measurement; a font with wider glyphs needs a larger factor here.
fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.56
}

fn chip_width(label: &str, note: &str) -> f32 {
    let note_w = if note.is_empty() {
        0.0
    } else {
        6.0 + text_width(note, 11.0)
    };
    6.0 + 12.0 + 6.0 + text_width(label, 12.0) + note_w + 8.0
}

/// Lays `chips` out in lines from (`CHIPS_X`, `y`) to `right`; returns the height they take.
fn flow(chips: Vec<MapChip>, y: f32, right: f32, out: &mut Vec<MapChip>) -> f32 {
    let (mut x, mut line) = (CHIPS_X, 0.0_f32);
    for mut chip in chips {
        let w = chip_width(chip.label.as_str(), chip.note.as_str()).min(right - CHIPS_X);
        if x > CHIPS_X && x + w > right {
            x = CHIPS_X;
            line += 1.0;
        }
        (chip.x, chip.y, chip.w) = (x, y + line * LINE, w);
        x += w + 6.0;
        out.push(chip);
    }
    (line + 1.0) * LINE - (LINE - CHIP_H)
}

fn note_height(text: &str, width: f32) -> f32 {
    let lines = (text_width(text, 12.0) / width.max(1.0)).ceil().max(1.0);
    lines * 18.0 + 8.0
}

impl Session {
    fn new(request: MapRequest, on_done: Done) -> Self {
        let fit = Fit::new(
            request.layers,
            request.source,
            request.targets,
            request.current,
        );
        let models = Models::default();
        models.targets.set_vec(
            fit.targets()
                .iter()
                .map(|t| SharedString::from(t.name.as_str()))
                .collect::<Vec<_>>(),
        );
        Self {
            title: format!("Fit \u{201c}{}\u{201d} to your keyboard", request.name),
            subtitle: format!(
                "Made on {}. Effects fit any board; only painted keys need a place.",
                fit.source().name
            ),
            confirm: request.confirm,
            on_done: Some(on_done),
            cursor: [None; 2],
            good: fit.layers().to_vec(),
            list_w: DEFAULT_LIST_W,
            groups: Vec::new(),
            models,
            fit,
        }
    }

    /// The key whose chip takes the focus when the window opens: the first one not mapped.
    fn first_open(&self) -> Option<KeyId> {
        let first = self.fit.groups().into_iter().flat_map(|(_, keys)| keys);
        first
            .into_iter()
            .find(|&k| self.fit.status(k) == Status::Open)
    }

    fn chip_of(&self, key: KeyId, colors: &[Rgb]) -> MapChip {
        let (fit, target) = (&self.fit, &self.fit.target().layout);
        let status = fit.status(key);
        let (state, note, name) = match &status {
            Status::Open => (
                MapChipState::Open,
                "Not mapped".to_string(),
                "not mapped".into(),
            ),
            Status::Dropped => (MapChipState::Dropped, "Dropped".into(), "dropped".into()),
            Status::Suggested(to) | Status::Mapped(to) => {
                let names: Vec<String> = to.iter().map(|&t| label_of(target, t)).collect();
                let same = matches!(status, Status::Suggested(_));
                let (state, spot) = if same {
                    (MapChipState::Suggested, " \u{b7} same spot")
                } else {
                    (MapChipState::Mapped, "")
                };
                (
                    state,
                    format!("\u{2192} {}{spot}", names.join(", ")),
                    format!(
                        "mapped to {}{}",
                        names.join(", "),
                        spot.replace('\u{b7}', ",")
                    ),
                )
            }
        };
        let label = label_of(fit.source(), key);
        MapChip {
            key: key.to_string().into(),
            swatch: to_color(color_in(fit.source(), colors, key)),
            name: format!("{label}: {name}").into(),
            label: label.into(),
            note: note.into(),
            state,
            selected: fit.selected() == Some(key),
            x: 0.0,
            y: 0.0,
            w: 0.0,
        }
    }

    fn view(&mut self) -> View {
        let fit = &self.fit;
        let (source, target) = (fit.source(), &fit.target().layout);
        let res = fit.resolution();
        let counts = fit.counts();
        let map = fit.effective_map();
        let result = fit.result();
        if let Ok(layers) = &result {
            self.good = layers.clone();
        }
        let src_colors = thumbs::still(source, fit.layers());
        let dst_colors = thumbs::still(target, &self.good);

        // The preset's keyboard: its own colors, dropped keys dimmed, the selected key pressed.
        let mut src_keys = caps(source, |i| match src_colors[i] {
            c if c == Rgb::BLACK => OFF_CAP,
            c if fit.is_dropped(source.keys[i].id) => mix(c, OFF_CAP, DROPPED_KEEP),
            c => c,
        });
        for (i, (cap, def)) in src_keys.iter_mut().zip(&source.keys).enumerate() {
            if src_colors[i] == Rgb::BLACK {
                cap.ink = to_color(OFF_INK);
            }
            cap.down = fit.selected() == Some(def.id);
            cap.focused = self.cursor[0] == Some(def.id);
        }
        // Your keyboard: the result; a new key that gets nothing is dimmer than a plain unlit key.
        let mut dst_keys = caps(target, |i| match dst_colors[i] {
            c if c == Rgb::BLACK => OFF_CAP,
            c => c,
        });
        for (i, (cap, def)) in dst_keys.iter_mut().zip(&target.keys).enumerate() {
            if dst_colors[i] == Rgb::BLACK {
                let empty = res.new_keys.contains(&def.id) && !map.contains_key(&def.id);
                let (bg, ink) = if empty {
                    (EMPTY_CAP, EMPTY_INK)
                } else {
                    (OFF_CAP, OFF_INK)
                };
                cap.color = to_color(bg);
                cap.ink = to_color(ink);
            }
            cap.focused = self.cursor[1] == Some(def.id);
        }

        let mut src_marks = Vec::new();
        for def in &source.keys {
            if !res.missing.contains(&def.id) {
                continue;
            }
            let (kind, badge) = match fit.status(def.id) {
                Status::Open => (MapMarkKind::Open, ""),
                Status::Suggested(_) | Status::Mapped(_) => (MapMarkKind::Placed, "\u{2192}"),
                Status::Dropped => (MapMarkKind::Dropped, "\u{d7}"),
            };
            src_marks.push(mark(def.rect, kind, badge));
        }
        let dst_marks = target
            .keys
            .iter()
            .filter(|def| map.get(&def.id).is_some_and(|&s| s != def.id))
            .map(|def| mark(def.rect, MapMarkKind::Incoming, "\u{2190}"))
            .collect();

        let (hint_key, hint_rest, accept_label, drop_label) = match fit.selected() {
            Some(key) => {
                let can_drop = res.missing.contains(&key);
                let rest = if can_drop {
                    "selected. Click a key on your keyboard to give it this color, or press Delete to drop it. Esc cancels."
                } else {
                    "selected. Click a key on your keyboard to give it this color. Esc cancels."
                };
                (
                    match key {
                        KeyId::ArrowUp => "Arrow Up".to_string(),
                        KeyId::ArrowDown => "Arrow Down".to_string(),
                        KeyId::ArrowLeft => "Arrow Left".to_string(),
                        KeyId::ArrowRight => "Arrow Right".to_string(),
                        _ => label_of(source, key),
                    },
                    rest,
                    if fit.pending_suggestion(key).is_some()
                        || fit.is_dropped(key) && res.suggestions.contains_key(&key)
                    {
                        "Accept suggestion"
                    } else {
                        ""
                    },
                    match (can_drop, fit.is_dropped(key)) {
                        (false, _) => "",
                        (true, true) => "Undo drop",
                        (true, false) => "Drop",
                    },
                )
            }
            None => (
                String::new(),
                "Click a painted key on the left, then a key on the right, to copy its color there.",
                "",
                "",
            ),
        };

        let (list_title, chips, labels, groups, list_height) = self.list(&src_colors);
        let stats = stats(&counts, fit.lists_missing());
        let view = View {
            src_keys,
            dst_keys,
            src_marks,
            dst_marks,
            src_status: if fit.lists_missing() {
                format!("{} not mapped", counts.kept)
            } else {
                "none missing".to_string()
            },
            src_warn: fit.lists_missing() && counts.kept > 0,
            hint_key,
            hint_rest: hint_rest.to_string(),
            accept_label,
            drop_label,
            list_title,
            lists_missing: fit.lists_missing(),
            show_fill: !res.new_keys.is_empty(),
            can_accept_all: fit.has_pending_suggestions(),
            can_drop_all: res.missing.iter().any(|&k| fit.status(k) == Status::Open),
            chips,
            labels,
            list_height,
            stats,
            error: result.err().map(|e| e.to_string()).unwrap_or_default(),
            ok_note: if fit.lists_missing() {
                String::new()
            } else {
                format!(
                    "All {} painted keys are on your keyboard. Nothing is lost.",
                    fit.used().len()
                )
            },
        };
        self.groups = groups;
        view
    }

    /// The list under the boards: what is not on the keyboard, or what is new on it.
    fn list(
        &self,
        src_colors: &[Rgb],
    ) -> (
        String,
        Vec<MapChip>,
        Vec<MapLabel>,
        Vec<Option<Region>>,
        f32,
    ) {
        let fit = &self.fit;
        let res = fit.resolution();
        let (mut chips, mut labels, mut groups) = (Vec::new(), Vec::new(), Vec::new());
        let mut y = 8.0_f32;
        let label = |y: f32, text: String, action: &str, enabled: bool, note: &str| MapLabel {
            y,
            text: text.into(),
            action: action.into(),
            action_enabled: enabled,
            note: note.into(),
        };
        let title;
        if fit.lists_missing() {
            title = format!("Not on your keyboard \u{b7} {}", res.missing.len());
            for (region, keys) in fit.groups() {
                let dropped = fit.region_dropped(region);
                let right = self.list_w - 24.0 - GROUP_BUTTON_W - 8.0 - 12.0;
                labels.push(label(
                    y,
                    format!("{} \u{b7} {}", region.name(), keys.len()),
                    if dropped { "Undo drop" } else { "Drop" },
                    dropped || fit.region_has_open(region),
                    "",
                ));
                groups.push(Some(region));
                let chip_list = keys.iter().map(|&k| self.chip_of(k, src_colors)).collect();
                y += flow(chip_list, y, right, &mut chips) + GROUP_GAP + 2.0;
            }
        } else {
            title = if res.new_keys.is_empty() {
                "Nothing to place".to_string()
            } else {
                format!("New keys on your keyboard \u{b7} {}", res.new_keys.len())
            };
            if !res.new_keys.is_empty() {
                let target = &fit.target().layout;
                let copied: Vec<MapChip> = fit
                    .effective_map()
                    .iter()
                    .filter(|&(&t, &s)| t != s)
                    .map(|(&t, &s)| {
                        let mut chip = self.chip_of(s, src_colors);
                        let (to, from) = (label_of(target, t), label_of(fit.source(), s));
                        chip.key = t.to_string().into();
                        chip.state = MapChipState::Suggested;
                        chip.selected = false;
                        chip.name = format!("{to} takes the color of {from}").into();
                        chip.label = to.into();
                        chip.note = format!("\u{2190} {from} \u{b7} same spot").into();
                        chip
                    })
                    .collect();
                let empty = res.new_keys.len().saturating_sub(copied.len());
                if !copied.is_empty() {
                    labels.push(label(
                        y,
                        format!("Copied \u{b7} {}", copied.len()),
                        "",
                        false,
                        "",
                    ));
                    groups.push(None);
                    y += flow(copied, y, self.list_w - 36.0, &mut chips) + GROUP_GAP;
                }
                let note = "These keys show the layers below. Click a key on the left, then one on the right, to copy a color.";
                labels.push(label(
                    y,
                    format!("Left empty \u{b7} {empty}"),
                    "",
                    false,
                    note,
                ));
                groups.push(None);
                y += note_height(note, self.list_w - CHIPS_X - 24.0) + GROUP_GAP;
            }
        }
        (title, chips, labels, groups, y + 6.0)
    }
}

fn mark(rect: [f32; 4], kind: MapMarkKind, badge: &str) -> MapMark {
    MapMark {
        x: rect[0],
        y: rect[1],
        w: rect[2],
        h: rect[3],
        kind,
        badge: badge.into(),
    }
}

fn stats(counts: &Counts, lists_missing: bool) -> Vec<MapStat> {
    let stat = |n: usize, text: &str| MapStat {
        n: n.to_string().into(),
        text: text.into(),
    };
    let mut out = vec![stat(counts.same_name, "same name")];
    if lists_missing {
        out.push(stat(counts.same_spot, "same spot"));
        out.push(stat(counts.mine, "mapped by you"));
        out.push(stat(counts.dropped, "dropped"));
        out.push(stat(counts.kept, "kept, unused here"));
    }
    if counts.copied > 0 || !lists_missing {
        out.push(stat(counts.copied, "copied to new keys"));
    }
    out
}

impl App {
    /// Opens the window; a window already open is cancelled first. `on_done` runs once, after the window closes.
    pub fn open_mapping(
        &self,
        request: MapRequest,
        on_done: impl FnOnce(Option<Fitted>) + 'static,
    ) {
        let previous = self.state.borrow_mut().mapping.take();
        if let Some(done) = previous.and_then(|s| s.on_done) {
            done(None);
        }
        let session = Session::new(request, Box::new(on_done));
        let (models, first, current) = (
            session.models.clone(),
            session.first_open(),
            session.fit.current(),
        );
        self.state.borrow_mut().mapping = Some(session);
        self.with_mapping(|m| {
            m.set_src_keys(ModelRc::from(models.src_keys.clone()));
            m.set_dst_keys(ModelRc::from(models.dst_keys.clone()));
            m.set_src_marks(ModelRc::from(models.src_marks.clone()));
            m.set_dst_marks(ModelRc::from(models.dst_marks.clone()));
            m.set_chips(ModelRc::from(models.chips.clone()));
            m.set_labels(ModelRc::from(models.labels.clone()));
            m.set_stats(ModelRc::from(models.stats.clone()));
            m.set_targets(ModelRc::from(models.targets.clone()));
            m.set_target_index(current as i32);
            m.set_fill_new_keys(true);
            m.set_open(true);
        });
        self.draw_mapping();
        // The window's own focus handler runs on open; ask for ours after it.
        let weak = self.me.clone();
        Timer::single_shot(std::time::Duration::ZERO, move || {
            let Some(app) = weak.upgrade() else { return };
            let key = first.map(|k| k.to_string()).unwrap_or_default();
            app.with_mapping(|m| {
                m.set_focus_key(key.into());
                m.set_focus_tick(m.get_focus_tick() + 1);
            });
        });
    }

    fn with_mapping<R>(&self, f: impl FnOnce(&Mapping<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        let mapping = window.global::<Mapping>();
        Some(f(&mapping))
    }

    /// Runs `edit` on the open session, then redraws.
    fn edit_mapping<R>(&self, edit: impl FnOnce(&mut Session) -> R) -> Option<R> {
        let out = edit(self.state.borrow_mut().mapping.as_mut()?);
        self.draw_mapping();
        Some(out)
    }

    fn draw_mapping(&self) {
        let (view, models, title, subtitle, confirm, fill, index) = {
            let mut s = self.state.borrow_mut();
            let Some(session) = s.mapping.as_mut() else {
                return;
            };
            let view = session.view();
            (
                view,
                session.models.clone(),
                session.title.clone(),
                session.subtitle.clone(),
                session.confirm.clone(),
                session.fit.fill_new_keys(),
                session.fit.current(),
            )
        };
        let (source, target) = {
            let s = self.state.borrow();
            let fit = &s.mapping.as_ref().expect("session is open").fit;
            (fit.source().clone(), fit.target().layout.clone())
        };
        sync_model(&models.src_keys, view.src_keys);
        sync_model(&models.dst_keys, view.dst_keys);
        sync_model(&models.src_marks, view.src_marks);
        sync_model(&models.dst_marks, view.dst_marks);
        sync_model(&models.chips, view.chips);
        sync_model(&models.labels, view.labels);
        sync_model(&models.stats, view.stats);
        self.with_mapping(|m| {
            m.set_title(title.into());
            m.set_subtitle(subtitle.into());
            m.set_confirm_text(confirm.into());
            m.set_can_apply(view.error.is_empty());
            m.set_error(view.error.into());
            m.set_ok_note(view.ok_note.into());
            m.set_target_index(index as i32);
            m.set_src_title(source.name.as_str().into());
            m.set_dst_title(target.name.as_str().into());
            m.set_src_status(view.src_status.into());
            m.set_src_warn(view.src_warn);
            m.set_src_w(source.size[0]);
            m.set_src_h(source.size[1]);
            m.set_dst_w(target.size[0]);
            m.set_dst_h(target.size[1]);
            m.set_hint_key(view.hint_key.into());
            m.set_hint_rest(view.hint_rest.into());
            m.set_accept_label(view.accept_label.into());
            m.set_drop_label(view.drop_label.into());
            m.set_list_title(view.list_title.into());
            m.set_lists_missing(view.lists_missing);
            m.set_show_fill(view.show_fill);
            m.set_fill_label("Copy colors to new keys at the same spot".into());
            m.set_fill_new_keys(fill);
            m.set_can_accept_all(view.can_accept_all);
            m.set_can_drop_all(view.can_drop_all);
            m.set_list_height(view.list_height);
        });
    }

    /// Closes the window and reports the outcome; Apply is refused while the plan has an error.
    fn finish_mapping(&self, apply: bool) {
        let session = {
            let mut s = self.state.borrow_mut();
            if apply && s.mapping.as_ref().is_some_and(|m| m.fit.result().is_err()) {
                return;
            }
            s.mapping.take()
        };
        let Some(mut session) = session else { return };
        self.with_mapping(|m| m.set_open(false));
        let outcome = apply.then(|| session.fit.outcome());
        if let Some(done) = session.on_done.take() {
            done(outcome);
        }
    }

    fn mapping_press(&self, board: i32, key: Option<KeyId>) {
        self.edit_mapping(|s| {
            let Some(key) = key else { return };
            s.cursor[board as usize] = Some(key);
            if board == 0 {
                s.fit.select(key);
            } else {
                s.fit.click_target(key);
            }
        });
    }

    fn mapping_key_at(&self, board: i32, point: (f32, f32)) -> Option<KeyId> {
        let s = self.state.borrow();
        let fit = &s.mapping.as_ref()?.fit;
        let layout = if board == 0 {
            fit.source()
        } else {
            &fit.target().layout
        };
        geometry::key_at(layout, point)
    }

    fn mapping_arrow(&self, board: i32, dir: i32) {
        let dir = [Dir::Up, Dir::Down, Dir::Left, Dir::Right][dir.clamp(0, 3) as usize];
        self.edit_mapping(|s| {
            let layout = if board == 0 {
                s.fit.source()
            } else {
                &s.fit.target().layout
            };
            let next = geometry::neighbor(layout, s.cursor[board as usize], dir);
            s.cursor[board as usize] = next.or(s.cursor[board as usize]);
        });
    }

    fn mapping_cursor(&self, board: i32) -> Option<KeyId> {
        self.state.borrow().mapping.as_ref()?.cursor[board as usize]
    }

    pub(crate) fn wire_mapping(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let model = window.global::<Mapping>();
        macro_rules! on {
            ($register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = self.me.clone();
                model.$register(move |$($arg),*| {
                    if let Some($a) = weak.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_board_down, |a, board, x, y| {
            let key = a.mapping_key_at(board, (x, y));
            a.mapping_press(board, key);
        });
        on!(on_board_arrow, |a, board, dir| a.mapping_arrow(board, dir));
        on!(on_board_activate, |a, board| {
            let key = a.mapping_cursor(board);
            a.mapping_press(board, key);
        });
        on!(on_chip_clicked, |a, key, _by_key| {
            if let Ok(key) = key.parse::<KeyId>() {
                a.edit_mapping(|s| s.fit.lists_missing().then(|| s.fit.select(key)));
            }
        });
        on!(on_chip_drop, |a, key| {
            if let Ok(key) = key.parse::<KeyId>() {
                a.edit_mapping(|s| s.fit.drop_key(key));
            }
        });
        on!(on_group_action, |a, index| {
            a.edit_mapping(|s| {
                if let Some(Some(region)) = s.groups.get(index as usize).copied() {
                    s.fit.toggle_drop_region(region);
                }
            });
        });
        on!(on_accept_selected, |a| {
            a.edit_mapping(|s| s.fit.selected().is_some_and(|k| s.fit.accept(k)));
        });
        on!(on_drop_selected, |a| {
            a.edit_mapping(|s| s.fit.toggle_drop_selected());
        });
        on!(on_delete_pressed, |a| {
            a.edit_mapping(|s| s.fit.drop_selected());
        });
        on!(on_accept_all, |a| {
            a.edit_mapping(|s| s.fit.accept_all());
        });
        on!(on_drop_all, |a| {
            a.edit_mapping(|s| s.fit.drop_open());
        });
        on!(on_reset, |a| {
            a.edit_mapping(|s| s.fit.reset());
        });
        on!(on_fill_toggled, |a, on| {
            a.edit_mapping(|s| s.fit.set_fill_new_keys(on));
        });
        on!(on_target_picked, |a, index| {
            a.edit_mapping(|s| {
                if s.fit.set_target(index as usize) {
                    s.cursor = [None; 2];
                    s.good = s.fit.layers().to_vec();
                }
            });
        });
        on!(on_list_resized, |a, width| {
            let changed = a
                .state
                .borrow_mut()
                .mapping
                .as_mut()
                .is_some_and(|s| std::mem::replace(&mut s.list_w, width) != width);
            if changed {
                a.draw_mapping();
            }
        });
        on!(on_apply, |a| a.finish_mapping(true));
        on!(on_cancel, |a| a.finish_mapping(false));
        on!(on_escape, |a| {
            if a.edit_mapping(|s| s.fit.clear_selection()) != Some(true) {
                a.finish_mapping(false);
            }
        });
    }
}
