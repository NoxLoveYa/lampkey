//! What the mapping window shows: the session turned into the rows of its models (two boards, the list, the footer).

use led_core::{KeyId, Layout, Rgb};

use super::{
    Session,
    state::{Counts, Region, Status},
};
use crate::{
    KeyCap, MapChip, MapChipState, MapLabel, MapMark, MapMarkKind, MapStat,
    app::{
        App,
        lighting::{caps, to_color},
        sync_model,
    },
    geometry, thumbs,
};

/// Everything the window shows, computed from the session.
pub(super) struct View {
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
    drop_all_label: &'static str,
    lists_missing: bool,
    show_fill: bool,
    can_accept_all: bool,
    can_drop_all: bool,
    list: List,
    stats: Vec<MapStat>,
    error: String,
    ok_note: String,
}

/// The list under the boards: what is not on the keyboard, or what is new on it.
struct List {
    title: String,
    chips: Vec<MapChip>,
    /// The pairs onto new keys: shown, not editable from the list.
    copies: Vec<MapChip>,
    labels: Vec<MapLabel>,
    /// The region behind each label, for the group buttons.
    groups: Vec<Option<Region>>,
    height: f32,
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
/// The least a chip is wide when the list is too narrow for its text: the label elides.
const MIN_CHIP_W: f32 = 40.0;
const LINE: f32 = 32.0;
const GROUP_GAP: f32 = 8.0;
const GROUP_BUTTON_W: f32 = 84.0;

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
        let w = chip_width(chip.label.as_str(), chip.note.as_str())
            .min(right - CHIPS_X)
            .max(MIN_CHIP_W);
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

impl Session {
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

    /// The chip of a pair `target ← source` onto a new key: "same spot" only for the pair the plan made itself.
    fn copy_of(&self, target: KeyId, source: KeyId, colors: &[Rgb]) -> MapChip {
        let fit = &self.fit;
        let (to, from) = (
            label_of(&fit.target().layout, target),
            label_of(fit.source(), source),
        );
        let planned = fit.resolution().fills.get(&target) == Some(&source);
        let mut chip = self.chip_of(source, colors);
        chip.key = target.to_string().into();
        chip.state = if planned {
            MapChipState::Suggested
        } else {
            MapChipState::Mapped
        };
        chip.selected = false;
        chip.name = format!("{to} takes the color of {from}").into();
        chip.note = format!(
            "\u{2190} {from}{}",
            if planned { " \u{b7} same spot" } else { "" }
        )
        .into();
        chip.label = to.into();
        chip
    }

    pub(super) fn view(&mut self) -> View {
        let fit = &self.fit;
        let (source, target) = (fit.source(), &fit.target().layout);
        let res = fit.resolution();
        let counts = fit.counts();
        let map = fit.effective_map();
        let result = fit.result();
        let blocked = result.is_err();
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
            // The `Space` of a segmented source board presses all its segments.
            cap.down = fit.selected() == Some(def.id)
                || fit.selected() == Some(KeyId::Space) && def.id.is_space_led();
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

        // A bar of segments is one `Space` key here: a missing `Space` is marked over the whole bar.
        let mut src_marks = Vec::new();
        for def in &geometry::whole_keys(source).keys {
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

        let list = self.list(&src_colors, blocked);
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
            drop_all_label: if blocked {
                "Drop all"
            } else {
                "Drop all not mapped"
            },
            lists_missing: fit.lists_missing(),
            show_fill: !res.new_keys.is_empty(),
            can_accept_all: fit.has_pending_suggestions(),
            can_drop_all: fit.can_drop_open(blocked),
            list,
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
        self.groups.clone_from(&view.list.groups);
        view
    }

    /// The list under the boards. `blocked`: Apply is refused, so a group's button drops placed keys too.
    fn list(&self, src_colors: &[Rgb], blocked: bool) -> List {
        let fit = &self.fit;
        let res = fit.resolution();
        let (mut chips, mut copies, mut labels, mut groups) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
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
                    match (dropped, blocked) {
                        (true, _) => "Undo drop",
                        (false, true) => "Drop all",
                        (false, false) => "Drop",
                    },
                    dropped || fit.region_can_drop(region, blocked),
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
                let pairs: Vec<MapChip> = fit
                    .copied()
                    .into_iter()
                    .map(|(t, s)| self.copy_of(t, s, src_colors))
                    .collect();
                let map = fit.effective_map();
                let empty = res.new_keys.iter().filter(|k| !map.contains_key(k)).count();
                if !pairs.is_empty() {
                    labels.push(label(
                        y,
                        format!("Copied \u{b7} {}", pairs.len()),
                        "",
                        false,
                        "",
                    ));
                    groups.push(None);
                    y += flow(pairs, y, self.list_w - 36.0, &mut copies) + GROUP_GAP;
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
        List {
            title,
            chips,
            copies,
            labels,
            groups,
            height: y + 6.0,
        }
    }
}

impl App {
    /// Writes what changes with every edit into the window; what stays for the session is set by `open_mapping`.
    pub(super) fn draw_mapping(&self) {
        let (view, models, fill, index) = {
            let mut s = self.state.borrow_mut();
            let Some(session) = s.mapping.as_mut() else {
                return;
            };
            let view = session.view();
            (
                view,
                session.models.clone(),
                session.fit.fill_new_keys(),
                session.fit.current(),
            )
        };
        sync_model(&models.src_keys, view.src_keys);
        sync_model(&models.dst_keys, view.dst_keys);
        sync_model(&models.src_marks, view.src_marks);
        sync_model(&models.dst_marks, view.dst_marks);
        sync_model(&models.chips, view.list.chips);
        sync_model(&models.copies, view.list.copies);
        sync_model(&models.labels, view.list.labels);
        sync_model(&models.stats, view.stats);
        self.with_mapping(|m| {
            m.set_can_apply(view.error.is_empty());
            m.set_error(view.error.into());
            m.set_ok_note(view.ok_note.into());
            m.set_target_index(index as i32);
            m.set_src_status(view.src_status.into());
            m.set_src_warn(view.src_warn);
            m.set_hint_key(view.hint_key.into());
            m.set_hint_rest(view.hint_rest.into());
            m.set_accept_label(view.accept_label.into());
            m.set_drop_label(view.drop_label.into());
            m.set_drop_all_label(view.drop_all_label.into());
            m.set_list_title(view.list.title.into());
            m.set_lists_missing(view.lists_missing);
            m.set_show_fill(view.show_fill);
            m.set_fill_new_keys(fill);
            m.set_can_accept_all(view.can_accept_all);
            m.set_can_drop_all(view.can_drop_all);
            m.set_list_height(view.list.height);
        });
    }
}
