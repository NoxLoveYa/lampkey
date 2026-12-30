//! What can be wrong in one layout. An error is wrong on any keyboard; an oddity is worth a look.

use std::collections::{BTreeMap, BTreeSet};

use led_core::{KeyDef, KeyId, Layout, layout::RECT_TOLERANCE};

use super::brands;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Oddity,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Oddity => "oddity",
        }
    }
}

/// One thing the check has to say about a layout.
pub struct Finding {
    pub level: Level,
    /// The id of the layout, or the path of a file that could not be read.
    pub layout: String,
    pub keys: Vec<String>,
    pub text: String,
    /// Why it is right all the same, when somebody has looked (`ProviderFactory::known_oddities`).
    pub reason: Option<&'static str>,
}

impl Finding {
    pub fn new(
        level: Level,
        check: &'static str,
        layout: &str,
        keys: &[KeyId],
        text: String,
    ) -> Finding {
        let keys: Vec<String> = keys.iter().map(KeyId::to_string).collect();
        Finding {
            level,
            layout: layout.into(),
            reason: brands::reason(layout, check, &keys),
            keys,
            text,
        }
    }
}

/// Two places are the same one, in key units.
pub fn same(a: f32, b: f32) -> bool {
    (a - b).abs() <= RECT_TOLERANCE
}

/// A length as people write it: `1.25`, `6`.
pub fn units(v: f32) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn right(k: &KeyDef) -> f32 {
    k.rect[0] + k.rect[2]
}

/// A layout with the size of its model's matrix, when a provider knows the model.
pub struct Board {
    pub layout: Layout,
    pub matrix: Option<(u8, u8)>,
}

impl Board {
    pub fn check(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        self.identity(&mut out);
        self.cells(&mut out);
        self.shape(&mut out);
        self.space_bar(&mut out);
        self.labels(&mut out);
        self.rows(&mut out);
        out
    }

    fn say(
        &self,
        out: &mut Vec<Finding>,
        level: Level,
        check: &'static str,
        keys: &[KeyId],
        text: String,
    ) {
        out.push(Finding::new(level, check, &self.layout.id, keys, text));
    }

    fn identity(&self, out: &mut Vec<Finding>) {
        let l = &self.layout;
        if l.keys.is_empty() {
            self.say(
                out,
                Level::Error,
                "empty",
                &[],
                "The layout has no keys.".into(),
            );
        }
        let mut seen = BTreeSet::new();
        for k in &l.keys {
            if !seen.insert(k.id) {
                self.say(
                    out,
                    Level::Error,
                    "id",
                    &[k.id],
                    format!("{} is there twice.", k.id),
                );
            }
        }
        if seen.contains(&KeyId::Space) && seen.iter().any(|id| id.is_space_led()) {
            self.say(
                out,
                Level::Error,
                "space",
                &[KeyId::Space],
                "The space bar is there as one key and as separate lights.".into(),
            );
        }
        if self.matrix.is_none() {
            self.say(
                out,
                Level::Oddity,
                "matrix",
                &[],
                format!(
                    "No provider knows the model {}, so the range of its cells is not checked.",
                    l.model
                ),
            );
        }
        let lights: Vec<KeyId> = l
            .keys
            .iter()
            .map(|k| k.id)
            .filter(|id| matches!(id, KeyId::Grid(_)))
            .collect();
        if !lights.is_empty() && lights.len() < l.keys.len() {
            let text = format!("{} lights belong to no key.", lights.len());
            self.say(out, Level::Oddity, "light", &lights, text);
        }
    }

    fn cells(&self, out: &mut Vec<Finding>) {
        let mut taken: BTreeMap<(u8, u8), KeyId> = BTreeMap::new();
        for k in &self.layout.keys {
            let (row, col) = k.matrix;
            if let Some((rows, cols)) = self.matrix.filter(|&(r, c)| row >= r || col >= c) {
                self.say(
                    out,
                    Level::Error,
                    "cell",
                    &[k.id],
                    format!(
                        "{} uses cell {row},{col}, outside the matrix of {rows} by {cols}.",
                        k.id
                    ),
                );
            }
            if let Some(first) = taken.insert(k.matrix, k.id) {
                self.say(
                    out,
                    Level::Error,
                    "cell",
                    &[first, k.id],
                    format!("{first} and {} both use cell {row},{col}.", k.id),
                );
            }
        }
    }

    fn shape(&self, out: &mut Vec<Finding>) {
        let l = &self.layout;
        let [w, h] = l.size;
        if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
            self.say(
                out,
                Level::Error,
                "size",
                &[],
                format!("The board measures {w} by {h}."),
            );
            return;
        }
        let good = |k: &&KeyDef| {
            k.rect.iter().all(|v| v.is_finite()) && k.rect[2] > 0.0 && k.rect[3] > 0.0
        };
        for k in l.keys.iter().filter(|k| !good(k)) {
            self.say(
                out,
                Level::Error,
                "size",
                &[k.id],
                format!("{} has no area.", k.id),
            );
        }
        let keys: Vec<&KeyDef> = l.keys.iter().filter(good).collect();
        for k in &keys {
            let [x, y, _, kh] = k.rect;
            let far = [-x, -y, right(k) - w, y + kh - h]
                .into_iter()
                .fold(0.0, f32::max);
            if far > RECT_TOLERANCE {
                self.say(
                    out,
                    Level::Error,
                    "outside",
                    &[k.id],
                    format!("{} stands {} outside the board.", k.id, units(far)),
                );
            }
        }
        // shortcut: every pair, as in `Layout::validate`; fine for boards of a few hundred keys
        for (i, a) in keys.iter().enumerate() {
            for b in &keys[i + 1..] {
                let dx = right(a).min(right(b)) - a.rect[0].max(b.rect[0]);
                let dy =
                    (a.rect[1] + a.rect[3]).min(b.rect[1] + b.rect[3]) - a.rect[1].max(b.rect[1]);
                if dx > RECT_TOLERANCE && dy > RECT_TOLERANCE {
                    self.say(
                        out,
                        Level::Error,
                        "overlap",
                        &[a.id, b.id],
                        format!(
                            "{} and {} overlap by {} by {}.",
                            a.id,
                            b.id,
                            units(dx),
                            units(dy)
                        ),
                    );
                }
            }
        }
        let least = |i: usize| keys.iter().map(|k| k.rect[i]).fold(f32::INFINITY, f32::min);
        let most = |i: usize| {
            keys.iter()
                .map(|k| k.rect[i] + k.rect[i + 2])
                .fold(0.0, f32::max)
        };
        // a key that stands outside is an error of its own
        for (edge, free) in [
            ("left", least(0)),
            ("top", least(1)),
            ("right", w - most(0)),
            ("bottom", h - most(1)),
        ] {
            if free > RECT_TOLERANCE && free.is_finite() {
                self.say(
                    out,
                    Level::Oddity,
                    "size",
                    &[],
                    format!(
                        "There is a gap of {} between the {edge} edge and the keys.",
                        units(free)
                    ),
                );
            }
        }
    }

    /// The lights under the space bar are numbered from left to right, in one row of the matrix, without a hole.
    fn space_bar(&self, out: &mut Vec<Finding>) {
        let mut bar: Vec<&KeyDef> = self
            .layout
            .keys
            .iter()
            .filter(|k| k.id.is_space_led())
            .collect();
        bar.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
        for pair in bar.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let ids = [a.id, b.id];
            if a.id >= b.id {
                let text = format!("{} stands left of {}.", a.id, b.id);
                self.say(out, Level::Error, "space", &ids, text);
            }
            if a.matrix.0 != b.matrix.0 || a.matrix.1 >= b.matrix.1 {
                let text = format!(
                    "The cells of {} and {} do not run from left to right.",
                    a.id, b.id
                );
                self.say(out, Level::Error, "space", &ids, text);
            }
            if !same(right(a), b.rect[0]) || !same(a.rect[1], b.rect[1]) {
                let text = format!("{} and {} do not touch.", a.id, b.id);
                self.say(out, Level::Error, "space", &ids, text);
            }
        }
    }

    fn labels(&self, out: &mut Vec<Finding>) {
        let keys = &self.layout.keys;
        let mut by_label: BTreeMap<&str, Vec<KeyId>> = BTreeMap::new();
        for k in keys {
            let label = k.label.as_str();
            // one cap over several lights: one of them carries the label
            let shared = k.id.is_space_led()
                && keys
                    .iter()
                    .any(|o| o.id.is_space_led() && !o.label.is_empty());
            if label.trim().is_empty() {
                if !shared {
                    let text = format!("{} has no label.", k.id);
                    self.say(out, Level::Error, "label", &[k.id], text);
                }
                continue;
            }
            by_label.entry(label).or_default().push(k.id);
            if label.trim() != label || label.chars().any(char::is_control) {
                let text = format!("The label of {} has stray characters.", k.id);
                self.say(out, Level::Oddity, "label", &[k.id], text);
            }
            // about six letters fit on one unit
            if label.chars().count() as f32 > 6.0 * k.rect[2] {
                let text = format!("The label \"{label}\" is long for {}.", k.id);
                self.say(out, Level::Oddity, "label", &[k.id], text);
            }
            if expected_label(k.id).is_some_and(|e| e != label) {
                let text = format!("{} is labelled \"{label}\".", k.id);
                self.say(out, Level::Oddity, "label", &[k.id], text);
            }
        }
        for (label, ids) in by_label {
            // a left and a right one, and the number pad, repeat labels on every keyboard
            let kinds: BTreeSet<KeyId> = ids
                .iter()
                .filter(|id| !id.to_string().starts_with("Numpad"))
                .map(|&id| either_side(id))
                .collect();
            if kinds.len() > 1 {
                let names: Vec<String> = ids.iter().map(KeyId::to_string).collect();
                let text = format!("{} share the label \"{label}\".", names.join(" and "));
                self.say(out, Level::Oddity, "label", &ids, text);
            }
        }
    }

    /// Gaps and row ends. The block is the rows from the digits to the space bar, without the arrows, the keys above
    /// them and the number pad.
    fn rows(&self, out: &mut Vec<Finding>) {
        let mut tops: Vec<f32> = Vec::new();
        for k in &self.layout.keys {
            let y = k.rect[1];
            if y.is_finite() && !tops.iter().any(|t| same(*t, y)) {
                tops.push(y);
            }
        }
        tops.sort_by(f32::total_cmp);
        // small boards without letters have no rows to speak of
        let Some(first) = self.layout.key(KeyId::KeyQ).map(|k| k.rect[1] - 1.0) else {
            return;
        };

        for pair in tops.windows(2) {
            let gap = pair[1] - pair[0] - 1.0;
            if !(same(gap, 0.0) || (0.2..=0.6).contains(&gap)) {
                let text = format!(
                    "The rows at {} and {} are {} apart.",
                    units(pair[0]),
                    units(pair[1]),
                    units(gap)
                );
                self.say(out, Level::Oddity, "gap", &[], text);
            }
        }

        let mut ends: Vec<(&KeyDef, &KeyDef, bool)> = Vec::new(); // first and last key of the block, and whether the arrows follow at once
        for &top in &tops {
            let middle = top + 0.5;
            let mut row: Vec<&KeyDef> = self
                .layout
                .keys
                .iter()
                .filter(|k| k.rect[1] < middle && middle < k.rect[1] + k.rect[3])
                .collect();
            row.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
            let block = top > first - RECT_TOLERANCE;
            for pair in row.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let gap = b.rect[0] - right(a);
                // the wide upper half of a tall Enter is not part of its rect
                let notch = b.id == KeyId::Enter && b.rect[3] > 1.5 && same(gap, 0.25);
                let inside = block && !beside(a.id) && !beside(b.id);
                let odd = if inside {
                    gap > RECT_TOLERANCE && !notch
                } else {
                    gap > RECT_TOLERANCE && !same((gap * 4.0).round() / 4.0, gap)
                };
                if odd {
                    let text = format!(
                        "There is a gap of {} between {} and {}.",
                        units(gap),
                        a.id,
                        b.id
                    );
                    self.say(out, Level::Oddity, "gap", &[a.id, b.id], text);
                }
            }
            if block {
                let own: Vec<&KeyDef> = row.iter().copied().filter(|k| !beside(k.id)).collect();
                if let (Some(a), Some(z)) = (own.first(), own.last()) {
                    let next = row.iter().find(|k| k.rect[0] >= right(z) - RECT_TOLERANCE);
                    // a row may stop short of the arrows only: beside the other keys it ends with the block
                    let arrows = next.is_some_and(|k| {
                        matches!(k.id, KeyId::ArrowUp | KeyId::ArrowLeft)
                            && k.rect[0] - right(z) <= 0.75
                    });
                    ends.push((a, z, arrows));
                }
            }
        }
        let common = |edge: fn(&KeyDef) -> f32| {
            ends.iter()
                .map(|(a, z, _)| (edge(a), edge(z)))
                .max_by_key(|e| ends.iter().filter(|(_, z, _)| same(edge(z), e.1)).count())
        };
        let end = common(right).map_or(0.0, |e| e.1);
        for &(a, z, followed) in &ends {
            if a.rect[0] > RECT_TOLERANCE {
                let text = format!(
                    "The row of {} starts at {}, not at 0.",
                    a.id,
                    units(a.rect[0])
                );
                self.say(out, Level::Oddity, "row", &[a.id], text);
            }
            if !same(right(z), end) && !(followed && right(z) < end) {
                let text = format!(
                    "The row ends at {} with {}, the others at {}.",
                    units(right(z)),
                    z.id,
                    units(end)
                );
                self.say(out, Level::Oddity, "row", &[z.id], text);
            }
        }
    }
}

/// The left one of two keys that say the same on every keyboard, for either of them.
fn either_side(id: KeyId) -> KeyId {
    use KeyId::*;
    match id {
        ShiftRight => ShiftLeft,
        ControlRight => ControlLeft,
        AltRight => AltLeft,
        MetaRight => MetaLeft,
        SpaceRight => SpaceLeft,
        id => id,
    }
}

/// Keys that stand beside the main block.
fn beside(id: KeyId) -> bool {
    use KeyId::*;
    matches!(
        id,
        Insert
            | Home
            | PageUp
            | Delete
            | End
            | PageDown
            | PrintScreen
            | ScrollLock
            | Pause
            | ArrowUp
            | ArrowLeft
            | ArrowDown
            | ArrowRight
            | NumLock
    ) || id.to_string().starts_with("Numpad")
}

/// The label every keyboard with Latin letters gives a key; `None` when it depends on the board.
fn expected_label(id: KeyId) -> Option<String> {
    let id = id.to_string();
    let tail = |start: &str| {
        id.strip_prefix(start)
            .filter(|t| t.len() == 1)
            .map(str::to_string)
    };
    if id.starts_with('F') && id[1..].parse::<u8>().is_ok() {
        return Some(id);
    }
    tail("Key")
        .or_else(|| tail("Digit"))
        .or_else(|| tail("Numpad"))
}
