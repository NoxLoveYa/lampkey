//! Choose keys without Slint: the plan from `core::preset_map`, the user's edits to it, and what the screen says about
//! them (`docs/PRESETS.md` 5). Every action is a method that changes the plan; the controller in `mapping.rs` redraws
//! after each one.
//!
//! The plan is a [`KeyMap`] (target ← source) and a set of dropped keys, exactly what `apply_map` takes. It starts as
//! `Resolution::initial_map()`; the user adds, replaces and removes pairs and leaves keys out. A dropped key keeps its
//! pairs (so taking it back brings its place back), but they count for nothing while it is dropped.

use std::collections::BTreeSet;

use led_core::{
    KeyId, Layer, Layout,
    preset::{self, KeyMap, MapError, Resolution, ResolveOptions, apply_map, resolve},
};

/// A keyboard the preset can be fitted to: its name for the select and its layout.
#[derive(Debug, Clone)]
pub struct Target {
    pub name: String,
    pub layout: Layout,
}

/// What Use takes: feed it to `apply_map(layers, &map, &dropped)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    /// Target key ← source key, without the pairs whose source is dropped.
    pub map: KeyMap,
    pub dropped: BTreeSet<KeyId>,
}

impl Fitted {
    pub fn apply(&self, layers: &[Layer]) -> Result<Vec<Layer>, MapError> {
        apply_map(layers, &self.map, &self.dropped)
    }
}

/// "Place them for me" looks this far for a free key, in key widths.
const NEAR: f32 = 3.0;

fn middle([x, y, w, h]: [f32; 4]) -> [f32; 2] {
    [x + w / 2.0, y + h / 2.0]
}

/// The missing keys come in these groups, one after another. A key belongs to one by its id, not its place, so a key lands in
/// the same group whichever layout it came from: F1 to F12 are the Function row; Print Screen, Scroll Lock, Pause and
/// the six keys above the arrows are Navigation; the four arrows; Num Lock and every `Numpad` key; everything else
/// (media keys, vendor keys, JIS keys, grid cells) is Other keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Region {
    Function,
    Navigation,
    Arrows,
    Numpad,
    Other,
}

impl Region {
    pub fn of(key: KeyId) -> Region {
        use KeyId::*;
        match key {
            F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 => Region::Function,
            PrintScreen | ScrollLock | Pause | Insert | Home | PageUp | Delete | End | PageDown => {
                Region::Navigation
            }
            ArrowUp | ArrowLeft | ArrowDown | ArrowRight => Region::Arrows,
            NumLock | Numpad0 | Numpad1 | Numpad2 | Numpad3 | Numpad4 | Numpad5 | Numpad6
            | Numpad7 | Numpad8 | Numpad9 | NumpadDivide | NumpadMultiply | NumpadSubtract
            | NumpadAdd | NumpadEnter | NumpadDecimal => Region::Numpad,
            _ => Region::Other,
        }
    }
}

/// Where a used key that the target lacks stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Without a place: it stays in the layers, harmless here and useful on another board.
    Open,
    /// Placed by the plan (same spot, or a fill) and not touched by the user.
    Suggested(Vec<KeyId>),
    /// Placed by the user.
    Mapped(Vec<KeyId>),
    Dropped,
}

/// The user's edits to the plan of one keyboard, kept while another keyboard is shown.
struct Plan {
    fill: bool,
    map: KeyMap,
    dropped: BTreeSet<KeyId>,
    removed_fills: BTreeSet<KeyId>,
}

pub struct Fit {
    layers: Vec<Layer>,
    source: Layout,
    targets: Vec<Target>,
    current: usize,
    /// The plan of each keyboard that is not shown now, once it was left.
    plans: Vec<Option<Plan>>,
    used: BTreeSet<KeyId>,
    fill: bool,
    res: Resolution,
    map: KeyMap,
    dropped: BTreeSet<KeyId>,
    /// Targets whose pair the user removed: the fill switch does not bring them back.
    removed_fills: BTreeSet<KeyId>,
    selected: Option<KeyId>,
}

impl Fit {
    /// `targets` must not be empty; `current` is the one to start on.
    pub fn new(layers: Vec<Layer>, source: Layout, targets: Vec<Target>, current: usize) -> Self {
        assert!(!targets.is_empty(), "a window needs a keyboard to fit");
        let used = preset::used_keys(&layers);
        let mut fit = Self {
            layers,
            source,
            current: current.min(targets.len() - 1),
            plans: targets.iter().map(|_| None).collect(),
            targets,
            used,
            fill: ResolveOptions::default().fill_new_keys,
            res: Resolution {
                offset: [0.0; 2],
                same_name: BTreeSet::new(),
                missing: BTreeSet::new(),
                suggestions: Default::default(),
                fills: KeyMap::new(),
                new_keys: Vec::new(),
            },
            map: KeyMap::new(),
            dropped: BTreeSet::new(),
            removed_fills: BTreeSet::new(),
            selected: None,
        };
        fit.reset();
        fit
    }

    pub fn source(&self) -> &Layout {
        &self.source
    }

    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn target(&self) -> &Target {
        &self.targets[self.current]
    }

    pub fn fill_new_keys(&self) -> bool {
        self.fill
    }

    pub fn selected(&self) -> Option<KeyId> {
        self.selected
    }

    pub fn is_dropped(&self, key: KeyId) -> bool {
        self.dropped.contains(&key)
    }

    /// The keyboard has keys that the one of the preset lacks.
    pub fn has_new_keys(&self) -> bool {
        !self.res.new_keys.is_empty()
    }

    /// The keys to place: those the target lacks, in groups. When it has them all, every painted key, so that one can
    /// still get another place.
    pub fn keys(&self) -> Vec<KeyId> {
        if self.res.missing.is_empty() {
            self.in_order(&self.used)
        } else {
            let mut keys = self.in_order(&self.res.missing);
            keys.sort_by_key(|&k| Region::of(k));
            keys
        }
    }

    /// `keys` in the source layout's order, those it lacks last.
    fn in_order(&self, keys: &BTreeSet<KeyId>) -> Vec<KeyId> {
        let known = self.source.keys.iter().map(|k| k.id);
        let mut out: Vec<KeyId> = known.filter(|k| keys.contains(k)).collect();
        out.extend(keys.iter().filter(|k| self.source.key(**k).is_none()));
        out
    }

    /// The first plan again, nothing selected, nothing dropped.
    pub fn reset(&mut self) {
        self.fill = ResolveOptions::default().fill_new_keys;
        self.resolve_current();
        self.map = self.res.initial_map();
        self.dropped.clear();
        self.removed_fills.clear();
        self.selected = None;
    }

    fn resolve_current(&mut self) {
        self.res = resolve(
            &self.source,
            &self.target().layout,
            &self.used,
            ResolveOptions {
                fill_new_keys: self.fill,
            },
        );
    }

    /// Fits another keyboard. The one left keeps its edits for when the user comes back; the new one starts from
    /// its first plan, or from the edits it had.
    pub fn fit_to(&mut self, target: Target) -> bool {
        let known = self
            .targets
            .iter()
            .position(|t| t.layout.id == target.layout.id);
        let index = known.unwrap_or(self.targets.len());
        if index == self.current {
            return false;
        }
        if known.is_none() {
            self.targets.push(target);
            self.plans.push(None);
        }
        self.plans[self.current] = Some(Plan {
            fill: self.fill,
            map: std::mem::take(&mut self.map),
            dropped: std::mem::take(&mut self.dropped),
            removed_fills: std::mem::take(&mut self.removed_fills),
        });
        self.current = index;
        match self.plans[index].take() {
            Some(plan) => {
                self.fill = plan.fill;
                self.resolve_current();
                self.map = plan.map;
                self.dropped = plan.dropped;
                self.removed_fills = plan.removed_fills;
                self.selected = None;
            }
            None => self.reset(),
        }
        true
    }

    /// The "Light the extra keys too" switch. The plan keeps the user's edits: only the fill pairs change, a target the
    /// user already mapped keeps what they chose, and a fill the user removed stays removed.
    pub fn set_fill_new_keys(&mut self, on: bool) -> bool {
        if on == self.fill {
            return false;
        }
        self.fill = on;
        let old = std::mem::take(&mut self.res.fills);
        for (target, source) in &old {
            if self.map.get(target) == Some(source) {
                self.map.remove(target);
            }
        }
        self.resolve_current();
        for (&target, &source) in &self.res.fills {
            if !self.removed_fills.contains(&target) {
                self.map.entry(target).or_insert(source);
            }
        }
        true
    }

    /// The pairs that count: those whose source is not dropped.
    pub fn effective_map(&self) -> KeyMap {
        self.map
            .iter()
            .filter(|(_, source)| !self.dropped.contains(*source))
            .map(|(&target, &source)| (target, source))
            .collect()
    }

    /// Targets `key` feeds other than itself, in key order.
    pub fn targets_of(&self, key: KeyId) -> Vec<KeyId> {
        self.map
            .iter()
            .filter(|&(&t, &s)| s == key && t != key)
            .map(|(&t, _)| t)
            .collect()
    }

    /// Whether the plan itself made the pair `target ← source`.
    fn is_planned(&self, target: KeyId, source: KeyId) -> bool {
        self.res.suggestions.get(&source) == Some(&target)
            || self.res.fills.get(&target) == Some(&source)
    }

    /// Where a used key stands. Keys the target has are `Open` only in name: callers ask about missing keys.
    pub fn status(&self, key: KeyId) -> Status {
        if self.dropped.contains(&key) {
            return Status::Dropped;
        }
        let targets = self.targets_of(key);
        if targets.is_empty() {
            Status::Open
        } else if targets.iter().all(|&t| self.is_planned(t, key)) {
            Status::Suggested(targets)
        } else {
            Status::Mapped(targets)
        }
    }

    /// The keys of the target that show the selected key now.
    pub fn places_of_selected(&self) -> Vec<KeyId> {
        let Some(key) = self.selected else {
            return Vec::new();
        };
        let map = self.effective_map();
        map.iter()
            .filter(|&(_, &s)| s == key)
            .map(|(&t, _)| t)
            .collect()
    }

    /// Selects the next key without a place, from the selected one on and around; none when each has one.
    pub fn select_next(&mut self) {
        let keys = self.keys();
        let from = self
            .selected
            .and_then(|k| keys.iter().position(|&other| other == k))
            .map_or(0, |i| i + 1);
        let around = keys[from.min(keys.len())..].iter().chain(&keys);
        let next = around.copied().find(|&k| self.is_open(k));
        self.selected = next;
    }

    /// A key the target lacks and that has no place and was not left out.
    fn is_open(&self, key: KeyId) -> bool {
        self.res.missing.contains(&key) && self.status(key) == Status::Open
    }

    /// The preset paints `key` and the target has none of that name.
    pub fn lacks(&self, key: KeyId) -> bool {
        self.res.missing.contains(&key)
    }

    pub fn lacking(&self) -> usize {
        self.res.missing.len()
    }

    /// How many keys have no place.
    pub fn open(&self) -> usize {
        let missing = self.res.missing.iter();
        missing.filter(|k| self.is_open(**k)).count()
    }

    /// Selects a painted key of the source board; the same key again clears it. False for a key the preset does not paint.
    /// A segment of a bar the preset paints as `Space` (or that is missing as `Space`) selects that `Space`.
    pub fn choose(&mut self, key: KeyId) -> bool {
        let base = key.base();
        let key = if base != key
            && (self.res.missing.contains(&base)
                || !self.used.contains(&key) && self.used.contains(&base))
        {
            base
        } else {
            key
        };
        if !self.used.contains(&key) && !self.res.missing.contains(&key) {
            return false;
        }
        self.selected = (self.selected != Some(key)).then_some(key);
        true
    }

    pub fn clear_selection(&mut self) -> bool {
        self.selected.take().is_some()
    }

    /// Puts the selected key on `target` of the target board, in place of what that had, or takes it away when it is
    /// there already. A key the board lacks has one place, so it moves; one the board has gets the place besides its
    /// own, which it never loses: that pair is the plan. True when the key was put there.
    pub fn put(&mut self, target: KeyId) -> bool {
        let Some(source) = self.selected else {
            return false;
        };
        if self.map.get(&target) == Some(&source) && !self.dropped.contains(&source) {
            if target != source {
                self.map.remove(&target);
                self.removed_fills.insert(target);
            }
            return false;
        }
        self.dropped.remove(&source);
        if self.res.missing.contains(&source) {
            for old in self.targets_of(source) {
                self.map.remove(&old);
                self.removed_fills.insert(old);
            }
        }
        self.removed_fills.remove(&target);
        self.map.insert(target, source);
        true
    }

    /// Drops a key the target lacks. Keys the target has are never dropped.
    pub fn drop_key(&mut self, key: KeyId) -> bool {
        self.res.missing.contains(&key) && self.dropped.insert(key)
    }

    /// "Leave out F6", or "Take F6 back" when it is left out already.
    pub fn toggle_drop_selected(&mut self) -> bool {
        match self.selected {
            Some(key) if self.dropped.contains(&key) => self.dropped.remove(&key),
            Some(key) => self.drop_key(key),
            None => false,
        }
    }

    /// True when Use is blocked: "Leave out the rest" then takes placed keys too, as they count too.
    pub fn is_blocked(&self) -> bool {
        self.result().is_err()
    }

    /// The missing keys a drop-all takes: those that are `Open`, or while Use is `blocked` every one not
    /// dropped yet.
    fn droppable(&self, blocked: bool) -> impl Iterator<Item = KeyId> + '_ {
        self.res.missing.iter().copied().filter(move |&k| {
            (blocked && !self.dropped.contains(&k)) || self.status(k) == Status::Open
        })
    }

    /// "Leave out the rest": the keys that are `Open` (all not dropped while Use is blocked). Returns how many.
    pub fn drop_open(&mut self) -> usize {
        let keys: Vec<KeyId> = self.droppable(self.is_blocked()).collect();
        self.dropped.extend(&keys);
        keys.len()
    }

    /// True when "Leave out the rest" has a key to take.
    pub fn can_drop_open(&self, blocked: bool) -> bool {
        self.droppable(blocked).next().is_some()
    }

    /// A place for each key without one, as far as there is one: the spot the plan names, else the nearest key that
    /// shows nothing of the preset and is not further than [`NEAR`] from where the key was.
    fn free_places(&self) -> Vec<(KeyId, KeyId)> {
        let target = &self.target().layout;
        let mut taken: BTreeSet<KeyId> = self.effective_map().into_keys().collect();
        let mut out = Vec::new();
        for key in self.keys().into_iter().filter(|&k| self.is_open(k)) {
            let named = self.res.suggestions.get(&key).copied();
            let place = named.filter(|t| !taken.contains(t)).or_else(|| {
                let [x, y] = middle(self.source.key(key)?.rect);
                let at = [x + self.res.offset[0], y + self.res.offset[1]];
                let free = target.keys.iter().filter(|k| !taken.contains(&k.id));
                free.map(|k| {
                    let [x, y] = middle(k.rect);
                    (k.id, (x - at[0]).hypot(y - at[1]))
                })
                .filter(|&(_, far)| far <= NEAR)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id)
            });
            if let Some(place) = place {
                taken.insert(place);
                out.push((place, key));
            }
        }
        out
    }

    /// "Place them for me" can do something.
    pub fn can_place_rest(&self) -> bool {
        !self.free_places().is_empty()
    }

    /// "Place them for me". Keys the user placed or left out stay as they are.
    pub fn place_rest(&mut self) {
        for (target, source) in self.free_places() {
            self.removed_fills.remove(&target);
            self.map.insert(target, source);
        }
    }

    /// Something differs from the first plan.
    pub fn is_changed(&self) -> bool {
        self.fill != ResolveOptions::default().fill_new_keys
            || !self.dropped.is_empty()
            || self.map != self.res.initial_map()
    }

    /// The layers on the target keyboard, or why Use is blocked.
    pub fn result(&self) -> Result<Vec<Layer>, MapError> {
        apply_map(&self.layers, &self.effective_map(), &self.dropped)
    }

    pub fn outcome(&self) -> Fitted {
        Fitted {
            map: self.effective_map(),
            dropped: self.dropped.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use led_core::{EffectSpec, Rgb, effect::MAX_PAINT_KEYS};

    use super::*;

    fn layout(json: &str) -> Layout {
        Layout::from_json(json).unwrap()
    }

    /// The two boards of the mockup (the layout files of the Wooting provider).
    fn two_he_iso() -> Layout {
        layout(include_str!(
            "../../../../provider-wooting/layouts/wooting/two-he-iso.json"
        ))
    }

    fn sixty_ansi() -> Layout {
        layout(include_str!(
            "../../../../provider-wooting/layouts/wooting/60he-ansi.json"
        ))
    }

    fn paint(keys: impl IntoIterator<Item = (KeyId, Rgb)>) -> Layer {
        Layer::new(EffectSpec::Paint {
            keys: keys.into_iter().collect(),
        })
    }

    fn painted(layer: &Layer) -> &BTreeMap<KeyId, Rgb> {
        match &layer.effect {
            EffectSpec::Paint { keys } => keys,
            other => panic!("not a paint layer: {other:?}"),
        }
    }

    fn one(target: Layout) -> Vec<Target> {
        vec![Target {
            name: target.name.clone(),
            layout: target,
        }]
    }

    fn fit(layers: Vec<Layer>, source: Layout, target: Layout) -> Fit {
        Fit::new(layers, source, one(target), 0)
    }

    const A: KeyId = KeyId::KeyA;
    const B: KeyId = KeyId::KeyB;

    fn tiny(keys: &[(KeyId, f32)]) -> Layout {
        let mut l = Layout::generic_grid(1, 1);
        l.id = "tiny".into();
        l.keys = keys
            .iter()
            .enumerate()
            .map(|(i, &(id, x))| led_core::KeyDef {
                id,
                label: id.to_string(),
                rect: [x, 0.0, 1.0, 1.0],
                matrix: (0, i as u8),
            })
            .collect();
        l.size = [8.0, 1.0];
        l
    }

    /// Like `tiny`, with a vendor key at the corner: the plan aligns the layouts by their corners and never
    /// suggests a vendor key, so no source key lands on a target key by position.
    fn anchored(keys: &[(KeyId, f32)]) -> Layout {
        let mut all = vec![(KeyId::Vendor1, 0.0)];
        all.extend_from_slice(keys);
        tiny(&all)
    }

    #[test]
    fn regions_follow_the_key_id() {
        assert_eq!(Region::of(KeyId::F1), Region::Function);
        assert_eq!(Region::of(KeyId::F12), Region::Function);
        assert_eq!(Region::of(KeyId::PrintScreen), Region::Navigation);
        assert_eq!(Region::of(KeyId::PageDown), Region::Navigation);
        assert_eq!(Region::of(KeyId::ArrowLeft), Region::Arrows);
        assert_eq!(Region::of(KeyId::NumLock), Region::Numpad);
        assert_eq!(Region::of(KeyId::NumpadEnter), Region::Numpad);
        assert_eq!(Region::of(KeyId::Numpad0), Region::Numpad);
        for key in [
            KeyId::Escape,
            KeyId::Fn,
            KeyId::Vendor1,
            KeyId::MediaStop,
            KeyId::IntlYen,
            KeyId::Grid(3),
        ] {
            assert_eq!(Region::of(key), Region::Other, "{key}");
        }
        // Every named key has a group, and the groups cover the numpad and the function row exactly.
        let count = |r| KeyId::NAMED.iter().filter(|&&k| Region::of(k) == r).count();
        assert_eq!(count(Region::Function), 12);
        assert_eq!(count(Region::Numpad), 17);
        assert_eq!(count(Region::Navigation), 9);
        assert_eq!(count(Region::Arrows), 4);
    }

    #[test]
    fn a_click_places_moves_replaces_and_takes_away() {
        let src = tiny(&[(A, 0.0), (B, 1.0)]);
        // Nothing of the target sits where a source key does, so the plan suggests nothing.
        let dst = anchored(&[(KeyId::KeyC, 5.0), (KeyId::KeyD, 6.0), (KeyId::KeyE, 7.0)]);
        let layers = vec![paint([(A, Rgb::WHITE), (B, Rgb::BLACK)])];
        let mut f = fit(layers, src, dst);
        // Nothing chosen: a click on the target does nothing.
        assert!(!f.put(KeyId::KeyE) && !f.is_changed());

        assert!(f.choose(A));
        assert!(f.put(KeyId::KeyE));
        assert_eq!(f.effective_map()[&KeyId::KeyE], A);
        assert_eq!(f.status(A), Status::Mapped(vec![KeyId::KeyE]));
        assert_eq!(f.places_of_selected(), [KeyId::KeyE]);
        assert!(f.is_changed());
        // A key the board lacks has one place: another click moves it.
        assert!(f.put(KeyId::KeyD));
        assert_eq!(f.status(A), Status::Mapped(vec![KeyId::KeyD]));
        // B replaces A on D.
        assert!(f.choose(A) && f.choose(B), "A again clears, then B");
        assert_eq!(f.selected(), Some(B));
        assert!(f.put(KeyId::KeyD));
        assert_eq!(f.effective_map()[&KeyId::KeyD], B);
        assert_eq!(f.status(A), Status::Open, "A lost its place");
        // The same target again takes the key away.
        assert!(!f.put(KeyId::KeyD));
        assert!(!f.effective_map().contains_key(&KeyId::KeyD));
        assert_eq!(f.status(B), Status::Open);
        // A key the preset does not paint cannot be chosen.
        assert!(!f.choose(KeyId::KeyZ));
    }

    #[test]
    fn the_next_open_key_is_chosen_round_the_list() {
        let keys = [KeyId::ArrowUp, KeyId::Numpad1, KeyId::F2, KeyId::F1];
        let src = tiny(&[
            (KeyId::Numpad1, 0.0),
            (KeyId::F1, 1.0),
            (KeyId::F2, 2.0),
            (KeyId::ArrowUp, 3.0),
        ]);
        let dst = anchored(&[(KeyId::KeyC, 9.0), (KeyId::KeyD, 10.0)]);
        let mut f = fit(vec![paint(keys.map(|k| (k, Rgb::WHITE)))], src, dst);
        // By group, and in a group as they lie on the keyboard.
        let order = [KeyId::F1, KeyId::F2, KeyId::ArrowUp, KeyId::Numpad1];
        assert_eq!((f.keys(), f.open()), (order.to_vec(), 4));
        f.select_next();
        assert_eq!(f.selected(), Some(KeyId::F1));
        f.choose(KeyId::Numpad1);
        assert!(f.put(KeyId::KeyC));
        f.select_next();
        assert_eq!(
            f.selected(),
            Some(KeyId::F1),
            "after the last comes the first"
        );
        assert!(f.drop_key(KeyId::F2));
        assert!(f.put(KeyId::KeyD));
        f.select_next();
        assert_eq!(
            f.selected(),
            Some(KeyId::ArrowUp),
            "one left out is passed over"
        );
        assert!(f.toggle_drop_selected());
        f.select_next();
        assert_eq!(
            (f.selected(), f.open()),
            (None, 0),
            "each has a place or is left out"
        );
    }

    #[test]
    fn with_nothing_missing_every_painted_key_can_get_a_second_place() {
        let src = tiny(&[(A, 0.0), (B, 1.0)]);
        let dst = tiny(&[(A, 0.0), (B, 1.0), (KeyId::KeyC, 2.0)]);
        let mut f = fit(vec![paint([(B, Rgb::BLACK), (A, Rgb::WHITE)])], src, dst);
        assert_eq!((f.keys(), f.lacking(), f.open()), (vec![A, B], 0, 0));
        assert!(f.choose(A) && f.put(KeyId::KeyC));
        assert_eq!(f.places_of_selected(), [A, KeyId::KeyC], "it keeps its own");
        assert!(!f.put(KeyId::KeyC));
        assert_eq!(f.places_of_selected(), [A]);
    }

    #[test]
    fn a_segment_of_the_source_bar_selects_the_space_key_the_preset_uses() {
        macro_rules! wooting {
            ($name:literal) => {
                layout(include_str!(concat!(
                    "../../../../provider-wooting/layouts/wooting/",
                    $name,
                    ".json"
                )))
            };
        }
        let split = wooting!("60he-v2-ansi-split");
        // `wasd-focus`: painted as `Space` on an 80HE whose picture has only `Space.1..5`.
        let src = wooting!("80he-ansi");
        let layers = vec![paint([
            (KeyId::Space, Rgb::WHITE),
            (KeyId::KeyW, Rgb::WHITE),
        ])];
        let mut f = fit(layers, src, split.clone());
        assert!(f.res.missing.contains(&KeyId::Space));
        assert!(f.choose(KeyId::SpaceLed(2)), "a click on a segment");
        assert_eq!(f.selected(), Some(KeyId::Space));
        assert!(
            f.choose(KeyId::SpaceLed(4)) && f.selected().is_none(),
            "the same key again clears it"
        );

        // The preset painted the segments (a 60HE): the target sees one `Space`, so a segment selects it.
        let src = wooting!("60he-plus-ansi");
        let layers = vec![paint((1..=5).map(|n| (KeyId::SpaceLed(n), Rgb::WHITE)))];
        let mut f = fit(layers, src.clone(), split);
        assert_eq!(f.res.missing, BTreeSet::from([KeyId::Space]));
        assert!(f.choose(KeyId::SpaceLed(4)));
        assert_eq!(f.selected(), Some(KeyId::Space));
        // Onto a board that has the segments, a segment is its own key.
        let mut f = fit(
            vec![paint([(KeyId::SpaceLed(1), Rgb::WHITE)])],
            src.clone(),
            src,
        );
        assert!(f.choose(KeyId::SpaceLed(1)));
        assert_eq!(f.selected(), Some(KeyId::SpaceLed(1)));
        assert!(!f.choose(KeyId::SpaceLed(2)), "not painted");
    }

    #[test]
    fn mapping_a_dropped_key_brings_it_back() {
        let src = tiny(&[(A, 0.0)]);
        let dst = anchored(&[(KeyId::KeyC, 5.0)]);
        let mut f = fit(vec![paint([(A, Rgb::WHITE)])], src, dst);
        assert!(f.drop_key(A));
        assert_eq!(f.status(A), Status::Dropped);
        f.choose(A);
        assert!(f.places_of_selected().is_empty() && f.put(KeyId::KeyC));
        assert!(!f.is_dropped(A));
        assert_eq!(f.status(A), Status::Mapped(vec![KeyId::KeyC]));
    }

    #[test]
    fn a_name_match_is_never_unmapped_by_a_click() {
        let src = tiny(&[(A, 0.0), (B, 1.0)]);
        let dst = tiny(&[(A, 0.0), (KeyId::KeyC, 1.0)]);
        let mut f = fit(vec![paint([(A, Rgb::WHITE), (B, Rgb::BLACK)])], src, dst);
        f.choose(A);
        assert!(!f.put(A));
        assert_eq!(f.effective_map()[&A], A);
        // Only keys the target lacks can be dropped.
        assert!(!f.drop_key(A));
        assert!(f.drop_key(B));
    }

    #[test]
    fn leaving_out_and_taking_back() {
        let layers = vec![paint(
            [KeyId::F1, KeyId::F2, KeyId::ArrowUp, KeyId::Numpad1]
                .into_iter()
                .map(|k| (k, Rgb::WHITE)),
        )];
        // The target has none of them and no spot to suggest.
        let dst = anchored(&[(A, 9.0)]);
        let src = tiny(&[
            (KeyId::F1, 0.0),
            (KeyId::F2, 1.0),
            (KeyId::ArrowUp, 2.0),
            (KeyId::Numpad1, 3.0),
        ]);
        let mut f = fit(layers, src, dst);
        // "Leave out the rest" takes what is open, once.
        assert_eq!(f.drop_open(), 4);
        assert_eq!(f.drop_open(), 0);
        assert_eq!(f.outcome().dropped.len(), 4);
        // Delete, and the button for the chosen key.
        f.reset();
        assert!(f.choose(KeyId::ArrowUp));
        assert!(f.toggle_drop_selected());
        assert!(f.toggle_drop_selected(), "back again");
        assert!(!f.is_dropped(KeyId::ArrowUp));
        assert!(f.toggle_drop_selected());
        assert!(f.is_dropped(KeyId::ArrowUp));
    }

    #[test]
    fn place_them_for_me_takes_the_same_spot_then_the_nearest_free_key() {
        // F1 sits where Escape is on the target: the plan puts it there by itself.
        let src = tiny(&[(KeyId::F1, 0.0), (A, 1.0), (B, 2.0)]);
        let dst = tiny(&[(KeyId::Escape, 0.0), (A, 1.0), (B, 2.0), (KeyId::KeyC, 3.0)]);
        let layers = vec![paint([(KeyId::F1, Rgb::WHITE), (A, Rgb::BLACK)])];
        let mut f = fit(layers, src, dst);
        let there = Status::Suggested(vec![KeyId::Escape]);
        assert_eq!(f.status(KeyId::F1), there);
        assert!(!f.can_place_rest() && !f.is_changed());

        // Taken away by a click on the same target, then placed again.
        f.choose(KeyId::F1);
        assert!(!f.put(KeyId::Escape));
        assert_eq!(f.status(KeyId::F1), Status::Open);
        assert!(f.can_place_rest());
        f.place_rest();
        assert_eq!(f.status(KeyId::F1), there);
        assert!(!f.can_place_rest());

        // What was left out stays out, and what was placed by hand stays there.
        assert!(f.drop_key(KeyId::F1));
        assert!(!f.can_place_rest());
        assert!(f.toggle_drop_selected());
        assert!(f.put(B));
        f.place_rest();
        assert_eq!(f.status(KeyId::F1), Status::Mapped(vec![B]));

        // Its spot was given to another key: the nearest one that shows nothing of the preset is next.
        f.choose(A);
        assert!(f.put(B) && f.put(KeyId::Escape));
        assert_eq!(f.status(KeyId::F1), Status::Open);
        f.place_rest();
        assert_eq!(f.status(KeyId::F1), Status::Mapped(vec![KeyId::KeyC]));

        // Reset restores the first plan and clears what was chosen and left out.
        f.drop_key(KeyId::F1);
        f.reset();
        assert_eq!(f.selected(), None);
        assert_eq!(f.outcome().dropped.len(), 0);
        assert_eq!(f.status(KeyId::F1), there);
        assert!(!f.is_changed());
    }

    #[test]
    fn the_function_row_goes_onto_the_digits_of_a_small_board_and_no_key_goes_far() {
        let row = [KeyId::F1, KeyId::F5, KeyId::F12, KeyId::Numpad5];
        let layers = vec![paint(row.map(|k| (k, Rgb::WHITE)))];
        let mut f = fit(layers, two_he_iso(), sixty_ansi());
        assert_eq!(f.open(), 4);
        f.place_rest();
        let map = f.effective_map();
        assert_eq!(map.len(), 3, "each on its own key: {map:?}");
        for key in &row[..3] {
            let Status::Mapped(at) = f.status(*key) else {
                panic!("{key} has no place");
            };
            assert!(
                (sixty_ansi().key(at[0]).unwrap().rect[1]) < 1.0,
                "{key} on {at:?}"
            );
        }
        assert_eq!(f.status(KeyId::Numpad5), Status::Open, "nothing near it");
        assert!(!f.can_place_rest());
    }

    #[test]
    fn the_fill_switch_keeps_the_users_choices() {
        // A 60 % preset on a full board: Escape copies to Backquote and ShiftLeft to IntlBackslash.
        let (src, dst) = (sixty_ansi(), two_he_iso());
        let layers = vec![paint(
            [KeyId::Escape, KeyId::ShiftLeft, KeyId::KeyW]
                .into_iter()
                .map(|k| (k, Rgb::WHITE)),
        )];
        let mut f = fit(layers, src, dst);
        assert!(f.fill_new_keys(), "on by default");
        assert!(f.lacking() == 0 && f.has_new_keys());
        assert_eq!(f.res.fills.len(), 2);
        assert_eq!(f.effective_map().len(), 5);

        // The user puts W on Backquote, then switches fill off and on: the choice stays.
        f.choose(KeyId::KeyW);
        assert!(f.put(KeyId::Backquote));
        assert!(f.set_fill_new_keys(false));
        assert_eq!(f.effective_map()[&KeyId::Backquote], KeyId::KeyW);
        assert!(!f.effective_map().contains_key(&KeyId::IntlBackslash));
        assert!(f.set_fill_new_keys(true));
        assert_eq!(f.effective_map()[&KeyId::Backquote], KeyId::KeyW);
        assert_eq!(f.effective_map()[&KeyId::IntlBackslash], KeyId::ShiftLeft);
        assert!(!f.set_fill_new_keys(true), "no change");
    }

    #[test]
    fn another_keyboard_starts_over_and_the_one_left_keeps_its_edits() {
        let (full, sixty) = (two_he_iso(), sixty_ansi());
        let named = |name: &str, layout: &Layout| Target {
            name: name.into(),
            layout: layout.clone(),
        };
        let keys = [KeyId::F1, KeyId::F2, KeyId::KeyW].map(|k| (k, Rgb::WHITE));
        let targets = vec![named("Two HE", &full)];
        let mut f = Fit::new(vec![paint(keys)], full.clone(), targets, 0);
        assert_eq!(f.lacking(), 0, "the same board: nothing to place");
        f.choose(KeyId::KeyW);
        assert!(f.fit_to(named("60HE", &sixty)));
        assert_eq!((f.selected(), f.target().name.as_str()), (None, "60HE"));
        assert_eq!(f.lacking(), 2);
        assert!(!f.fit_to(named("60HE", &sixty)), "it is that one already");

        assert_eq!(f.drop_open(), 2);
        f.choose(KeyId::KeyW);
        assert!(f.put(KeyId::Digit1));
        assert!(f.set_fill_new_keys(false));

        // The other keyboard has its own plan.
        assert!(f.fit_to(named("Two HE", &full)));
        assert_eq!(f.selected(), None);
        assert!(!f.is_dropped(KeyId::F1) && f.fill_new_keys());
        assert_ne!(f.effective_map().get(&KeyId::Digit1), Some(&KeyId::KeyW));
        f.choose(KeyId::KeyW);
        assert!(f.put(KeyId::Digit2));

        // Back on the first one, the edits are there, and the other one keeps its own.
        assert!(f.fit_to(named("60HE", &sixty)));
        assert!(f.is_dropped(KeyId::F1) && f.is_dropped(KeyId::F2));
        assert_eq!(f.effective_map()[&KeyId::Digit1], KeyId::KeyW);
        assert!(!f.fill_new_keys());
        assert!(f.fit_to(named("Two HE", &full)));
        assert_eq!(f.effective_map()[&KeyId::Digit2], KeyId::KeyW);
    }

    #[test]
    fn a_removed_fill_stays_removed_when_the_switch_comes_back_on() {
        let (src, dst) = (sixty_ansi(), two_he_iso());
        let layers = vec![paint(
            [KeyId::Escape, KeyId::ShiftLeft]
                .into_iter()
                .map(|k| (k, Rgb::WHITE)),
        )];
        let mut f = fit(layers, src, dst);
        let copies = |f: &Fit| -> Vec<(KeyId, KeyId)> {
            let map = f.effective_map().into_iter();
            map.filter(|(target, source)| target != source).collect()
        };
        assert_eq!(copies(&f).len(), 2);
        // The user unmaps the copy on Backquote.
        f.choose(KeyId::Escape);
        assert!(!f.put(KeyId::Backquote));
        assert_eq!(copies(&f), [(KeyId::IntlBackslash, KeyId::ShiftLeft)]);
        assert!(f.set_fill_new_keys(false) && f.set_fill_new_keys(true));
        assert_eq!(copies(&f), [(KeyId::IntlBackslash, KeyId::ShiftLeft)]);
        // Reset brings the first plan back.
        f.reset();
        assert_eq!(copies(&f).len(), 2);
    }

    #[test]
    fn a_missing_key_counts_once_wherever_it_went() {
        let (src, dst) = (two_he_iso(), sixty_ansi());
        let keys = [KeyId::F1, KeyId::F2, KeyId::F3].map(|k| (k, Rgb::WHITE));
        let mut f = fit(vec![paint(keys)], src, dst);
        f.choose(KeyId::F1);
        f.put(KeyId::Digit1);
        f.put(KeyId::Digit2);
        f.drop_key(KeyId::F3);
        assert_eq!((f.lacking(), f.open()), (3, 1));
        assert_eq!(f.status(KeyId::F1), Status::Mapped(vec![KeyId::Digit2]));
    }

    #[test]
    fn use_is_blocked_over_the_paint_limit() {
        let wide = |n: u16| {
            let mut l = Layout::generic_grid(1, 1);
            l.keys = (0..n)
                .map(|i| led_core::KeyDef {
                    id: KeyId::Grid(i),
                    label: i.to_string(),
                    rect: [f32::from(i), 0.0, 1.0, 1.0],
                    matrix: (0, 0),
                })
                .collect();
            l.size = [f32::from(n), 1.0];
            l
        };
        // 256 keys painted on a board of 256; the target is another 256 numbered from 1000: all missing.
        let src = wide(MAX_PAINT_KEYS as u16);
        let mut dst = wide(MAX_PAINT_KEYS as u16);
        for (i, key) in dst.keys.iter_mut().enumerate() {
            key.id = KeyId::Grid(1000 + i as u16);
        }
        let layers = vec![paint(
            (0..MAX_PAINT_KEYS as u16).map(|i| (KeyId::Grid(i), Rgb::WHITE)),
        )];
        let mut f = fit(layers, src, dst);
        // The plan puts every key on the spot of the same position: 256 old keys kept + 256 new.
        assert_eq!(f.res.suggestions.len(), MAX_PAINT_KEYS);
        let err = f.result().unwrap_err();
        assert_eq!(err.to_string(), "Too many painted keys. Drop some.");
        // Dropping one key is not enough (the others still map).
        assert!(f.drop_key(KeyId::Grid(0)));
        assert!(f.is_blocked(), "255 kept + 255 mapped");
        // Nothing is open, all are placed, yet "Leave out the rest" takes them while Use is blocked.
        assert!(f.can_drop_open(true) && !f.can_drop_open(false));
        assert_eq!(f.drop_open(), MAX_PAINT_KEYS - 1);
        assert!(f.result().is_ok());
        assert!(!f.can_drop_open(false));
    }

    #[test]
    fn the_result_is_what_apply_map_makes_of_the_outcome() {
        let (src, dst) = (two_he_iso(), sixty_ansi());
        let layers = vec![paint(
            [KeyId::Backquote, KeyId::F1, KeyId::Numpad5]
                .into_iter()
                .map(|k| (k, Rgb::new(255, 0, 0))),
        )];
        let mut f = fit(layers.clone(), src, dst);
        f.choose(KeyId::F1);
        f.put(KeyId::Digit1);
        f.drop_key(KeyId::Numpad5);
        let out = f.outcome();
        assert_eq!(out.apply(&layers).unwrap(), f.result().unwrap());
        let keys = painted(&f.result().unwrap()[0]).clone();
        assert!(keys.contains_key(&KeyId::Digit1) && keys.contains_key(&KeyId::Escape));
        assert!(!keys.contains_key(&KeyId::Numpad5));
    }
}
