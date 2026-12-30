//! Key mapping: fitting the Paint keys and masks of a preset to another keyboard
//! (`docs/PRESETS.md` §5). Pure: layouts and layers in, a plan or new layers out.
//!
//! Only Paint keys and masks name keys; every other effect is layout-independent and needs
//! nothing. [`resolve`] makes the plan the mapping window starts from, the user edits it, and
//! [`apply_map`] rewrites the layers.
//!
//! A [`KeyMap`] is *target ← source*: one source key may feed several target keys, each target
//! key has at most one source.
//!
//! ```text
//! used keys ──resolve(source layout, target layout)──▶ Resolution
//! Resolution::initial_map() + the user's edits ──▶ KeyMap, dropped
//! apply_map(layers, KeyMap, dropped) ──▶ layers for the target
//! ```

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::{
    color::lookup_color,
    effect::{EffectSpec, Layer, LayerError},
    key::{KeyId, in_set},
    layout::{KeyDef, Layout},
};

/// Target key ← source key.
pub type KeyMap = BTreeMap<KeyId, KeyId>;

/// How far (key units) a projected centre may lie outside a target key's rect and still count as
/// "in the same spot" for [`Resolution::suggestions`].
pub const SPOT_TOLERANCE: f32 = 0.1;

/// Two distances closer than this (key units) are a tie.
const TIE: f32 = 1e-3;

/// With fewer common keys than this, the offset comes from the layouts' top-left corners.
const MIN_COMMON_KEYS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolveOptions {
    /// The "Fill new keys" switch (default on): target keys the source layout lacks copy the colour
    /// of the used source key in the same spot.
    pub fill_new_keys: bool,
}

impl Default for ResolveOptions {
    fn default() -> Self {
        Self {
            fill_new_keys: true,
        }
    }
}

/// The plan of [`resolve`]: what maps by itself, what the algorithm suggests, what is left.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolution {
    /// `[dx, dy]`: how far the source layout's keys move to land on the target's (key units).
    pub offset: [f32; 2],
    /// Used keys the target has: they map to themselves.
    pub same_name: BTreeSet<KeyId>,
    /// Used keys the target lacks ("Not on your keyboard"). The mapping window opens only when
    /// [`Resolution::unmapped`] is not empty (`docs/PRESETS.md` §5.1): keys with a suggestion or a fill are applied
    /// without asking.
    pub missing: BTreeSet<KeyId>,
    /// Source key → target key, for missing keys whose spot holds a free target key ("same spot").
    /// Never two sources on one target.
    pub suggestions: BTreeMap<KeyId, KeyId>,
    /// Target key ← source key, for target keys the source layout lacks (empty when the option is off).
    pub fills: KeyMap,
    /// Target keys the source layout lacks, in target layout order ("New keys on your keyboard").
    pub new_keys: Vec<KeyId>,
}

impl Resolution {
    /// Missing keys that neither have a suggestion nor feed a fill ("Not mapped"). They stay in the
    /// layers unless the user drops them. With fills off, a missing `Space` on a split board is here.
    /// The mapping window opens when this is not empty.
    pub fn unmapped(&self) -> impl Iterator<Item = KeyId> + '_ {
        let fed: BTreeSet<KeyId> = self.fills.values().copied().collect();
        self.missing
            .iter()
            .copied()
            .filter(move |key| !self.suggestions.contains_key(key) && !fed.contains(key))
    }

    /// The map before the user edits it: same names, suggestions and fills.
    pub fn initial_map(&self) -> KeyMap {
        let mut map: KeyMap = self.same_name.iter().map(|&key| (key, key)).collect();
        map.extend(
            self.suggestions
                .iter()
                .map(|(&source, &target)| (target, source)),
        );
        map.extend(self.fills.iter().map(|(&target, &source)| (target, source)));
        map
    }
}

/// Plans how the `used` keys of a preset made on `source` land on `target` (`docs/PRESETS.md` §5.2).
///
/// 1. Used keys the target has map to themselves.
/// 2. The offset is the median of (target centre − source centre) over the keys both layouts have
///    (the layouts' top-left corners when fewer than 3). No scaling.
/// 3. Each missing used key is projected by the offset; the free target key whose rect contains
///    the point (with [`SPOT_TOLERANCE`]) becomes its suggestion. Free: not a same-name target
///    and not another suggestion's target. Where several sources compete, the nearest centre wins.
/// 4. With `fill_new_keys`, each target key the source layout lacks (and no suggestion took; a light that a bar of slots lacks counts) takes the
///    used source key whose rect contains its back-projected centre: `IntlBackslash` ← `ShiftLeft`,
///    `SpaceLeft` and `SpaceRight` ← `Space`, `Backquote` ← `Escape` on 60 % → full-size. A `Space.n`
///    slot under no used source key takes the nearest used `SpaceLeft` / `SpaceRight` (tie: left).
/// 5. The rest stay in [`Resolution::unmapped`].
///
/// A used key that is not in `source` has no spot: it can only match by name. The vendor keys
/// (`Vendor1` to `Vendor4`: mode and profile buttons, placed differently on every board) match by
/// name only, never by spot, so a split space bar does not light a mode button.
pub fn resolve(
    source: &Layout,
    target: &Layout,
    used: &BTreeSet<KeyId>,
    options: ResolveOptions,
) -> Resolution {
    // A segmented space bar is also one `Space` key here: a preset made on it may paint `Space`.
    let whole_space = whole_space(source);
    let mut src: HashMap<KeyId, &KeyDef> = source.keys.iter().map(|k| (k.id, k)).collect();
    if let Some(space) = &whole_space {
        src.insert(KeyId::Space, space);
    }
    let tgt: HashMap<KeyId, &KeyDef> = target.keys.iter().map(|k| (k.id, k)).collect();

    // A target with no space bar LED of that kind (a split bar) sees `Space.n` as the one key `Space`
    // (`apply_map` reads it as the average of the segments), so the whole bar maps once.
    let folded: BTreeSet<KeyId>;
    let used = if target.covers(KeyId::Space) {
        used
    } else {
        folded = used.iter().map(|key| key.base()).collect();
        &folded
    };

    // `covers`: `Space` onto a bar of slots, and `Space.n` onto a one-LED bar, need no mapping.
    let (same_name, missing): (BTreeSet<KeyId>, BTreeSet<KeyId>) =
        used.iter().partition(|key| target.covers(**key));
    let offset = offset(source, target, &tgt);

    // Suggestions: nearest pairs first, so the result does not depend on the order of the keys.
    // A covered key takes the target slots that show it: `Space` takes every light of a segmented bar, and
    // `Space.n` takes the one `Space` key.
    let mut taken: HashSet<KeyId> = same_name
        .iter()
        .flat_map(|&key| {
            let one = (key.base() == KeyId::Space).then_some(KeyId::Space);
            target.slots(key).map(|i| target.keys[i].id).chain(one)
        })
        .collect();
    let mut candidates = Vec::new();
    for &key in missing.iter().filter(|k| !is_vendor(**k)) {
        let Some(def) = src.get(&key) else { continue };
        let spot = shift(centre(def), offset);
        for t in target
            .keys
            .iter()
            .filter(|t| !is_vendor(t.id) && !taken.contains(&t.id))
        {
            if contains(t.rect, spot, SPOT_TOLERANCE) {
                candidates.push((distance(spot, centre(t)), key, t.id));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut suggestions = BTreeMap::new();
    for (_, key, target_key) in candidates {
        if !suggestions.contains_key(&key) && taken.insert(target_key) {
            suggestions.insert(key, target_key);
        }
    }

    // A light the source bar lacks (`Space.3` on a bar of four) is new as well, else it stays dark under a bar
    // painted light by light.
    let segmented = source.space_lights().next().is_some();
    let new_keys: Vec<KeyId> = target
        .keys
        .iter()
        .map(|k| k.id)
        .filter(|&id| {
            !source.covers(id) || (segmented && id.is_space_led() && source.key(id).is_none())
        })
        .collect();

    let mut fills = KeyMap::new();
    if options.fill_new_keys {
        let sources: Vec<&KeyDef> = used
            .iter()
            .filter(|key| !is_vendor(**key))
            .filter_map(|key| src.get(key).copied())
            .collect();
        for &new_key in new_keys
            .iter()
            .filter(|k| !taken.contains(k) && !is_vendor(**k))
        {
            let spot = shift(centre(tgt[&new_key]), [-offset[0], -offset[1]]);
            let best = sources
                .iter()
                .filter(|s| contains(s.rect, spot, 0.0))
                .min_by(|a, b| {
                    distance(spot, centre(a))
                        .total_cmp(&distance(spot, centre(b)))
                        .then(a.id.cmp(&b.id))
                });
            if let Some(best) = best {
                fills.insert(new_key, best.id);
            } else if new_key.is_space_led() {
                // A slot under no half (the middle one, over the mode key) takes the nearest half.
                let nearest = sources
                    .iter()
                    .filter(|s| matches!(s.id, KeyId::SpaceLeft | KeyId::SpaceRight))
                    .map(|s| (distance(spot, centre(s)), s.id))
                    .reduce(|a, b| if b.0 + TIE < a.0 { b } else { a });
                fills.extend(nearest.map(|(_, id)| (new_key, id)));
            }
        }
    }

    Resolution {
        offset,
        same_name,
        missing,
        suggestions,
        fills,
        new_keys,
    }
}

/// Why [`apply_map`] refused the result: it is checked with `Layer::validate`, layer by layer.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MapError {
    /// Blocks Apply in the mapping window. `layer` is the index in the list given to [`apply_map`].
    #[error("Too many painted keys. Drop some.")]
    PaintKeys { layer: usize },
    #[error("Too many masked keys. Drop some.")]
    MaskKeys { layer: usize },
    #[error("layer {}: {source}", .layer + 1)]
    Layer {
        layer: usize,
        #[source]
        source: LayerError,
    },
}

/// Rewrites the Paint keys and masks of `layers` for a target keyboard. Pure; the input is untouched.
///
/// Each layer keeps its own keys minus `dropped` (unmatched keys stay: harmless on this board and
/// useful on another), then every pair *target ← source* of `map` copies the source key's colour
/// (Paint) or membership (mask) to the target key, reading from the layer as it was given, so pairs
/// do not chain. A pair whose source is in `dropped` does nothing; a layer that lacks the source key
/// is left as it is at the target key. Layers without Paint keys or a mask are returned unchanged.
///
/// Then each layer is checked with `Layer::validate`: more than 256 keys gives [`MapError::PaintKeys`]
/// or [`MapError::MaskKeys`].
pub fn apply_map(
    layers: &[Layer],
    map: &KeyMap,
    dropped: &BTreeSet<KeyId>,
) -> Result<Vec<Layer>, MapError> {
    let mut out = Vec::with_capacity(layers.len());
    for (index, layer) in layers.iter().enumerate() {
        let mut mapped = layer.clone();
        let pairs = || map.iter().filter(|(_, source)| !dropped.contains(*source));
        if let (EffectSpec::Paint { keys: from }, EffectSpec::Paint { keys: to }) =
            (&layer.effect, &mut mapped.effect)
        {
            to.retain(|key, _| !dropped.contains(key));
            for (&target, source) in pairs() {
                // `Space` also reads the average of the `Space.n` (a bar painted per segment onto a split bar).
                if let Some(color) = lookup_color(from, *source) {
                    to.insert(target, color);
                }
            }
        }
        if let (Some(from), Some(to)) = (&layer.mask, &mut mapped.mask) {
            to.retain(|key| !dropped.contains(key));
            for (&target, source) in pairs() {
                if in_set(from, *source) {
                    to.insert(target);
                }
            }
        }
        mapped.validate().map_err(|source| match source {
            LayerError::PaintKeys(_) => MapError::PaintKeys { layer: index },
            LayerError::MaskKeys(_) => MapError::MaskKeys { layer: index },
            source => MapError::Layer {
                layer: index,
                source,
            },
        })?;
        out.push(mapped);
    }
    Ok(out)
}

/// The `Space` key of a layout with a segmented bar: the union of its slots' rects, else `None`.
fn whole_space(layout: &Layout) -> Option<KeyDef> {
    let slots: Vec<&KeyDef> = layout
        .slots(KeyId::Space)
        .map(|i| &layout.keys[i])
        .collect();
    let first = slots.first().filter(|k| k.id != KeyId::Space)?;
    let edge = |pick: fn(f32, f32) -> f32, side: fn(&KeyDef) -> f32| {
        slots.iter().map(|k| side(k)).reduce(pick).unwrap_or(0.0)
    };
    let (x0, y0) = (edge(f32::min, |k| k.rect[0]), edge(f32::min, |k| k.rect[1]));
    let x1 = edge(f32::max, |k| k.rect[0] + k.rect[2]);
    let y1 = edge(f32::max, |k| k.rect[1] + k.rect[3]);
    Some(KeyDef {
        id: KeyId::Space,
        label: "Space".into(),
        rect: [x0, y0, x1 - x0, y1 - y0],
        matrix: first.matrix,
    })
}

fn is_vendor(key: KeyId) -> bool {
    matches!(
        key,
        KeyId::Vendor1 | KeyId::Vendor2 | KeyId::Vendor3 | KeyId::Vendor4
    )
}

fn centre(key: &KeyDef) -> [f32; 2] {
    let [x, y, w, h] = key.rect;
    [x + w / 2.0, y + h / 2.0]
}

fn shift(point: [f32; 2], by: [f32; 2]) -> [f32; 2] {
    [point[0] + by[0], point[1] + by[1]]
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn contains(rect: [f32; 4], point: [f32; 2], tolerance: f32) -> bool {
    let [x, y, w, h] = rect;
    (x - tolerance..=x + w + tolerance).contains(&point[0])
        && (y - tolerance..=y + h + tolerance).contains(&point[1])
}

/// Median of an even-sized list is the mean of the middle two. `values` must not be empty.
fn median(mut values: Vec<f32>) -> f32 {
    values.sort_by(f32::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

/// Step 2: how far the source moves to land on the target.
fn offset(source: &Layout, target: &Layout, tgt: &HashMap<KeyId, &KeyDef>) -> [f32; 2] {
    let moves: Vec<[f32; 2]> = source
        .keys
        .iter()
        .filter_map(|key| {
            let (from, to) = (centre(key), centre(tgt.get(&key.id)?));
            Some([to[0] - from[0], to[1] - from[1]])
        })
        .collect();
    if moves.len() >= MIN_COMMON_KEYS {
        return [
            median(moves.iter().map(|m| m[0]).collect()),
            median(moves.iter().map(|m| m[1]).collect()),
        ];
    }
    let (from, to) = (top_left(source), top_left(target));
    [to[0] - from[0], to[1] - from[1]]
}

/// Top-left corner of the box around all keys (`[0, 0]` for a layout without keys).
fn top_left(layout: &Layout) -> [f32; 2] {
    layout
        .keys
        .iter()
        .map(|k| [k.rect[0], k.rect[1]])
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])
        .unwrap_or([0.0, 0.0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{color::Rgb, effect::MAX_PAINT_KEYS, layout::LayoutVariant};

    /// A layout file of the Wooting provider (core does not depend on that crate).
    macro_rules! layout {
        ($name:literal) => {
            Layout::from_json(include_str!(concat!(
                "../../provider-wooting/layouts/wooting/",
                $name,
                ".json"
            )))
            .unwrap()
        };
    }

    const YELLOW: Rgb = Rgb::new(255, 210, 63);

    fn set(keys: &[KeyId]) -> BTreeSet<KeyId> {
        keys.iter().copied().collect()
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

    const WASD: [KeyId; 4] = [KeyId::KeyW, KeyId::KeyA, KeyId::KeyS, KeyId::KeyD];
    const FROW: [KeyId; 12] = [
        KeyId::F1,
        KeyId::F2,
        KeyId::F3,
        KeyId::F4,
        KeyId::F5,
        KeyId::F6,
        KeyId::F7,
        KeyId::F8,
        KeyId::F9,
        KeyId::F10,
        KeyId::F11,
        KeyId::F12,
    ];
    const NAV: [KeyId; 9] = [
        KeyId::PrintScreen,
        KeyId::ScrollLock,
        KeyId::Pause,
        KeyId::Insert,
        KeyId::Home,
        KeyId::PageUp,
        KeyId::Delete,
        KeyId::End,
        KeyId::PageDown,
    ];
    const ARROWS: [KeyId; 4] = [
        KeyId::ArrowUp,
        KeyId::ArrowLeft,
        KeyId::ArrowDown,
        KeyId::ArrowRight,
    ];
    const NUMPAD: [KeyId; 17] = [
        KeyId::NumLock,
        KeyId::NumpadDivide,
        KeyId::NumpadMultiply,
        KeyId::NumpadSubtract,
        KeyId::Numpad7,
        KeyId::Numpad8,
        KeyId::Numpad9,
        KeyId::NumpadAdd,
        KeyId::Numpad4,
        KeyId::Numpad5,
        KeyId::Numpad6,
        KeyId::Numpad1,
        KeyId::Numpad2,
        KeyId::Numpad3,
        KeyId::NumpadEnter,
        KeyId::Numpad0,
        KeyId::NumpadDecimal,
    ];

    /// "Synthwave grid" of `mockup/presets.html`: made on a full-size ISO board, 48 painted keys.
    fn synthwave() -> Vec<Layer> {
        let colors =
            |keys: &[KeyId], color: Rgb| keys.iter().map(|&k| (k, color)).collect::<Vec<_>>();
        let mut keys = Vec::new();
        for (i, key) in FROW.iter().enumerate() {
            keys.push((*key, Rgb::new(255 - 20 * i as u8, 0, 200)));
        }
        keys.extend(colors(&NAV, Rgb::new(255, 47, 208)));
        keys.extend(colors(&ARROWS, Rgb::new(0, 229, 255)));
        keys.extend(colors(&NUMPAD, Rgb::new(155, 92, 255)));
        keys.extend(colors(&[KeyId::Backquote, KeyId::IntlBackslash], YELLOW));
        keys.extend(colors(&WASD, Rgb::new(0, 229, 255)));
        vec![
            paint(keys),
            Layer::new(EffectSpec::default_for(crate::EffectKind::Wave)),
        ]
    }

    fn used_of(layers: &[Layer]) -> BTreeSet<KeyId> {
        crate::preset::used_keys(layers)
    }

    #[test]
    fn full_size_iso_to_60_ansi_gives_the_counts_of_the_mockup() {
        let (src, dst) = (layout!("two-he-iso"), layout!("60he-ansi"));
        let layers = synthwave();
        let used = used_of(&layers);
        assert_eq!(used.len(), 48);
        let r = resolve(&src, &dst, &used, ResolveOptions::default());

        assert!(!r.missing.is_empty());
        assert_eq!(r.offset, [0.0, -1.3]);
        assert_eq!(r.same_name, set(&WASD), "4 same name");
        assert_eq!(r.missing.len(), 44, "Not on your keyboard · 44");
        assert_eq!(
            r.suggestions,
            BTreeMap::from([
                (KeyId::Backquote, KeyId::Escape),
                (KeyId::IntlBackslash, KeyId::ShiftLeft)
            ]),
            "2 same spot"
        );
        assert!(
            r.fills.is_empty() && r.new_keys.is_empty(),
            "60 % has no new keys"
        );
        assert_eq!(r.unmapped().count(), 42);

        // The mockup's decisions: numpad dropped, F1 mapped to 1 by the user.
        let dropped = set(&NUMPAD);
        let mut map = r.initial_map();
        map.insert(KeyId::Digit1, KeyId::F1);
        let mine = 1;
        let kept = r.unmapped().count() - dropped.len() - mine;
        assert_eq!((dropped.len(), kept), (17, 24), "17 dropped · 24 kept");

        let out = apply_map(&layers, &map, &dropped).unwrap();
        let keys = painted(&out[0]);
        // 48 - 17 dropped = 31 kept, plus Escape, ShiftLeft and Digit1 as new targets.
        assert_eq!(keys.len(), 34);
        assert_eq!(keys[&KeyId::Escape], YELLOW);
        assert_eq!(keys[&KeyId::ShiftLeft], YELLOW);
        assert_eq!(keys[&KeyId::Digit1], painted(&layers[0])[&KeyId::F1]);
        assert!(NUMPAD.iter().all(|k| !keys.contains_key(k)));
        // Unmapped keys the user kept stay, harmless on this board.
        assert!(keys.contains_key(&KeyId::F2) && keys.contains_key(&KeyId::Backquote));
        // The wave layer is untouched.
        assert_eq!(out[1], layers[1]);
    }

    #[test]
    fn a_60_ansi_preset_on_full_size_iso_fills_the_new_keys_as_in_the_mockup() {
        let (src, dst) = (layout!("60he-ansi"), layout!("two-he-iso"));
        let used = set(&[
            KeyId::Escape,
            KeyId::Digit1,
            KeyId::Digit2,
            KeyId::Digit3,
            KeyId::Digit4,
            KeyId::Digit5,
            KeyId::KeyW,
            KeyId::KeyA,
            KeyId::KeyS,
            KeyId::KeyD,
            KeyId::ShiftLeft,
            KeyId::ControlLeft,
            KeyId::Space,
        ]);
        let r = resolve(&src, &dst, &used, ResolveOptions::default());
        assert!(
            r.missing.is_empty(),
            "nothing is missing: the window stays closed"
        );
        assert_eq!(r.same_name.len(), 13, "13 same name");
        assert_eq!(r.offset, [0.0, 1.3]);
        assert_eq!(
            r.fills,
            KeyMap::from([
                (KeyId::Backquote, KeyId::Escape),
                (KeyId::IntlBackslash, KeyId::ShiftLeft)
            ]),
            "2 copied to new keys"
        );
        assert_eq!(r.new_keys.len(), 48, "New keys on your keyboard · 48");
        // The 60 % space bar is 4 slots, and the full-size one key: the 3 extra slots are not new keys.
        assert_eq!(dst.keys.len() + 3 - src.keys.len(), 48);

        // Fill off: nothing is copied.
        let off = resolve(
            &src,
            &dst,
            &used,
            ResolveOptions {
                fill_new_keys: false,
            },
        );
        assert!(off.fills.is_empty());
        assert_eq!(off.new_keys.len(), 48);

        // The filled map paints the two new keys.
        let layers = [paint(used.iter().map(|&k| (k, Rgb::WHITE)))];
        let out = apply_map(&layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        assert_eq!(painted(&out[0]).len(), 15);
        let out = apply_map(&layers, &off.initial_map(), &BTreeSet::new()).unwrap();
        assert_eq!(painted(&out[0]).len(), 13);
    }

    #[test]
    fn every_60_percent_key_exists_on_the_full_size_board() {
        let (full, sixty) = (layout!("two-he-iso"), layout!("60he-ansi"));
        // Every 60 % key exists on the full-size board, so no key of a 60 % preset is missing.
        let used = set(&sixty.keys.iter().map(|k| k.id).collect::<Vec<_>>());
        let r = resolve(&sixty, &full, &used, ResolveOptions::default());
        assert!(r.missing.is_empty());
    }

    #[test]
    fn pure_effects_need_no_mapping() {
        let layers = [Layer::new(EffectSpec::default_for(
            crate::EffectKind::Ripple,
        ))];
        assert!(used_of(&layers).is_empty());
        let (a, b) = (layout!("two-he-iso"), layout!("60he-ansi"));
        let r = resolve(&a, &b, &BTreeSet::new(), ResolveOptions::default());
        assert!(r.missing.is_empty() && r.fills.is_empty() && r.suggestions.is_empty());
        assert_eq!(r.unmapped().count(), 0);
        assert!(r.initial_map().is_empty());
        // The layers pass through apply_map as they are.
        let out = apply_map(&layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        assert_eq!(out, layers);
    }

    #[test]
    fn the_same_layout_maps_every_key_to_itself() {
        let l = layout!("80he-iso");
        let used = set(&[
            KeyId::Escape,
            KeyId::F5,
            KeyId::ArrowUp,
            KeyId::IntlBackslash,
        ]);
        let r = resolve(&l, &l, &used, ResolveOptions::default());
        assert_eq!(r.same_name, used);
        assert!(r.missing.is_empty() && r.new_keys.is_empty() && r.fills.is_empty());
        assert_eq!(r.offset, [0.0, 0.0]);
    }

    #[test]
    fn iso_to_jis_80() {
        let (iso, jis) = (layout!("80he-iso"), layout!("80he-jis"));
        // IntlBackslash has a free spot on JIS (the long left shift) when ShiftLeft is not painted.
        let used = set(&[KeyId::IntlBackslash, KeyId::KeyW]);
        let r = resolve(&iso, &jis, &used, ResolveOptions::default());
        assert_eq!(r.same_name, set(&[KeyId::KeyW]));
        assert_eq!(r.missing, set(&[KeyId::IntlBackslash]));
        assert_eq!(
            r.suggestions,
            BTreeMap::from([(KeyId::IntlBackslash, KeyId::ShiftLeft)])
        );
        // JIS has 5 keys ISO lacks, and a fifth light under its space bar.
        assert_eq!(
            r.new_keys.iter().copied().collect::<BTreeSet<_>>(),
            set(&[
                KeyId::IntlYen,
                KeyId::IntlRo,
                KeyId::NonConvert,
                KeyId::Convert,
                KeyId::KanaMode,
                KeyId::SpaceLed(3)
            ])
        );
        assert!(
            r.fills.is_empty(),
            "no painted key sits under a new JIS key"
        );

        // With ShiftLeft painted too, its spot is taken: the ISO key stays unmapped.
        let used = set(&[KeyId::IntlBackslash, KeyId::ShiftLeft]);
        let r = resolve(&iso, &jis, &used, ResolveOptions::default());
        assert!(r.suggestions.is_empty());
        assert_eq!(r.unmapped().collect::<Vec<_>>(), [KeyId::IntlBackslash]);

        // New JIS keys take the colour of the painted ISO key under them.
        let used = set(&[KeyId::Backspace, KeyId::ShiftRight, KeyId::Space]);
        let r = resolve(&iso, &jis, &used, ResolveOptions::default());
        assert!(r.missing.is_empty());
        assert_eq!(
            r.fills,
            KeyMap::from([
                (KeyId::IntlYen, KeyId::Backspace),
                (KeyId::IntlRo, KeyId::ShiftRight),
                (KeyId::NonConvert, KeyId::Space),
                (KeyId::Convert, KeyId::Space),
            ])
        );
    }

    #[test]
    fn split_space_bar_both_ways() {
        let (plain, split) = (layout!("60he-v2-ansi"), layout!("60he-v2-ansi-split"));
        // Space -> split: the halves take its colour. The mode key (Vendor1) between them is not touched.
        let used = set(&[KeyId::Space, KeyId::KeyW]);
        let r = resolve(&plain, &split, &used, ResolveOptions::default());
        assert_eq!(r.missing, set(&[KeyId::Space]));
        assert!(
            r.suggestions.is_empty(),
            "the centre of Space is over Vendor1"
        );
        assert_eq!(
            r.fills,
            KeyMap::from([
                (KeyId::SpaceLeft, KeyId::Space),
                (KeyId::SpaceRight, KeyId::Space)
            ])
        );
        assert_eq!(r.unmapped().count(), 0, "Space feeds both halves");
        let layers = [paint([(KeyId::Space, Rgb::WHITE)])];
        let out = apply_map(&layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        assert_eq!(
            painted(&out[0]).keys().copied().collect::<Vec<_>>(),
            [KeyId::Space, KeyId::SpaceLeft, KeyId::SpaceRight]
        );
        // With fills off the user must map it, or drop it.
        let off = resolve(
            &plain,
            &split,
            &used,
            ResolveOptions {
                fill_new_keys: false,
            },
        );
        assert_eq!(off.unmapped().collect::<Vec<_>>(), [KeyId::Space]);

        // Split -> plain (5 slots): each half lands on the slot under its centre, and fills the free slots
        // under its rect. The middle slot lies under the mode key (Vendor1): it takes the nearest half, the
        // left one on a tie.
        let used = set(&[KeyId::SpaceLeft, KeyId::SpaceRight]);
        let r = resolve(&split, &plain, &used, ResolveOptions::default());
        assert_eq!(r.missing, used);
        assert_eq!(
            r.suggestions,
            BTreeMap::from([
                (KeyId::SpaceLeft, KeyId::SpaceLed(2)),
                (KeyId::SpaceRight, KeyId::SpaceLed(5))
            ])
        );
        assert_eq!(r.unmapped().count(), 0);
        assert_eq!(
            r.fills,
            KeyMap::from([
                (KeyId::SpaceLed(1), KeyId::SpaceLeft),
                (KeyId::SpaceLed(3), KeyId::SpaceLeft),
                (KeyId::SpaceLed(4), KeyId::SpaceRight)
            ])
        );
        assert_eq!(r.new_keys, (1..=5).map(KeyId::SpaceLed).collect::<Vec<_>>());
        // No slot stays dark.
        let red = Rgb::new(255, 0, 0);
        let layers = [paint([(KeyId::SpaceLeft, red), (KeyId::SpaceRight, red)])];
        let out = apply_map(&layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        let mut frame = crate::Frame::for_layout(&plain, Rgb::BLACK);
        frame.paint(&plain, painted(&out[0]));
        assert!((1..=5).all(|n| frame.get(&plain, KeyId::SpaceLed(n)) == Some(red)));
    }

    #[test]
    fn a_bar_painted_per_segment_maps_once_onto_a_split_bar() {
        let (src, dst) = (layout!("60he-plus-ansi"), layout!("60he-v2-ansi-split"));
        let blue = Rgb::new(0, 0, 255);
        let layers = [paint((1..=5).map(|n| (KeyId::SpaceLed(n), blue)))];
        let used = used_of(&layers);
        let r = resolve(&src, &dst, &used, ResolveOptions::default());
        assert_eq!(r.missing, set(&[KeyId::Space]), "one key for the whole bar");
        assert_eq!(r.unmapped().count(), 0, "no window");
        // The halves take the average of the segments.
        let out = apply_map(&layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        let keys = painted(&out[0]);
        assert_eq!(keys.get(&KeyId::SpaceLeft), Some(&blue));
        assert_eq!(keys.get(&KeyId::SpaceRight), Some(&blue));
        // The same bar painted as the old whole key needs nothing more.
        let old = [paint([(KeyId::Space, blue)])];
        let r_old = resolve(&src, &dst, &used_of(&old), ResolveOptions::default());
        assert_eq!(r_old.unmapped().count(), 0);
        // A target with the bar in some form keeps the keys as they are.
        let r = resolve(
            &src,
            &layout!("two-he-iso"),
            &used,
            ResolveOptions::default(),
        );
        assert_eq!(r.same_name, used);
    }

    #[test]
    fn vendor_keys_match_by_name_only() {
        let (plain, split) = (layout!("60he-v2-ansi"), layout!("60he-v2-ansi-split"));
        // Vendor1 sits over Space on the split board; it must not be suggested onto Space.
        let used = set(&[KeyId::Vendor1]);
        let r = resolve(&split, &plain, &used, ResolveOptions::default());
        assert_eq!(r.missing, used);
        assert!(r.suggestions.is_empty() && r.fills.is_empty());
        // Same name still works.
        let r = resolve(&split, &split, &used, ResolveOptions::default());
        assert_eq!(r.same_name, used);
    }

    #[test]
    fn two_sources_never_share_a_target() {
        let (iso, ansi) = (layout!("80he-iso"), layout!("80he-ansi"));
        // ISO Enter's spot and the ANSI Backslash/Enter rows differ: whatever lands, targets are unique.
        let used: BTreeSet<KeyId> = iso.keys.iter().map(|k| k.id).collect();
        let r = resolve(&iso, &ansi, &used, ResolveOptions::default());
        let targets: BTreeSet<_> = r.suggestions.values().collect();
        assert_eq!(targets.len(), r.suggestions.len());
        for (source, target) in &r.suggestions {
            assert!(r.missing.contains(source));
            assert!(!r.same_name.contains(target), "{target} is taken by name");
        }
        // The initial map has one source per target by construction and covers every key of the target it can.
        let map = r.initial_map();
        assert!(map.keys().all(|t| ansi.key(*t).is_some()));
    }

    fn tiny(keys: &[(KeyId, f32, f32)]) -> Layout {
        Layout {
            id: "tiny".into(),
            name: "Tiny".into(),
            model: "Tiny".into(),
            variant: LayoutVariant::Ansi,
            verified: false,
            keys: keys
                .iter()
                .enumerate()
                .map(|(i, &(id, x, y))| KeyDef {
                    id,
                    label: id.to_string(),
                    rect: [x, y, 1.0, 1.0],
                    matrix: (0, i as u8),
                })
                .collect(),
            size: [8.0, 8.0],
        }
    }

    #[test]
    fn under_three_common_keys_the_corners_are_aligned() {
        let src = tiny(&[(KeyId::KeyA, 0.0, 0.0), (KeyId::KeyB, 1.0, 0.0)]);
        let dst = tiny(&[
            (KeyId::KeyC, 1.0, 2.0),
            (KeyId::KeyD, 2.0, 2.0),
            (KeyId::KeyA, 3.0, 2.0),
        ]);
        let r = resolve(&src, &dst, &set(&[KeyId::KeyB]), ResolveOptions::default());
        // The single common key (A) would say (3, 2); the corners say (1, 2).
        assert_eq!(r.offset, [1.0, 2.0]);
        assert_eq!(r.suggestions, BTreeMap::from([(KeyId::KeyB, KeyId::KeyD)]));
    }

    #[test]
    fn a_key_missing_from_the_source_layout_has_no_spot() {
        let src = tiny(&[(KeyId::KeyA, 0.0, 0.0)]);
        let dst = tiny(&[(KeyId::KeyC, 0.0, 0.0)]);
        let r = resolve(&src, &dst, &set(&[KeyId::KeyB]), ResolveOptions::default());
        assert_eq!(r.missing, set(&[KeyId::KeyB]));
        assert!(r.suggestions.is_empty());
        assert_eq!(r.unmapped().count(), 1);
    }

    #[test]
    fn the_median_ignores_a_few_odd_keys() {
        // Four keys moved by (0, 1); one moved far.
        let keys = |dy: f32, odd: f32| {
            tiny(&[
                (KeyId::KeyA, 0.0, dy),
                (KeyId::KeyB, 1.0, dy),
                (KeyId::KeyC, 2.0, dy),
                (KeyId::KeyD, 3.0, dy),
                (KeyId::KeyE, 4.0, odd),
            ])
        };
        let r = resolve(
            &keys(0.0, 0.0),
            &keys(1.0, 6.0),
            &BTreeSet::new(),
            ResolveOptions::default(),
        );
        assert_eq!(r.offset, [0.0, 1.0]);
        assert_eq!(median(vec![1.0, 3.0]), 2.0);
        assert_eq!(median(vec![5.0, 1.0, 3.0]), 3.0);
    }

    #[test]
    fn apply_map_copies_from_the_original_so_pairs_do_not_chain() {
        let red = Rgb::new(255, 0, 0);
        let blue = Rgb::new(0, 0, 255);
        let layers = [paint([(KeyId::KeyA, red), (KeyId::KeyB, blue)])];
        let map = KeyMap::from([(KeyId::KeyB, KeyId::KeyA), (KeyId::KeyC, KeyId::KeyB)]);
        let out = apply_map(&layers, &map, &BTreeSet::new()).unwrap();
        assert_eq!(
            painted(&out[0]),
            &BTreeMap::from([(KeyId::KeyA, red), (KeyId::KeyB, red), (KeyId::KeyC, blue)])
        );
        // Pure.
        assert_eq!(painted(&layers[0]).len(), 2);
    }

    #[test]
    fn apply_map_drops_keys_and_their_pairs() {
        let layers = [paint([
            (KeyId::KeyA, Rgb::WHITE),
            (KeyId::F1, Rgb::BLACK),
            (KeyId::F2, YELLOW),
        ])];
        let map = KeyMap::from([
            (KeyId::KeyA, KeyId::KeyA),
            (KeyId::Digit1, KeyId::F1),
            (KeyId::Digit2, KeyId::F2),
        ]);
        let out = apply_map(&layers, &map, &set(&[KeyId::F1, KeyId::KeyA])).unwrap();
        // F1 and A are gone, Digit1 got nothing (its source was dropped), Digit2 got F2's colour.
        assert_eq!(
            painted(&out[0]),
            &BTreeMap::from([(KeyId::F2, YELLOW), (KeyId::Digit2, YELLOW)])
        );
    }

    #[test]
    fn apply_map_follows_masks() {
        let mut layer = Layer::new(EffectSpec::default_for(crate::EffectKind::Ripple));
        layer.mask = Some(set(&[KeyId::KeyA, KeyId::F1]));
        let unmasked = Layer::new(EffectSpec::default_for(crate::EffectKind::Wave));
        let layers = [layer, unmasked.clone()];
        let map = KeyMap::from([(KeyId::KeyA, KeyId::KeyA), (KeyId::Digit1, KeyId::F1)]);
        let out = apply_map(&layers, &map, &BTreeSet::new()).unwrap();
        assert_eq!(
            out[0].mask,
            Some(set(&[KeyId::KeyA, KeyId::F1, KeyId::Digit1]))
        );
        assert_eq!(out[1], unmasked, "no mask: shown everywhere, as before");
        let out = apply_map(&layers, &map, &set(&[KeyId::F1])).unwrap();
        assert_eq!(out[0].mask, Some(set(&[KeyId::KeyA])));
        // A mask of nothing stays a mask of nothing.
        let mut none = layers[0].clone();
        none.mask = Some(BTreeSet::new());
        assert_eq!(
            apply_map(&[none], &map, &BTreeSet::new()).unwrap()[0].mask,
            Some(BTreeSet::new())
        );
    }

    #[test]
    fn apply_map_refuses_more_than_the_key_limits() {
        let full = |n: usize| paint((0..n as u16).map(|i| (KeyId::Grid(i), Rgb::WHITE)));
        let layers = [
            Layer::new(EffectSpec::default_for(crate::EffectKind::Wave)),
            full(MAX_PAINT_KEYS),
        ];
        let map = KeyMap::from([(KeyId::Grid(1000), KeyId::Grid(0))]);
        let err = apply_map(&layers, &map, &BTreeSet::new()).unwrap_err();
        assert_eq!(err, MapError::PaintKeys { layer: 1 });
        assert_eq!(err.to_string(), "Too many painted keys. Drop some.");
        // Dropping one key makes room.
        assert!(apply_map(&layers, &map, &set(&[KeyId::Grid(5)])).is_ok());

        let mut masked = Layer::new(EffectSpec::default_for(crate::EffectKind::Ripple));
        masked.mask = Some((0..256u16).map(KeyId::Grid).collect());
        assert_eq!(
            apply_map(&[masked], &map, &BTreeSet::new()).unwrap_err(),
            MapError::MaskKeys { layer: 0 }
        );
    }

    #[test]
    fn other_layer_errors_are_reported_with_the_layer() {
        let mut bad = paint([]);
        bad.opacity = 2.0;
        let err = apply_map(&[bad], &KeyMap::new(), &BTreeSet::new()).unwrap_err();
        assert!(matches!(err, MapError::Layer { layer: 0, .. }));
        assert!(err.to_string().starts_with("layer 1: strength"));
    }

    #[test]
    fn fills_add_keys_on_top_of_the_original_ones() {
        // Every key of a 60 % board painted, moved to the full-size board: its keys stay, the fills come on top.
        let sixty = layout!("60he-ansi");
        let layers = [paint(sixty.keys.iter().map(|k| (k.id, Rgb::WHITE)))];
        let full = layout!("two-he-iso");
        let used = used_of(&layers);
        let r = resolve(&sixty, &full, &used, ResolveOptions::default());
        let out = apply_map(&layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        assert_eq!(painted(&out[0]).len(), sixty.keys.len() + r.fills.len());
    }

    #[test]
    fn space_onto_a_segmented_bar_and_back_needs_no_mapping() {
        // `wasd-focus` (80HE, one `Space`) onto a 60HE+ with 4 slots: nothing is missing or unmapped.
        let (src, dst) = (layout!("80he-ansi"), layout!("60he-plus-ansi"));
        let used = set(&[
            KeyId::KeyW,
            KeyId::KeyA,
            KeyId::KeyS,
            KeyId::KeyD,
            KeyId::Space,
        ]);
        let r = resolve(&src, &dst, &used, ResolveOptions::default());
        assert!(r.missing.is_empty() && r.unmapped().count() == 0);
        assert_eq!(r.same_name, used);
        assert!(r.fills.is_empty() && !r.new_keys.iter().any(|k| k.is_space_led()));
        // The slots that show `Space` are taken, so no other key is suggested onto one.
        let used = set(&[KeyId::Space, KeyId::SpaceLeft]);
        let r = resolve(
            &layout!("60he-v2-ansi-split"),
            &dst,
            &used,
            ResolveOptions::default(),
        );
        assert!(!r.suggestions.values().any(|t| t.is_space_led()));

        // A preset painted per segment on a bar of five, onto a Wooting Two: one `Space` key, no window.
        let (src, dst) = (layout!("60he-v2-ansi"), layout!("two-he-iso"));
        let segments = [
            (KeyId::SpaceLed(1), Rgb::new(255, 0, 0)),
            (KeyId::SpaceLed(2), Rgb::new(0, 255, 0)),
            (KeyId::SpaceLed(3), Rgb::new(0, 0, 255)),
            (KeyId::SpaceLed(4), Rgb::new(255, 255, 0)),
            (KeyId::SpaceLed(5), Rgb::new(0, 255, 255)),
        ];
        let layers = [paint(segments)];
        let used = used_of(&layers);
        let r = resolve(&src, &dst, &used, ResolveOptions::default());
        assert!(r.missing.is_empty() && r.unmapped().count() == 0 && r.fills.is_empty());
        assert_eq!(r.same_name, used);
        let out = apply_map(&layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        // The bar shows the average of the 5 segments (per channel, rounded).
        let mut frame = crate::Frame::for_layout(&dst, Rgb::BLACK);
        frame.paint(&dst, painted(&out[0]));
        assert_eq!(frame.get(&dst, KeyId::Space), Some(Rgb::new(102, 153, 102)));
        // And on a 60HE+ its four lights take their own colours; the middle one it lacks is left out.
        let own = layout!("60he-plus-ansi");
        let r = resolve(&src, &own, &used, ResolveOptions::default());
        assert!(r.missing.is_empty() && r.fills.is_empty());
        let mut frame = crate::Frame::for_layout(&own, Rgb::BLACK);
        frame.paint(&own, painted(&out[0]));
        for (key, color) in segments {
            let shown = (key != KeyId::SpaceLed(3)).then_some(color);
            assert_eq!(frame.get(&own, key), shown, "{key}");
        }
    }

    /// The bar of `layout` after `layers` went from `source` onto it, light by light.
    fn mapped_bar(source: &Layout, target: &Layout, layers: &[Layer]) -> Vec<Rgb> {
        let r = resolve(source, target, &used_of(layers), ResolveOptions::default());
        assert_eq!(r.unmapped().count(), 0, "no window");
        let out = apply_map(layers, &r.initial_map(), &BTreeSet::new()).unwrap();
        let mut frame = crate::Frame::for_layout(target, Rgb::BLACK);
        frame.paint(target, painted(&out[0]));
        target
            .space_lights()
            .map(|light| frame.get(target, light).unwrap())
            .collect()
    }

    #[test]
    fn a_split_bar_colours_two_lights_each_on_a_bar_of_four() {
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        let layers = [paint([(KeyId::SpaceLeft, red), (KeyId::SpaceRight, blue)])];
        let split = layout!("60he-v2-ansi-split");
        assert_eq!(
            mapped_bar(&split, &layout!("60he-plus-ansi"), &layers),
            [red, red, blue, blue]
        );
    }

    #[test]
    fn a_bar_of_four_painted_light_by_light_leaves_no_light_dark_on_a_bar_of_five() {
        let colors = [1, 2, 3, 4].map(|n| Rgb::new(n * 50, 0, 0));
        let four = layout!("60he-plus-ansi");
        let layers = [paint(four.space_lights().zip(colors))];
        let [a, b, c, d] = colors;
        // The middle light lies between the second and the third: a tie takes the left one.
        assert_eq!(
            mapped_bar(&four, &layout!("60he-v2-ansi"), &layers),
            [a, b, b, c, d]
        );
    }
}
