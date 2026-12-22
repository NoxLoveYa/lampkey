//! The select tool: a click picks one key (Shift or Ctrl adds or removes), a drag past a small threshold
//! selects every key under the box.

use std::collections::BTreeSet;

use led_core::{KeyId, Layout};

use crate::geometry::{key_at, keys_in_box};

/// A press that moves less than this (key units) is a click, not a box.
const DRAG_THRESHOLD: f32 = 0.15;

#[derive(Debug, Clone)]
struct Drag {
    anchor: (f32, f32),
    additive: bool,
    /// What was selected when the press began; an additive box adds to it.
    base: BTreeSet<KeyId>,
    boxing: bool,
}

#[derive(Debug, Default)]
pub struct Selection {
    keys: BTreeSet<KeyId>,
    drag: Option<Drag>,
}

impl Selection {
    pub fn keys(&self) -> &BTreeSet<KeyId> {
        &self.keys
    }

    pub fn clear(&mut self) {
        self.keys.clear();
        self.drag = None;
    }

    /// Forgets a press that will not end here: what was asked for is over.
    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    pub fn press(&mut self, at: (f32, f32), additive: bool) {
        self.drag = Some(Drag {
            anchor: at,
            additive,
            base: if additive {
                self.keys.clone()
            } else {
                BTreeSet::new()
            },
            boxing: false,
        });
    }

    /// Follows the pointer while pressed. Returns true when the selection changed.
    pub fn drag_to(&mut self, layout: &Layout, at: (f32, f32)) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        let (dx, dy) = (at.0 - drag.anchor.0, at.1 - drag.anchor.1);
        if !drag.boxing && dx.hypot(dy) > DRAG_THRESHOLD {
            drag.boxing = true;
        }
        if !drag.boxing {
            return false;
        }
        let mut next = drag.base.clone();
        next.extend(keys_in_box(layout, drag.anchor, at));
        let changed = next != self.keys;
        self.keys = next;
        changed
    }

    /// Ends the press. A press that never became a box is a click. Returns true when the selection changed.
    pub fn release(&mut self, layout: &Layout) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        if drag.boxing {
            return false;
        }
        // The key pressed on, not the one released on: a wobble across an edge is still the same click.
        let hit = key_at(layout, drag.anchor);
        let before = self.keys.clone();
        match (hit, drag.additive) {
            (Some(key), true) => {
                if !self.keys.remove(&key) {
                    self.keys.insert(key);
                }
            }
            (Some(key), false) => self.keys = BTreeSet::from([key]),
            (None, false) => self.keys.clear(),
            (None, true) => {}
        }
        self.keys != before
    }

    /// The box being dragged as `(x1, y1, x2, y2)`, for drawing.
    pub fn box_corners(&self, at: (f32, f32)) -> Option<(f32, f32, f32, f32)> {
        let drag = self.drag.as_ref().filter(|d| d.boxing)?;
        Some((drag.anchor.0, drag.anchor.1, at.0, at.1))
    }

    pub fn is_boxing(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.boxing)
    }

    /// Adds `key`, or removes it when it is selected (Space on the keyboard cursor).
    pub fn toggle(&mut self, key: KeyId) {
        if !self.keys.remove(&key) {
            self.keys.insert(key);
        }
    }

    /// Drops keys the layout no longer has.
    pub fn retain_in(&mut self, layout: &Layout) {
        self.keys.retain(|&k| layout.key(k).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Layout {
        Layout::generic_grid(3, 3)
    }

    #[test]
    fn click_selects_one_key_and_replaces_the_previous() {
        let (l, mut s) = (grid(), Selection::default());
        s.press((0.5, 0.5), false);
        assert!(s.release(&l));
        assert_eq!(s.keys(), &BTreeSet::from([KeyId::Grid(0)]));
        s.press((1.5, 1.5), false);
        assert!(s.release(&l));
        assert_eq!(s.keys(), &BTreeSet::from([KeyId::Grid(4)]));
    }

    #[test]
    fn click_on_nothing_clears() {
        let (l, mut s) = (grid(), Selection::default());
        s.press((0.5, 0.5), false);
        s.release(&l);
        s.press((9.0, 9.0), false);
        assert!(s.release(&l));
        assert!(s.keys().is_empty());
    }

    #[test]
    fn additive_click_toggles() {
        let (l, mut s) = (grid(), Selection::default());
        for p in [(0.5, 0.5), (1.5, 0.5)] {
            s.press(p, true);
            s.release(&l);
        }
        assert_eq!(s.keys().len(), 2);
        s.press((0.5, 0.5), true);
        s.release(&l);
        assert_eq!(s.keys(), &BTreeSet::from([KeyId::Grid(1)]));
        // An additive click on empty space keeps the selection.
        s.press((9.0, 9.0), true);
        assert!(!s.release(&l));
        assert_eq!(s.keys().len(), 1);
    }

    #[test]
    fn small_wobble_is_still_a_click() {
        let (l, mut s) = (grid(), Selection::default());
        s.press((0.5, 0.5), false);
        assert!(!s.drag_to(&l, (0.55, 0.52)));
        assert!(!s.is_boxing());
        assert!(s.release(&l));
        assert_eq!(s.keys().len(), 1);
    }

    #[test]
    fn box_selects_live_and_shrinks_with_the_pointer() {
        let (l, mut s) = (grid(), Selection::default());
        s.press((0.1, 0.1), false);
        assert!(s.drag_to(&l, (1.5, 1.5)));
        assert!(s.is_boxing());
        assert_eq!(s.keys().len(), 4);
        assert!(s.drag_to(&l, (0.9, 0.9)));
        assert_eq!(s.keys(), &BTreeSet::from([KeyId::Grid(0)]));
        assert_eq!(s.box_corners((0.9, 0.9)), Some((0.1, 0.1, 0.9, 0.9)));
        assert!(!s.release(&l), "a box release changes nothing more");
        assert!(!s.is_boxing());
        assert_eq!(s.box_corners((0.9, 0.9)), None);
    }

    #[test]
    fn additive_box_keeps_the_old_selection() {
        let (l, mut s) = (grid(), Selection::default());
        s.press((2.5, 2.5), false);
        s.release(&l);
        s.press((0.1, 0.1), true);
        s.drag_to(&l, (0.9, 0.9));
        assert_eq!(s.keys(), &BTreeSet::from([KeyId::Grid(0), KeyId::Grid(8)]));
    }

    #[test]
    fn retain_drops_keys_the_layout_lost() {
        let mut s = Selection::default();
        s.toggle(KeyId::Grid(0));
        s.toggle(KeyId::KeyA);
        s.retain_in(&grid());
        assert_eq!(s.keys(), &BTreeSet::from([KeyId::Grid(0)]));
    }
}
