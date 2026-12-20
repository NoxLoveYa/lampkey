//! Coalescing of brush strokes: many key paints during a drag become one `SetKeyColors` per frame.

use std::collections::BTreeMap;

use led_core::{KeyId, Rgb};

/// Pending paints. The controller arms a one-shot timer when [`PaintBatcher::add`] returns true and calls
/// [`PaintBatcher::take`] when it fires, so a drag sends at most one request per timer tick.
#[derive(Debug, Default)]
pub struct PaintBatcher {
    pending: BTreeMap<KeyId, Rgb>,
}

impl PaintBatcher {
    /// Queues a paint; the last color of a key wins. True when this is the first paint since the last
    /// [`take`](Self::take): the caller must schedule the flush.
    pub fn add(&mut self, key: KeyId, color: Rgb) -> bool {
        let first = self.pending.is_empty();
        self.pending.insert(key, color);
        first
    }

    /// The batch to send, or `None` when nothing is queued.
    pub fn take(&mut self) -> Option<BTreeMap<KeyId, Rgb>> {
        (!self.pending.is_empty()).then(|| std::mem::take(&mut self.pending))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_add_asks_for_a_flush() {
        let mut b = PaintBatcher::default();
        assert!(b.add(KeyId::KeyA, Rgb::WHITE));
        assert!(!b.add(KeyId::KeyS, Rgb::WHITE));
        assert!(!b.add(KeyId::KeyD, Rgb::WHITE));
        let batch = b.take().unwrap();
        assert_eq!(batch.len(), 3);
        assert!(b.take().is_none(), "one request per batch");
        assert!(b.add(KeyId::KeyA, Rgb::BLACK), "armed again after a take");
    }

    #[test]
    fn last_color_of_a_key_wins() {
        let mut b = PaintBatcher::default();
        b.add(KeyId::KeyA, Rgb::new(1, 1, 1));
        b.add(KeyId::KeyA, Rgb::new(2, 2, 2));
        assert_eq!(
            b.take().unwrap(),
            BTreeMap::from([(KeyId::KeyA, Rgb::new(2, 2, 2))])
        );
        assert!(b.take().is_none());
    }
}
