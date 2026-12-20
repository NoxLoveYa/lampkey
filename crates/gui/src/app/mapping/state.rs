//! The mapping window without Slint: the plan from `core::preset_map`, the user's edits to it, and what the window
//! says about them (`docs/PRESETS.md` §5). Every action is a method that changes the plan; the controller in
//! `mapping.rs` redraws after each one.
//!
//! The plan is a [`KeyMap`] (target ← source) and a set of dropped keys, exactly what `apply_map` takes. It starts as
//! `Resolution::initial_map()`; the user adds, replaces and removes pairs and drops keys. A dropped key keeps its pairs
//! (so Undo drop brings its suggestion back), but they count for nothing while it is dropped.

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

/// What the window hands back on Apply: feed it to `apply_map(layers, &map, &dropped)`.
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

/// The groups of the "Not on your keyboard" list. A key belongs to one by its id, not its place, so a key lands in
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
    pub const ALL: [Region; 5] = [
        Region::Function,
        Region::Navigation,
        Region::Arrows,
        Region::Numpad,
        Region::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Region::Function => "Function row",
            Region::Navigation => "Navigation",
            Region::Arrows => "Arrows",
            Region::Numpad => "Numpad",
            Region::Other => "Other keys",
        }
    }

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
    /// "Not mapped": it stays in the layers, harmless here and useful on another board.
    Open,
    /// Placed by the plan (same spot, or a fill) and not touched by the user.
    Suggested(Vec<KeyId>),
    /// Placed by the user.
    Mapped(Vec<KeyId>),
    Dropped,
}

/// What a click on a key of the target board did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// No source key is selected.
    Nothing,
    Mapped,
    Unmapped,
}

/// The numbers of the footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub same_name: usize,
    /// Missing keys placed on their spot.
    pub same_spot: usize,
    /// Pairs onto keys the source layout lacks.
    pub copied: usize,
    /// Missing keys the user placed.
    pub mine: usize,
    pub dropped: usize,
    /// Missing keys left as they are ("kept, unused here").
    pub kept: usize,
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

    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    pub fn current(&self) -> usize {
        self.current
    }

    pub fn target(&self) -> &Target {
        &self.targets[self.current]
    }

    pub fn resolution(&self) -> &Resolution {
        &self.res
    }

    pub fn used(&self) -> &BTreeSet<KeyId> {
        &self.used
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

    /// True when used keys are missing on the target: the window lists them. Otherwise it lists the new keys.
    pub fn lists_missing(&self) -> bool {
        !self.res.missing.is_empty()
    }

    /// The first plan again, nothing selected, nothing dropped.
    pub fn reset(&mut self) {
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
    pub fn set_target(&mut self, index: usize) -> bool {
        if index >= self.targets.len() || index == self.current {
            return false;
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
            None => {
                self.fill = ResolveOptions::default().fill_new_keys;
                self.reset();
            }
        }
        true
    }

    /// The "Fill new keys" switch. The plan keeps the user's edits: only the fill pairs change, a target the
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
    fn targets_of(&self, key: KeyId) -> Vec<KeyId> {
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

    /// The spot the plan names for `key` when it is not applied now (the user unmapped or replaced it).
    pub fn pending_suggestion(&self, key: KeyId) -> Option<KeyId> {
        let target = *self.res.suggestions.get(&key)?;
        (!self.dropped.contains(&key) && self.map.get(&target) != Some(&key)).then_some(target)
    }

    /// Missing keys grouped by [`Region`], each group in the source layout's order (keys the source lacks last).
    pub fn groups(&self) -> Vec<(Region, Vec<KeyId>)> {
        let mut missing: Vec<KeyId> = self
            .source
            .keys
            .iter()
            .map(|k| k.id)
            .filter(|k| self.res.missing.contains(k))
            .collect();
        missing.extend(
            self.res
                .missing
                .iter()
                .filter(|k| self.source.key(**k).is_none()),
        );
        Region::ALL
            .iter()
            .filter_map(|&region| {
                let keys: Vec<KeyId> = missing
                    .iter()
                    .copied()
                    .filter(|&k| Region::of(k) == region)
                    .collect();
                (!keys.is_empty()).then_some((region, keys))
            })
            .collect()
    }

    /// Selects a painted key of the source board; the same key again clears it. False for a key the preset does not paint.
    /// A segment of a bar the preset paints as `Space` (or that is missing as `Space`) selects that `Space`.
    pub fn select(&mut self, key: KeyId) -> bool {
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

    /// A click on `target` of the target board. With a source key selected: the pair is made (replacing what the
    /// target had), or removed when it is already there. A key that is on both boards under its own name is never
    /// unmapped: that pair is the plan.
    pub fn click_target(&mut self, target: KeyId) -> Click {
        let Some(source) = self.selected else {
            return Click::Nothing;
        };
        if self.map.get(&target) == Some(&source) && !self.dropped.contains(&source) {
            if self.res.same_name.contains(&target) && target == source {
                return Click::Nothing;
            }
            self.map.remove(&target);
            self.removed_fills.insert(target);
            return Click::Unmapped;
        }
        self.dropped.remove(&source);
        self.removed_fills.remove(&target);
        self.map.insert(target, source);
        Click::Mapped
    }

    /// Drops a key the target lacks. Keys the target has are never dropped by the window.
    pub fn drop_key(&mut self, key: KeyId) -> bool {
        self.res.missing.contains(&key) && self.dropped.insert(key)
    }

    pub fn undrop_key(&mut self, key: KeyId) -> bool {
        self.dropped.remove(&key)
    }

    /// Delete on the selected key.
    pub fn drop_selected(&mut self) -> bool {
        self.selected.is_some_and(|key| self.drop_key(key))
    }

    /// The selected key's Drop button: Undo drop when it is dropped already.
    pub fn toggle_drop_selected(&mut self) -> bool {
        match self.selected {
            Some(key) if self.dropped.contains(&key) => self.undrop_key(key),
            Some(key) => self.drop_key(key),
            None => false,
        }
    }

    /// True when Apply is blocked: the window then lets "drop all" take placed keys too, as they count too.
    pub fn is_blocked(&self) -> bool {
        self.result().is_err()
    }

    /// The missing keys a drop-all takes: those that are `Open`, or while Apply is `blocked` every one not
    /// dropped yet.
    fn droppable(&self, blocked: bool) -> impl Iterator<Item = KeyId> + '_ {
        self.res.missing.iter().copied().filter(move |&k| {
            (blocked && !self.dropped.contains(&k)) || self.status(k) == Status::Open
        })
    }

    /// "Drop all not mapped": the keys that are `Open` (all not dropped while Apply is blocked). Returns how many.
    pub fn drop_open(&mut self) -> usize {
        self.drop_where(|_| true)
    }

    /// True when "Drop all not mapped" has a key to take.
    pub fn can_drop_open(&self, blocked: bool) -> bool {
        self.droppable(blocked).next().is_some()
    }

    fn drop_where(&mut self, keep: impl Fn(KeyId) -> bool) -> usize {
        let keys: Vec<KeyId> = self
            .droppable(self.is_blocked())
            .filter(|&k| keep(k))
            .collect();
        self.dropped.extend(&keys);
        keys.len()
    }

    /// A group's button: drops its keys that are `Open` (all not dropped while Apply is blocked), or brings all
    /// of them back when every key is dropped.
    pub fn toggle_drop_region(&mut self, region: Region) -> usize {
        let keys: Vec<KeyId> = self
            .res
            .missing
            .iter()
            .copied()
            .filter(|&k| Region::of(k) == region)
            .collect();
        if !keys.is_empty() && keys.iter().all(|k| self.dropped.contains(k)) {
            keys.iter().filter(|k| self.dropped.remove(k)).count()
        } else {
            self.drop_where(|k| Region::of(k) == region)
        }
    }

    /// True when every missing key of the group is dropped (its button reads "Undo drop").
    pub fn region_dropped(&self, region: Region) -> bool {
        let mut keys = self
            .res
            .missing
            .iter()
            .filter(|&&k| Region::of(k) == region)
            .peekable();
        keys.peek().is_some() && keys.all(|k| self.dropped.contains(k))
    }

    /// True when the group has a key its button can still drop.
    pub fn region_can_drop(&self, region: Region, blocked: bool) -> bool {
        self.droppable(blocked).any(|k| Region::of(k) == region)
    }

    /// Takes the plan's spot for `key` (the user had unmapped it, or put another key there).
    pub fn accept(&mut self, key: KeyId) -> bool {
        let Some(&target) = self.res.suggestions.get(&key) else {
            return false;
        };
        let was_dropped = self.dropped.remove(&key);
        let changed = self.map.insert(target, key) != Some(key);
        changed || was_dropped
    }

    /// "Accept all suggestions": every suggestion that is not applied now. Returns how many.
    pub fn accept_all(&mut self) -> usize {
        let keys: Vec<KeyId> = self.res.suggestions.keys().copied().collect();
        let mut n = 0;
        for key in keys {
            if self.pending_suggestion(key).is_some() && self.accept(key) {
                n += 1;
            }
        }
        n
    }

    pub fn has_pending_suggestions(&self) -> bool {
        self.res
            .suggestions
            .keys()
            .any(|&k| self.pending_suggestion(k).is_some())
    }

    /// The pairs onto keys the source layout lacks (the "Copied" list), in target key order.
    pub fn copied(&self) -> Vec<(KeyId, KeyId)> {
        self.effective_map()
            .into_iter()
            .filter(|&(target, source)| target != source && self.res.new_keys.contains(&target))
            .collect()
    }

    /// The footer's numbers: each missing key counts once, by its status.
    pub fn counts(&self) -> Counts {
        let mut counts = Counts {
            same_name: self.res.same_name.len(),
            copied: self.copied().len(),
            ..Counts::default()
        };
        for &key in &self.res.missing {
            match self.status(key) {
                Status::Open => counts.kept += 1,
                Status::Suggested(_) => counts.same_spot += 1,
                Status::Mapped(_) => counts.mine += 1,
                Status::Dropped => counts.dropped += 1,
            }
        }
        counts
    }

    /// The layers on the target keyboard, or why Apply is blocked.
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
    fn a_click_maps_replaces_and_unmaps() {
        let src = tiny(&[(A, 0.0), (B, 1.0)]);
        // Nothing of the target sits where a source key does, so the plan suggests nothing.
        let dst = anchored(&[(KeyId::KeyC, 5.0), (KeyId::KeyD, 6.0), (KeyId::KeyE, 7.0)]);
        let layers = vec![paint([(A, Rgb::WHITE), (B, Rgb::BLACK)])];
        let mut f = fit(layers, src, dst);
        // Nothing selected: a click on the target does nothing.
        assert_eq!(f.click_target(KeyId::KeyE), Click::Nothing);

        assert!(f.select(A));
        assert_eq!(f.click_target(KeyId::KeyE), Click::Mapped);
        assert_eq!(f.effective_map()[&KeyId::KeyE], A);
        assert_eq!(f.status(A), Status::Mapped(vec![KeyId::KeyE]));
        // B replaces A on E.
        assert!(f.select(A) && f.select(B), "A again clears, then B");
        assert_eq!(f.selected(), Some(B));
        assert_eq!(f.click_target(KeyId::KeyE), Click::Mapped);
        assert_eq!(f.effective_map()[&KeyId::KeyE], B);
        assert_eq!(f.status(A), Status::Open, "A lost its place");
        // The same target again removes the pair.
        assert_eq!(f.click_target(KeyId::KeyE), Click::Unmapped);
        assert!(!f.effective_map().contains_key(&KeyId::KeyE));
        assert_eq!(f.status(B), Status::Open);
        // A key the preset does not paint is not selectable.
        assert!(!f.select(KeyId::KeyZ));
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
        assert!(f.resolution().missing.contains(&KeyId::Space));
        assert!(f.select(KeyId::SpaceLed(2)), "a click on a segment");
        assert_eq!(f.selected(), Some(KeyId::Space));
        assert!(
            f.select(KeyId::SpaceLed(4)) && f.selected().is_none(),
            "the same key again clears it"
        );

        // The preset painted the segments (a 60HE): the target sees one `Space`, so a segment selects it.
        let src = wooting!("60he-plus-ansi");
        let layers = vec![paint((1..=5).map(|n| (KeyId::SpaceLed(n), Rgb::WHITE)))];
        let mut f = fit(layers, src.clone(), split);
        assert_eq!(f.resolution().missing, BTreeSet::from([KeyId::Space]));
        assert!(f.select(KeyId::SpaceLed(4)));
        assert_eq!(f.selected(), Some(KeyId::Space));
        // Onto a board that has the segments, a segment is its own key.
        let mut f = fit(
            vec![paint([(KeyId::SpaceLed(1), Rgb::WHITE)])],
            src.clone(),
            src,
        );
        assert!(f.select(KeyId::SpaceLed(1)));
        assert_eq!(f.selected(), Some(KeyId::SpaceLed(1)));
        assert!(!f.select(KeyId::SpaceLed(2)), "not painted");
    }

    #[test]
    fn mapping_a_dropped_key_brings_it_back() {
        let src = tiny(&[(A, 0.0)]);
        let dst = anchored(&[(KeyId::KeyC, 5.0)]);
        let mut f = fit(vec![paint([(A, Rgb::WHITE)])], src, dst);
        assert!(f.drop_key(A));
        assert_eq!(f.status(A), Status::Dropped);
        f.select(A);
        assert_eq!(f.click_target(KeyId::KeyC), Click::Mapped);
        assert!(!f.is_dropped(A));
        assert_eq!(f.status(A), Status::Mapped(vec![KeyId::KeyC]));
    }

    #[test]
    fn a_name_match_is_never_unmapped_by_a_click() {
        let src = tiny(&[(A, 0.0), (B, 1.0)]);
        let dst = tiny(&[(A, 0.0), (KeyId::KeyC, 1.0)]);
        let mut f = fit(vec![paint([(A, Rgb::WHITE), (B, Rgb::BLACK)])], src, dst);
        f.select(A);
        assert_eq!(f.click_target(A), Click::Nothing);
        assert_eq!(f.effective_map()[&A], A);
        // Only keys the target lacks can be dropped.
        assert!(!f.drop_key(A));
        assert!(f.drop_key(B));
    }

    #[test]
    fn drop_undo_and_group_buttons() {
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
        let groups = f.groups();
        assert_eq!(
            groups
                .iter()
                .map(|(r, k)| (*r, k.len()))
                .collect::<Vec<_>>(),
            [
                (Region::Function, 2),
                (Region::Arrows, 1),
                (Region::Numpad, 1)
            ]
        );
        assert_eq!(f.toggle_drop_region(Region::Function), 2);
        assert!(f.region_dropped(Region::Function));
        assert!(!f.region_can_drop(Region::Function, false));
        // The button now reads Undo drop and brings both back.
        assert_eq!(f.toggle_drop_region(Region::Function), 2);
        assert!(!f.is_dropped(KeyId::F1));
        // Drop all not mapped drops what is open, once.
        assert_eq!(f.drop_open(), 4);
        assert_eq!(f.drop_open(), 0);
        assert_eq!(f.counts().dropped, 4);
        // Delete and the Drop button on the selected key.
        f.reset();
        assert!(f.select(KeyId::ArrowUp));
        assert!(f.drop_selected());
        assert!(f.toggle_drop_selected(), "Undo drop");
        assert!(!f.is_dropped(KeyId::ArrowUp));
        assert!(f.toggle_drop_selected());
        assert!(f.is_dropped(KeyId::ArrowUp));
    }

    #[test]
    fn accepting_a_suggestion_restores_its_pair() {
        // F1 sits where Escape is on the target: the plan suggests it.
        let src = tiny(&[(KeyId::F1, 0.0), (A, 1.0), (B, 2.0)]);
        let dst = tiny(&[(KeyId::Escape, 0.0), (A, 1.0), (B, 2.0)]);
        let layers = vec![paint([(KeyId::F1, Rgb::WHITE), (A, Rgb::BLACK)])];
        let mut f = fit(layers, src, dst);
        let r = f.resolution();
        assert_eq!(r.suggestions.get(&KeyId::F1), Some(&KeyId::Escape));
        assert_eq!(f.status(KeyId::F1), Status::Suggested(vec![KeyId::Escape]));
        assert!(!f.has_pending_suggestions());

        // Unmapped by a click on the same target, then accepted again.
        f.select(KeyId::F1);
        assert_eq!(f.click_target(KeyId::Escape), Click::Unmapped);
        assert_eq!(f.status(KeyId::F1), Status::Open);
        assert_eq!(f.pending_suggestion(KeyId::F1), Some(KeyId::Escape));
        assert!(f.has_pending_suggestions());
        assert_eq!(f.accept_all(), 1);
        assert_eq!(f.status(KeyId::F1), Status::Suggested(vec![KeyId::Escape]));
        assert_eq!(f.accept_all(), 0);

        // Dropped, then accepted: it is back.
        assert!(f.drop_key(KeyId::F1));
        assert!(f.accept(KeyId::F1));
        assert!(!f.is_dropped(KeyId::F1));
        // A user pair replaces the suggestion; accepting takes the spot back and the user's key loses it.
        f.select(A);
        assert_eq!(f.click_target(KeyId::Escape), Click::Mapped);
        assert_eq!(f.status(KeyId::F1), Status::Open);
        assert_eq!(f.counts().mine, 0, "A has its own name on the target");
        assert!(f.accept(KeyId::F1));
        assert_eq!(f.effective_map()[&KeyId::Escape], KeyId::F1);
        // Reset restores the first plan and clears selection and drops.
        f.drop_key(KeyId::F1);
        f.reset();
        assert_eq!(f.selected(), None);
        assert_eq!(f.outcome().dropped.len(), 0);
        assert_eq!(f.status(KeyId::F1), Status::Suggested(vec![KeyId::Escape]));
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
        assert!(!f.lists_missing());
        assert_eq!(f.resolution().fills.len(), 2);
        assert_eq!(f.effective_map().len(), 5);
        assert_eq!(f.counts().copied, 2);

        // The user puts W on Backquote, then switches fill off and on: the choice stays.
        f.select(KeyId::KeyW);
        assert_eq!(f.click_target(KeyId::Backquote), Click::Mapped);
        assert!(f.set_fill_new_keys(false));
        assert_eq!(f.effective_map()[&KeyId::Backquote], KeyId::KeyW);
        assert!(!f.effective_map().contains_key(&KeyId::IntlBackslash));
        assert_eq!(f.counts().copied, 1, "only the user\u{2019}s pair is left");
        assert!(f.set_fill_new_keys(true));
        assert_eq!(f.effective_map()[&KeyId::Backquote], KeyId::KeyW);
        assert_eq!(f.effective_map()[&KeyId::IntlBackslash], KeyId::ShiftLeft);
        assert!(!f.set_fill_new_keys(true), "no change");
    }

    #[test]
    fn another_target_starts_over() {
        let (full, sixty) = (two_he_iso(), sixty_ansi());
        let layers = vec![paint([(KeyId::F1, Rgb::WHITE), (KeyId::KeyW, Rgb::WHITE)])];
        let targets = vec![
            Target {
                name: "Two HE".into(),
                layout: full.clone(),
            },
            Target {
                name: "60HE".into(),
                layout: sixty,
            },
        ];
        let mut f = Fit::new(layers, full, targets, 0);
        assert!(!f.lists_missing(), "the same board: nothing to map");
        f.select(KeyId::KeyW);
        assert!(f.set_target(1));
        assert_eq!(f.selected(), None);
        assert_eq!(f.target().name, "60HE");
        assert!(f.lists_missing());
        assert_eq!(f.resolution().missing.len(), 1);
        assert!(!f.set_target(1));
        assert!(!f.set_target(9));
    }

    #[test]
    fn a_target_left_keeps_its_edits() {
        let (full, sixty) = (two_he_iso(), sixty_ansi());
        let layers = vec![paint(
            [KeyId::F1, KeyId::F2, KeyId::KeyW]
                .into_iter()
                .map(|k| (k, Rgb::WHITE)),
        )];
        let targets = vec![
            Target {
                name: "60HE".into(),
                layout: sixty.clone(),
            },
            Target {
                name: "60HE again".into(),
                layout: sixty,
            },
        ];
        let mut f = Fit::new(layers, full, targets, 0);
        assert_eq!(f.toggle_drop_region(Region::Function), 2);
        f.select(KeyId::KeyW);
        assert_eq!(f.click_target(KeyId::Digit1), Click::Mapped);
        assert!(f.set_fill_new_keys(false));

        // The other keyboard starts from its first plan.
        assert!(f.set_target(1));
        assert_eq!(f.selected(), None);
        assert!(!f.is_dropped(KeyId::F1) && f.fill_new_keys());
        assert_eq!(f.status(KeyId::F1), Status::Open);
        assert_ne!(f.effective_map().get(&KeyId::Digit1), Some(&KeyId::KeyW));
        assert!(f.drop_key(KeyId::F1));

        // Back on the first one, the edits are there, and the other one keeps its own.
        assert!(f.set_target(0));
        assert!(f.is_dropped(KeyId::F1) && f.is_dropped(KeyId::F2));
        assert_eq!(f.effective_map()[&KeyId::Digit1], KeyId::KeyW);
        assert!(!f.fill_new_keys());
        assert!(f.set_target(1));
        assert!(f.is_dropped(KeyId::F1) && !f.is_dropped(KeyId::F2));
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
        assert_eq!(f.copied().len(), 2);
        // The user unmaps the copy on Backquote.
        f.select(KeyId::Escape);
        assert_eq!(f.click_target(KeyId::Backquote), Click::Unmapped);
        assert_eq!(f.copied(), [(KeyId::IntlBackslash, KeyId::ShiftLeft)]);
        assert!(f.set_fill_new_keys(false) && f.set_fill_new_keys(true));
        assert_eq!(f.copied(), [(KeyId::IntlBackslash, KeyId::ShiftLeft)]);
        // Reset brings the first plan back.
        f.reset();
        assert_eq!(f.copied().len(), 2);
    }

    #[test]
    fn the_footer_counts_each_missing_key_once_and_copies_only_onto_new_keys() {
        // 60 % on full size: W onto E is a pair between keys both boards have, not a copy.
        let (src, dst) = (sixty_ansi(), two_he_iso());
        let layers = vec![paint(
            [KeyId::Escape, KeyId::ShiftLeft, KeyId::KeyW]
                .into_iter()
                .map(|k| (k, Rgb::WHITE)),
        )];
        let mut f = fit(layers, src, dst);
        assert_eq!(f.counts().copied, 2);
        f.select(KeyId::KeyW);
        assert_eq!(f.click_target(KeyId::KeyE), Click::Mapped);
        assert_eq!(f.counts().copied, 2);
        assert_eq!(f.copied().len(), 2);
        assert!(
            f.copied()
                .iter()
                .all(|(t, _)| f.resolution().new_keys.contains(t))
        );

        // Missing keys: one place by the plan and one by the user, still one key.
        let (src, dst) = (two_he_iso(), sixty_ansi());
        let layers = vec![paint(
            [KeyId::F1, KeyId::F2, KeyId::F3]
                .into_iter()
                .map(|k| (k, Rgb::WHITE)),
        )];
        let mut f = fit(layers, src, dst);
        f.select(KeyId::F1);
        f.click_target(KeyId::Digit1);
        f.click_target(KeyId::Digit2);
        f.drop_key(KeyId::F3);
        let c = f.counts();
        assert_eq!((c.mine, c.dropped, c.kept), (1, 1, 1));
        assert_eq!(c.mine + c.same_spot + c.dropped + c.kept, 3);
    }

    #[test]
    fn apply_is_blocked_over_the_paint_limit() {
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
        assert_eq!(f.resolution().suggestions.len(), MAX_PAINT_KEYS);
        let err = f.result().unwrap_err();
        assert_eq!(err.to_string(), "Too many painted keys. Drop some.");
        // Dropping one key is not enough (the others still map).
        assert!(f.drop_key(KeyId::Grid(0)));
        assert!(f.is_blocked(), "255 kept + 255 mapped");
        // Nothing is open, all are placed, yet "drop all" takes them while Apply is blocked.
        assert!(f.can_drop_open(true) && !f.can_drop_open(false));
        assert_eq!(f.drop_open(), MAX_PAINT_KEYS - 1);
        assert!(f.result().is_ok());
        assert!(!f.can_drop_open(false));

        // A group's button does the same.
        f.reset();
        assert!(f.is_blocked());
        assert!(f.region_can_drop(Region::Other, true) && !f.region_can_drop(Region::Other, false));
        assert_eq!(f.toggle_drop_region(Region::Other), MAX_PAINT_KEYS);
        assert!(f.result().is_ok() && f.region_dropped(Region::Other));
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
        f.select(KeyId::F1);
        f.click_target(KeyId::Digit1);
        f.drop_key(KeyId::Numpad5);
        let out = f.outcome();
        assert_eq!(out.apply(&layers).unwrap(), f.result().unwrap());
        let keys = painted(&f.result().unwrap()[0]).clone();
        assert!(keys.contains_key(&KeyId::Digit1) && keys.contains_key(&KeyId::Escape));
        assert!(!keys.contains_key(&KeyId::Numpad5));
    }
}
