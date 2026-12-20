//! The draft: the GUI's editable copy of the active profile, with the layer operations of the Lighting screen.
//!
//! "Unsaved" is a plain comparison with the saved profile (docs: protocol 3, `Request` doc comment), so undoing
//! an edit by hand clears the marker. Layer 0 is the top layer, as in the profile and in the layer list.

use std::collections::BTreeMap;

use led_core::{
    EffectKind, EffectSpec, KeyId, Layer, Profile, Rgb,
    color::lookup_color,
    effect::{MAX_LAYERS, MAX_NAME_CHARS, MAX_PAINT_KEYS},
    key::merge_paint,
};

use crate::{stack, thumbs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintError {
    /// The profile has `MAX_LAYERS` layers and none to paint into.
    NoLayerLeft,
    /// A paint layer holds at most `MAX_PAINT_KEYS` keys.
    TooManyKeys,
}

impl PaintError {
    pub fn text(self) -> &'static str {
        match self {
            PaintError::NoLayerLeft => "Remove a layer to add a paint layer",
            PaintError::TooManyKeys => "A profile can paint 256 keys at most",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Draft {
    saved: Profile,
    profile: Profile,
    selected: Option<usize>,
}

impl Draft {
    /// A draft equal to `saved`, with the top layer selected.
    pub fn new(saved: Profile) -> Self {
        let selected = (!saved.layers.is_empty()).then_some(0);
        Self {
            profile: saved.clone(),
            saved,
            selected,
        }
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn saved(&self) -> &Profile {
        &self.saved
    }

    pub fn is_dirty(&self) -> bool {
        self.profile != self.saved
    }

    /// The daemon wrote the draft: it is now the saved profile.
    pub fn mark_saved(&mut self) {
        self.saved = self.profile.clone();
    }

    /// The daemon wrote sent, a copy of the draft from when Save was pressed. Edits made since stay unsaved.
    pub fn mark_saved_as(&mut self, sent: Profile) {
        self.saved = sent;
    }

    /// A rename is saved at once and keeps the edits (the daemon does the same with its draft).
    pub fn rename(&mut self, name: &str) {
        self.saved.name = name.to_owned();
        self.profile.name = name.to_owned();
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_layer(&self) -> Option<&Layer> {
        self.profile.layers.get(self.selected?)
    }

    pub fn select(&mut self, i: usize) {
        if i < self.profile.layers.len() {
            self.selected = Some(i);
        }
    }

    pub fn can_add(&self) -> bool {
        self.profile.layers.len() < MAX_LAYERS
    }

    /// Puts a new layer of `kind` where `stack::insert_index` says and selects it. False at the layer limit.
    pub fn add_layer(&mut self, kind: EffectKind) -> bool {
        if !self.can_add() {
            return false;
        }
        let at = stack::insert_index(&self.profile.layers, kind);
        self.profile.layers.insert(at, thumbs::demo_layer(kind));
        self.selected = Some(at);
        true
    }

    /// Puts `layer` (an effect preset's) where `stack::insert_index` says for its effect and selects it. False at
    /// the layer limit.
    pub fn add_preset_layer(&mut self, layer: Layer) -> bool {
        if !self.can_add() {
            return false;
        }
        let at = stack::insert_index(&self.profile.layers, layer.effect.kind());
        self.profile.layers.insert(at, layer);
        self.selected = Some(at);
        true
    }

    /// Moves layer `from` to row `to`, the rows between shifting by one. The selection stays on the same layer.
    pub fn move_to(&mut self, from: usize, to: usize) -> bool {
        let n = self.profile.layers.len();
        if from >= n || to >= n || from == to {
            return false;
        }
        let layer = self.profile.layers.remove(from);
        self.profile.layers.insert(to, layer);
        self.selected = self.selected.map(|s| match s {
            s if s == from => to,
            s if from < to && s > from && s <= to => s - 1,
            s if to < from && s >= to && s < from => s + 1,
            s => s,
        });
        true
    }

    /// Names layer `i`. The text is trimmed, stripped of control characters and cut to the name limit; an empty
    /// name falls back to the effect's own (`layer_view::title`). False when there is no such layer.
    pub fn rename_layer(&mut self, i: usize, name: &str) -> bool {
        let name: String = name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_NAME_CHARS)
            .collect();
        self.edit_layer(i, |l| l.name = name.trim().to_owned())
    }

    /// Keys held by the selected layer when it is a paint layer.
    pub fn painted_keys(&self) -> Option<usize> {
        match &self.selected_layer()?.effect {
            EffectSpec::Paint { keys } => Some(keys.len()),
            _ => None,
        }
    }

    pub fn remove_layer(&mut self, i: usize) -> bool {
        if i >= self.profile.layers.len() {
            return false;
        }
        self.profile.layers.remove(i);
        self.selected = match self.profile.layers.len() {
            0 => None,
            n => Some(
                self.selected
                    .map_or(0, |s| if s > i { s - 1 } else { s.min(n - 1) }),
            ),
        };
        true
    }

    pub fn can_move(&self, i: usize, up: bool) -> bool {
        let n = self.profile.layers.len();
        i < n && if up { i > 0 } else { i + 1 < n }
    }

    /// Swaps layer `i` with its neighbour; the selection stays on the same layer.
    pub fn move_layer(&mut self, i: usize, up: bool) -> bool {
        if !self.can_move(i, up) {
            return false;
        }
        let j = if up { i - 1 } else { i + 1 };
        self.profile.layers.swap(i, j);
        self.selected = match self.selected {
            Some(s) if s == i => Some(j),
            Some(s) if s == j => Some(i),
            other => other,
        };
        true
    }

    /// Runs `edit` on layer `i`; false when there is no such layer.
    pub fn edit_layer(&mut self, i: usize, edit: impl FnOnce(&mut Layer)) -> bool {
        match self.profile.layers.get_mut(i) {
            Some(layer) => {
                edit(layer);
                true
            }
            None => false,
        }
    }

    /// The paint layer the brush draws into: the selected one when it is a visible paint layer, else the top-most
    /// visible one.
    fn paint_target(&self) -> Option<usize> {
        let is_paint = |l: &Layer| l.enabled && matches!(l.effect, EffectSpec::Paint { .. });
        let selected = self.selected.filter(|&i| is_paint(&self.profile.layers[i]));
        selected.or_else(|| self.profile.layers.iter().position(is_paint))
    }

    /// True when brush strokes land in an existing layer (no layer would be added).
    pub fn has_paint_layer(&self) -> bool {
        self.paint_target().is_some()
    }

    /// True when the paint layer the brush draws into gives `key` a colour (the same rule the board shows).
    pub fn paints(&self, key: KeyId) -> bool {
        match self.paint_target().map(|i| &self.profile.layers[i].effect) {
            Some(EffectSpec::Paint { keys }) => lookup_color(keys, key).is_some(),
            _ => false,
        }
    }

    /// "Paint keys": selects the paint layer the brush draws into, or adds an empty one on top when there is none.
    pub fn show_paint_layer(&mut self) -> Result<(), PaintError> {
        if let Some(i) = self.paint_target() {
            self.selected = Some(i);
            return Ok(());
        }
        if !self.can_add() {
            return Err(PaintError::NoLayerLeft);
        }
        self.profile.layers.insert(
            stack::insert_index(&self.profile.layers, EffectKind::Paint),
            Layer::new(EffectSpec::default_for(EffectKind::Paint)),
        );
        self.selected = Some(0);
        Ok(())
    }

    /// Merges `keys` into the paint layer, adding one on top when there is none, and selects it.
    pub fn paint(&mut self, keys: &BTreeMap<KeyId, Rgb>) -> Result<(), PaintError> {
        if keys.is_empty() {
            return Ok(());
        }
        let (target, created) = match self.paint_target() {
            Some(i) => (i, false),
            None => {
                if !self.can_add() {
                    return Err(PaintError::NoLayerLeft);
                }
                self.profile
                    .layers
                    .insert(0, Layer::new(EffectSpec::default_for(EffectKind::Paint)));
                (0, true)
            }
        };
        let EffectSpec::Paint { keys: held } = &mut self.profile.layers[target].effect else {
            unreachable!("paint_target returns paint layers")
        };
        let mut merged = held.clone();
        merge_paint(&mut merged, keys);
        if merged.len() > MAX_PAINT_KEYS {
            if created {
                self.profile.layers.remove(target);
            }
            return Err(PaintError::TooManyKeys);
        }
        *held = merged;
        self.selected = Some(target);
        Ok(())
    }

    /// Empties the paint layer the brush draws into, so the layers below show again. Returns the keys it held
    /// (none when there is no such layer or it was empty).
    pub fn clear_paint(&mut self) -> Vec<KeyId> {
        let Some(target) = self.paint_target() else {
            return Vec::new();
        };
        let EffectSpec::Paint { keys } = &mut self.profile.layers[target].effect else {
            unreachable!("paint_target returns paint layers")
        };
        let cleared = std::mem::take(keys).into_keys().collect();
        self.selected = Some(target);
        cleared
    }
}

#[cfg(test)]
mod tests {
    use led_core::ProfileId;

    use super::*;
    use crate::layer_view;

    fn profile(kinds: &[EffectKind]) -> Profile {
        let mut p = Profile::new(ProfileId::new("p1").unwrap(), "Gaming");
        p.layers = kinds
            .iter()
            .map(|&k| Layer::new(EffectSpec::default_for(k)))
            .collect();
        p
    }

    fn keys(pairs: &[(KeyId, Rgb)]) -> BTreeMap<KeyId, Rgb> {
        pairs.iter().copied().collect()
    }

    #[test]
    fn dirty_is_a_comparison_so_undoing_an_edit_clears_it() {
        let mut d = Draft::new(profile(&[EffectKind::Wave]));
        assert!(!d.is_dirty());
        d.edit_layer(0, |l| l.opacity = 0.5);
        assert!(d.is_dirty());
        d.edit_layer(0, |l| l.opacity = 1.0);
        assert!(!d.is_dirty());
        d.add_layer(EffectKind::Static);
        assert!(d.is_dirty());
        d.mark_saved();
        assert!(!d.is_dirty());
        assert_eq!(d.saved(), d.profile());
    }

    #[test]
    fn an_edit_made_while_saving_stays_unsaved() {
        let mut d = Draft::new(profile(&[EffectKind::Wave]));
        d.edit_layer(0, |l| l.opacity = 0.5);
        let sent = d.profile().clone();
        d.edit_layer(0, |l| l.opacity = 0.7);
        d.mark_saved_as(sent);
        assert!(d.is_dirty());
        assert_eq!(d.saved().layers[0].opacity, 0.5);
    }

    #[test]
    fn rename_keeps_edits_and_is_not_an_edit() {
        let mut d = Draft::new(profile(&[EffectKind::Wave]));
        d.edit_layer(0, |l| l.enabled = false);
        d.rename("Work");
        assert_eq!(d.profile().name, "Work");
        assert_eq!(d.saved().name, "Work");
        assert!(d.is_dirty(), "the layer edit is still unsaved");
        assert!(!d.profile().layers[0].enabled);
    }

    #[test]
    fn add_follows_the_insert_rule_selects_and_stops_at_the_limit() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(d.add_layer(EffectKind::Ripple));
        assert_eq!(d.selected(), Some(0));
        assert_eq!(d.profile().layers[0].effect.kind(), EffectKind::Ripple);
        assert_eq!(d.profile().layers[1].effect.kind(), EffectKind::Static);
        // A full-key effect goes under the reactive layer, just above the Static one.
        assert!(d.add_layer(EffectKind::Breathing));
        assert_eq!(d.selected(), Some(1));
        let kinds: Vec<_> = d.profile().layers.iter().map(|l| l.effect.kind()).collect();
        assert_eq!(
            kinds,
            [
                EffectKind::Ripple,
                EffectKind::Breathing,
                EffectKind::Static
            ]
        );
        while d.can_add() {
            assert!(d.add_layer(EffectKind::Spectrum));
        }
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        assert!(!d.add_layer(EffectKind::Wave));
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        assert_eq!(d.profile().validate(), Ok(()));
    }

    #[test]
    fn show_paint_layer_selects_the_brush_layer_or_adds_one_on_top() {
        let mut d = Draft::new(profile(&[EffectKind::Ripple, EffectKind::Paint]));
        d.select(0);
        assert_eq!(d.show_paint_layer(), Ok(()));
        assert_eq!(d.selected(), Some(1));
        assert_eq!(d.profile().layers.len(), 2, "no second paint layer");

        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert_eq!(d.show_paint_layer(), Ok(()));
        assert_eq!(d.selected(), Some(0));
        assert_eq!(d.profile().layers[0].effect.kind(), EffectKind::Paint);

        let mut full = Draft::new(profile(&[EffectKind::Static; MAX_LAYERS]));
        assert_eq!(full.show_paint_layer(), Err(PaintError::NoLayerLeft));
    }

    #[test]
    fn paints_tells_whether_the_brush_layer_holds_a_key() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(!d.paints(KeyId::KeyW));
        d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)])).unwrap();
        assert!(d.paints(KeyId::KeyW));
        assert!(!d.paints(KeyId::KeyA));
    }

    #[test]
    fn paints_follows_the_colour_the_board_shows_for_the_bar() {
        // A one-LED bar shows the average of the painted segments, so it is painted.
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        d.paint(&keys(&[(KeyId::SpaceLed(1), Rgb::WHITE)])).unwrap();
        assert!(d.paints(KeyId::Space));
        assert!(d.paints(KeyId::SpaceLed(1)));
        assert!(!d.paints(KeyId::SpaceLed(2)));
    }

    #[test]
    fn the_bar_is_painted_in_one_form_and_counts_once() {
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        let segments: BTreeMap<KeyId, Rgb> = (1..=5).map(|n| (KeyId::SpaceLed(n), blue)).collect();
        let held = |d: &Draft| match &d.profile().layers[0].effect {
            EffectSpec::Paint { keys } => keys.clone(),
            other => panic!("expected Paint, got {other:?}"),
        };
        // An old `Space` brushed per segment on a 60HE: the segments replace it.
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        d.paint(&keys(&[(KeyId::Space, red)])).unwrap();
        d.paint(&segments).unwrap();
        assert_eq!(held(&d), segments);
        // Then `Space` brushed on a Two: it replaces the segments.
        d.paint(&keys(&[(KeyId::Space, red)])).unwrap();
        assert_eq!(held(&d), keys(&[(KeyId::Space, red)]));
    }

    #[test]
    fn a_full_paint_layer_still_takes_the_bar_when_the_merge_does_not_grow_it() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        let all: BTreeMap<KeyId, Rgb> = (0..MAX_PAINT_KEYS as u16 - 4)
            .map(|n| (KeyId::Grid(n), Rgb::WHITE))
            .chain((1..=5).map(|n| (KeyId::SpaceLed(n), Rgb::WHITE)))
            .collect();
        assert_eq!(all.len(), MAX_PAINT_KEYS + 1);
        // One over: refused.
        assert_eq!(d.paint(&all), Err(PaintError::TooManyKeys));
        let mut all = all;
        all.remove(&KeyId::Grid(0));
        d.paint(&all).unwrap();
        // `Space` replaces five entries with one: it fits.
        d.paint(&keys(&[(KeyId::Space, Rgb::BLACK)])).unwrap();
    }

    #[test]
    fn a_profile_may_lose_its_last_layer() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(d.remove_layer(0));
        assert!(d.profile().layers.is_empty());
        assert_eq!(d.selected(), None);
        assert_eq!(d.profile().validate(), Ok(()));
        assert!(d.add_layer(EffectKind::Wave), "and add one again");
        assert_eq!(d.selected(), Some(0));
    }

    #[test]
    fn move_to_shifts_the_rows_between_and_the_selection_follows() {
        let kinds = [
            EffectKind::Paint,
            EffectKind::Ripple,
            EffectKind::Wave,
            EffectKind::Static,
        ];
        let order = |d: &Draft| -> Vec<EffectKind> {
            d.profile().layers.iter().map(|l| l.effect.kind()).collect()
        };
        let mut d = Draft::new(profile(&kinds));
        d.select(0);
        assert!(d.move_to(0, 2));
        assert_eq!(d.selected(), Some(2), "the moved layer stays selected");
        assert_eq!(
            order(&d),
            [
                EffectKind::Ripple,
                EffectKind::Wave,
                EffectKind::Paint,
                EffectKind::Static
            ]
        );
        // A selected layer between the two ends shifts by one.
        d.select(1);
        assert!(d.move_to(3, 0));
        assert_eq!(d.selected(), Some(2));
        assert!(d.move_to(0, 3));
        assert_eq!(d.selected(), Some(1));
        assert!(!d.move_to(1, 1) && !d.move_to(0, 4) && !d.move_to(4, 0));
    }

    #[test]
    fn rename_trims_cleans_cuts_and_falls_back_on_empty() {
        let mut d = Draft::new(profile(&[EffectKind::Wave]));
        assert!(d.rename_layer(0, "  WASD\u{7} and Esc  "));
        assert_eq!(d.profile().layers[0].name, "WASD and Esc");
        assert!(d.rename_layer(0, &"é".repeat(80)));
        assert_eq!(d.profile().layers[0].name.chars().count(), MAX_NAME_CHARS);
        assert_eq!(d.profile().validate(), Ok(()));
        assert!(d.rename_layer(0, "   "));
        assert_eq!(layer_view::title(&d.profile().layers[0]), "Wave");
        assert!(!d.rename_layer(5, "x"));
    }

    #[test]
    fn the_paint_error_names_the_limit() {
        assert!(
            PaintError::TooManyKeys
                .text()
                .contains(&MAX_PAINT_KEYS.to_string())
        );
        let mut d = Draft::new(profile(&[EffectKind::Paint, EffectKind::Wave]));
        assert_eq!(d.painted_keys(), Some(0));
        d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)])).unwrap();
        assert_eq!(d.painted_keys(), Some(1));
        d.select(1);
        assert_eq!(d.painted_keys(), None, "only a paint layer counts keys");
    }

    #[test]
    fn remove_keeps_the_selection_on_a_sensible_layer() {
        let kinds = [EffectKind::Static, EffectKind::Wave, EffectKind::Paint];
        let mut d = Draft::new(profile(&kinds));
        d.select(2);
        assert!(d.remove_layer(0), "a layer above shifts the selection up");
        assert_eq!(d.selected(), Some(1));
        assert!(
            d.remove_layer(1),
            "the selected one: the one now at its place"
        );
        assert_eq!(d.selected(), Some(0));
        assert!(d.remove_layer(0));
        assert_eq!(d.selected(), None);
        assert!(!d.remove_layer(0));
    }

    #[test]
    fn move_swaps_and_the_selection_follows_its_layer() {
        let kinds = [EffectKind::Static, EffectKind::Wave, EffectKind::Paint];
        let mut d = Draft::new(profile(&kinds));
        assert!(!d.can_move(0, true) && d.can_move(0, false));
        assert!(!d.can_move(2, false) && d.can_move(2, true));
        d.select(1);
        assert!(d.move_layer(1, true));
        assert_eq!(d.selected(), Some(0));
        assert_eq!(d.profile().layers[0].effect.kind(), EffectKind::Wave);
        // Moving a neighbour past the selected layer moves the selection the other way.
        assert!(d.move_layer(1, true));
        assert_eq!(d.selected(), Some(1));
        assert!(!d.move_layer(0, true));
        assert!(!d.move_layer(9, false));
    }

    #[test]
    fn brush_paints_into_the_selected_or_top_visible_paint_layer() {
        let kinds = [EffectKind::Paint, EffectKind::Wave, EffectKind::Paint];
        let mut d = Draft::new(profile(&kinds));
        let red = Rgb::new(255, 0, 0);
        d.select(1);
        assert!(d.has_paint_layer());
        d.paint(&keys(&[(KeyId::KeyW, red)])).unwrap();
        assert_eq!(
            d.selected(),
            Some(0),
            "the top paint layer, and it is selected"
        );
        d.select(2);
        d.paint(&keys(&[(KeyId::KeyA, red)])).unwrap();
        let held = |d: &Draft, i: usize| match &d.profile().layers[i].effect {
            EffectSpec::Paint { keys } => keys.len(),
            _ => panic!("paint"),
        };
        assert_eq!((held(&d, 0), held(&d, 2)), (1, 1));
        // A hidden paint layer is skipped.
        d.edit_layer(0, |l| l.enabled = false);
        d.select(1);
        d.paint(&keys(&[(KeyId::KeyD, red)])).unwrap();
        assert_eq!((held(&d, 0), held(&d, 2)), (1, 2));
    }

    #[test]
    fn brush_adds_a_paint_layer_on_top_when_there_is_none() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(!d.has_paint_layer());
        d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)])).unwrap();
        assert_eq!(d.profile().layers.len(), 2);
        assert_eq!(d.profile().layers[0].effect.kind(), EffectKind::Paint);
        assert_eq!(d.selected(), Some(0));
        assert_eq!(d.profile().validate(), Ok(()));
        // Nothing to paint: nothing changes.
        let before = d.profile().clone();
        d.paint(&BTreeMap::new()).unwrap();
        assert_eq!(d.profile(), &before);
    }

    #[test]
    fn brush_at_the_layer_limit_is_an_error_not_a_change() {
        let mut d = Draft::new(profile(&[EffectKind::Static; MAX_LAYERS]));
        let before = d.profile().clone();
        assert_eq!(
            d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)])),
            Err(PaintError::NoLayerLeft)
        );
        assert_eq!(d.profile(), &before);
    }

    #[test]
    fn a_paint_layer_stops_at_its_key_limit() {
        let mut d = Draft::new(profile(&[EffectKind::Paint]));
        let all: BTreeMap<KeyId, Rgb> = (0..=255).map(|i| (KeyId::Grid(i), Rgb::WHITE)).collect();
        d.paint(&all).unwrap();
        // Repainting held keys is fine, a 257th key is not.
        d.paint(&keys(&[(KeyId::Grid(3), Rgb::BLACK)])).unwrap();
        let before = d.profile().clone();
        assert_eq!(
            d.paint(&keys(&[(KeyId::KeyA, Rgb::WHITE)])),
            Err(PaintError::TooManyKeys)
        );
        assert_eq!(d.profile(), &before);
        assert_eq!(d.profile().validate(), Ok(()));
    }

    #[test]
    fn clear_paint_empties_the_target_layer_only() {
        let mut d = Draft::new(profile(&[EffectKind::Wave]));
        assert!(d.clear_paint().is_empty());
        d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)])).unwrap();
        assert_eq!(d.clear_paint(), [KeyId::KeyW]);
        assert!(d.clear_paint().is_empty(), "already empty");
        assert_eq!(d.profile().layers.len(), 2, "the layer stays, its keys go");
    }
}
