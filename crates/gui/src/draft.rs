//! The draft: the GUI's editable copy of the active profile, with the layer operations of the Lighting screen.
//!
//! "Unsaved" is a plain comparison with the saved profile (docs: protocol 3, `Request` doc comment), so undoing
//! an edit by hand clears the marker. Layer 0 is the top layer, as in the profile and in the layer list.

use std::collections::BTreeMap;

use led_core::{
    EffectKind, EffectSpec, KeyId, Layer, Profile, Rgb,
    effect::{MAX_LAYERS, MAX_PAINT_KEYS},
};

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
            PaintError::TooManyKeys => "A paint layer is full, use another one",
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

    /// Puts a new layer of `kind` on top and selects it. False at the layer limit.
    pub fn add_layer(&mut self, kind: EffectKind) -> bool {
        if !self.can_add() {
            return false;
        }
        self.profile
            .layers
            .insert(0, Layer::new(EffectSpec::default_for(kind)));
        self.selected = Some(0);
        true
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
        let added = keys.keys().filter(|k| !held.contains_key(k)).count();
        if held.len() + added > MAX_PAINT_KEYS {
            if created {
                self.profile.layers.remove(target);
            }
            return Err(PaintError::TooManyKeys);
        }
        held.extend(keys.iter().map(|(k, c)| (*k, *c)));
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
    fn add_goes_on_top_selects_and_stops_at_the_limit() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(d.add_layer(EffectKind::Ripple));
        assert_eq!(d.selected(), Some(0));
        assert_eq!(d.profile().layers[0].effect.kind(), EffectKind::Ripple);
        assert_eq!(d.profile().layers[1].effect.kind(), EffectKind::Static);
        while d.can_add() {
            assert!(d.add_layer(EffectKind::Spectrum));
        }
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        assert!(!d.add_layer(EffectKind::Wave));
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        assert_eq!(d.profile().validate(), Ok(()));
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
