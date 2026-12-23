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
    text::is_invisible,
};

use crate::stack;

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
            PaintError::TooManyKeys => "A layer can paint 256 keys at most",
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

    /// `saved` with the changes that make it `profile`, and layer `selected` (or the top one) selected.
    pub fn with_changes(saved: Profile, profile: Profile, selected: Option<usize>) -> Self {
        let mut draft = Self {
            selected: (!profile.layers.is_empty()).then_some(0),
            saved,
            profile,
        };
        if let Some(i) = selected {
            draft.select(i);
        }
        draft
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

    /// Puts `layer` where `stack::insert_index` says for its effect and selects it. False at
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

    /// Lays the layers of a preset that the profile lacks onto it (`stack::lay_over`) and selects the last one laid.
    /// False, and nothing changes, when they would pass the layer limit.
    pub fn lay_over(&mut self, preset: &[Layer]) -> bool {
        let (merged, last) = stack::lay_over(&self.profile.layers, preset);
        if merged.len() > MAX_LAYERS {
            return false;
        }
        self.profile.layers = merged;
        self.selected = last.or(self.selected);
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

    /// Names layer `i`. The text is trimmed, stripped of control and invisible characters and cut to the name limit; an empty
    /// name falls back to the effect's own (`layer_view::title`). False when there is no such layer.
    pub fn rename_layer(&mut self, i: usize, name: &str) -> bool {
        let name: String = name
            .trim()
            .chars()
            .filter(|c| !c.is_control() && !is_invisible(*c))
            .take(MAX_NAME_CHARS)
            .collect();
        self.edit_layer(i, |l| l.name = name.trim().to_owned())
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

    /// True when the paint layer the brush draws into gives `key` a colour (the same rule the board shows).
    pub fn paints(&self, key: KeyId) -> bool {
        match self.paint_target().map(|i| &self.profile.layers[i].effect) {
            Some(EffectSpec::Paint { keys }) => lookup_color(keys, key).is_some(),
            _ => false,
        }
    }

    /// Merges `keys` into the paint layer, adding one on top when there is none, and selects it. `lights` are the
    /// space bar lights of the board painted on (`Layout::space_lights`).
    pub fn paint(
        &mut self,
        keys: &BTreeMap<KeyId, Rgb>,
        lights: &[KeyId],
    ) -> Result<(), PaintError> {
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
        merge_paint(&mut merged, keys, lights);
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

    fn add(d: &mut Draft, kind: EffectKind) -> bool {
        d.add_preset_layer(Layer::new(EffectSpec::default_for(kind)))
    }

    #[test]
    fn dirty_is_a_comparison_so_undoing_an_edit_clears_it() {
        let mut d = Draft::new(profile(&[EffectKind::Wave]));
        assert!(!d.is_dirty());
        d.edit_layer(0, |l| l.opacity = 0.5);
        assert!(d.is_dirty());
        d.edit_layer(0, |l| l.opacity = 1.0);
        assert!(!d.is_dirty());
        add(&mut d, EffectKind::Static);
        assert!(d.is_dirty());
        let again = Draft::with_changes(d.saved().clone(), d.profile().clone(), Some(1));
        assert!(again.is_dirty());
        assert_eq!(again.selected(), Some(1));
        assert_eq!(again.profile(), d.profile());
    }

    #[test]
    fn add_follows_the_insert_rule_selects_and_stops_at_the_limit() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(add(&mut d, EffectKind::Ripple));
        assert_eq!(d.selected(), Some(0));
        assert_eq!(d.profile().layers[0].effect.kind(), EffectKind::Ripple);
        assert_eq!(d.profile().layers[1].effect.kind(), EffectKind::Static);
        // A base goes under the reactive layer, just above the Static one.
        assert!(add(&mut d, EffectKind::Breathing));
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
            assert!(add(&mut d, EffectKind::Spectrum));
        }
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        assert!(!add(&mut d, EffectKind::Wave));
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        assert_eq!(d.profile().validate(), Ok(()));
    }

    #[test]
    fn the_layer_limit_counts_only_the_layers_that_are_laid() {
        let held = Layer::new(EffectSpec::default_for(EffectKind::Ripple));
        let new = Layer::new(EffectSpec::default_for(EffectKind::Fade));
        let preset = [new, held.clone()];
        let mut d = Draft::new(profile(&[EffectKind::Static; MAX_LAYERS - 2]));
        assert!(d.add_preset_layer(held));
        assert!(d.lay_over(&preset), "one layer to lay, room for one");
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        assert_eq!(d.selected(), Some(0));
        assert!(d.lay_over(&preset), "nothing to lay");
        assert_eq!(d.profile().layers.len(), MAX_LAYERS);
        let before = d.profile().clone();
        assert!(!d.lay_over(&[Layer::new(EffectSpec::default_for(EffectKind::Wave))]));
        assert_eq!(d.profile(), &before);
    }

    #[test]
    fn paints_tells_whether_the_brush_layer_holds_a_key() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(!d.paints(KeyId::KeyW));
        d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)]), &[]).unwrap();
        assert!(d.paints(KeyId::KeyW));
        assert!(!d.paints(KeyId::KeyA));
    }

    #[test]
    fn paints_follows_the_colour_the_board_shows_for_the_bar() {
        // A one-LED bar shows the average of the painted segments, so it is painted.
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        d.paint(&keys(&[(KeyId::SpaceLed(1), Rgb::WHITE)]), &[])
            .unwrap();
        assert!(d.paints(KeyId::Space));
        assert!(d.paints(KeyId::SpaceLed(1)));
        assert!(!d.paints(KeyId::SpaceLed(2)));
    }

    #[test]
    fn the_bar_is_painted_in_one_form_and_counts_once() {
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        let lights = [1, 2, 4, 5].map(KeyId::SpaceLed);
        let segments: BTreeMap<KeyId, Rgb> = lights.iter().map(|&k| (k, blue)).collect();
        let held = |d: &Draft| match &d.profile().layers[0].effect {
            EffectSpec::Paint { keys } => keys.clone(),
            other => panic!("expected Paint, got {other:?}"),
        };
        // An old `Space` brushed per segment on a 60HE: the segments replace it.
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        d.paint(&keys(&[(KeyId::Space, red)]), &lights).unwrap();
        d.paint(&segments, &lights).unwrap();
        assert_eq!(held(&d), segments);
        // Then `Space` brushed on a Two: it replaces the segments.
        d.paint(&keys(&[(KeyId::Space, red)]), &[]).unwrap();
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
        assert_eq!(d.paint(&all, &[]), Err(PaintError::TooManyKeys));
        let mut all = all;
        all.remove(&KeyId::Grid(0));
        d.paint(&all, &[]).unwrap();
        // `Space` replaces five entries with one: it fits.
        d.paint(&keys(&[(KeyId::Space, Rgb::BLACK)]), &[]).unwrap();
    }

    #[test]
    fn a_profile_may_lose_its_last_layer() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        assert!(d.remove_layer(0));
        assert!(d.profile().layers.is_empty());
        assert_eq!(d.selected(), None);
        assert_eq!(d.profile().validate(), Ok(()));
        assert!(add(&mut d, EffectKind::Wave), "and add one again");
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
    fn brush_paints_into_the_selected_or_top_visible_paint_layer() {
        let kinds = [EffectKind::Paint, EffectKind::Wave, EffectKind::Paint];
        let mut d = Draft::new(profile(&kinds));
        let red = Rgb::new(255, 0, 0);
        d.select(1);
        d.paint(&keys(&[(KeyId::KeyW, red)]), &[]).unwrap();
        assert_eq!(
            d.selected(),
            Some(0),
            "the top paint layer, and it is selected"
        );
        d.select(2);
        d.paint(&keys(&[(KeyId::KeyA, red)]), &[]).unwrap();
        let held = |d: &Draft, i: usize| match &d.profile().layers[i].effect {
            EffectSpec::Paint { keys } => keys.len(),
            _ => panic!("paint"),
        };
        assert_eq!((held(&d, 0), held(&d, 2)), (1, 1));
        // A hidden paint layer is skipped.
        d.edit_layer(0, |l| l.enabled = false);
        d.select(1);
        d.paint(&keys(&[(KeyId::KeyD, red)]), &[]).unwrap();
        assert_eq!((held(&d, 0), held(&d, 2)), (1, 2));
    }

    #[test]
    fn brush_adds_a_paint_layer_on_top_when_there_is_none() {
        let mut d = Draft::new(profile(&[EffectKind::Static]));
        d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)]), &[]).unwrap();
        assert_eq!(d.profile().layers.len(), 2);
        assert_eq!(d.profile().layers[0].effect.kind(), EffectKind::Paint);
        assert_eq!(d.selected(), Some(0));
        assert_eq!(d.profile().validate(), Ok(()));
        // Nothing to paint: nothing changes.
        let before = d.profile().clone();
        d.paint(&BTreeMap::new(), &[]).unwrap();
        assert_eq!(d.profile(), &before);
    }

    #[test]
    fn brush_at_the_layer_limit_is_an_error_not_a_change() {
        let mut d = Draft::new(profile(&[EffectKind::Static; MAX_LAYERS]));
        let before = d.profile().clone();
        assert_eq!(
            d.paint(&keys(&[(KeyId::KeyW, Rgb::WHITE)]), &[]),
            Err(PaintError::NoLayerLeft)
        );
        assert_eq!(d.profile(), &before);
    }

    #[test]
    fn a_paint_layer_stops_at_its_key_limit() {
        let mut d = Draft::new(profile(&[EffectKind::Paint]));
        let all: BTreeMap<KeyId, Rgb> = (0..=255).map(|i| (KeyId::Grid(i), Rgb::WHITE)).collect();
        d.paint(&all, &[]).unwrap();
        // Repainting held keys is fine, a 257th key is not.
        d.paint(&keys(&[(KeyId::Grid(3), Rgb::BLACK)]), &[])
            .unwrap();
        let before = d.profile().clone();
        assert_eq!(
            d.paint(&keys(&[(KeyId::KeyA, Rgb::WHITE)]), &[]),
            Err(PaintError::TooManyKeys)
        );
        assert_eq!(d.profile(), &before);
        assert_eq!(d.profile().validate(), Ok(()));
    }
}
