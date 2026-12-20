//! Hit tests on a layout. Points and rects are in key units, the unit of `KeyDef::rect`; the canvas converts
//! pixels to key units, so none of this depends on the window size.

use led_core::{KeyDef, KeyId, Layout, key::SPACE_LEDS};

/// Step of the sampling along a stroke, in key units: well under the smallest key, so a fast drag leaves no gap.
const STROKE_STEP: f32 = 0.2;

fn contains(rect: [f32; 4], (x, y): (f32, f32)) -> bool {
    x >= rect[0] && x < rect[0] + rect[2] && y >= rect[1] && y < rect[1] + rect[3]
}

/// The key under `point`. Later keys win where rects overlap (an ISO Enter's bounding rect).
pub fn key_at(layout: &Layout, point: (f32, f32)) -> Option<KeyId> {
    layout
        .keys
        .iter()
        .rev()
        .find(|k| contains(k.rect, point))
        .map(|k| k.id)
}

/// Keys whose rect overlaps the box spanned by `a` and `b` (any corner order).
pub fn keys_in_box(layout: &Layout, a: (f32, f32), b: (f32, f32)) -> Vec<KeyId> {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    layout
        .keys
        .iter()
        .filter(|k| {
            let [x, y, w, h] = k.rect;
            x < x1 && x + w > x0 && y < y1 && y + h > y0
        })
        .map(|k| k.id)
        .collect()
}

/// Keys met along the line from `from` to `to`, in order, each once in a row.
pub fn keys_on_segment(layout: &Layout, from: (f32, f32), to: (f32, f32)) -> Vec<KeyId> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let steps = ((dx.hypot(dy) / STROKE_STEP).ceil() as u32).max(1);
    let mut out: Vec<KeyId> = Vec::new();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        if let Some(key) = key_at(layout, (from.0 + dx * t, from.1 + dy * t))
            && out.last() != Some(&key)
        {
            out.push(key);
        }
    }
    out
}

/// Which sides of the cap of `key` run into a neighbour (left, right): the segments of a space bar with several
/// LEDs are drawn as one cap, so `Space.2` joins both sides and the ends join one.
pub fn joins(key: KeyId) -> (bool, bool) {
    match key {
        KeyId::SpaceLed(n) => (n > 1, n < SPACE_LEDS),
        _ => (false, false),
    }
}

/// `layout` as the physical keys: the segments `Space.1..5` merged back into one `Space` key (union rect, legend
/// "Space", the cell of the first segment), at the place of the first. For the dialogs that ask about the key
/// (layout check, per-key switch), not about its LEDs.
pub fn whole_keys(layout: &Layout) -> Layout {
    let segments = || layout.keys.iter().filter(|k| k.id.is_space_led());
    let Some(first) = segments().next() else {
        return layout.clone();
    };
    let union = segments().fold(first.rect, |u, k| {
        let (x0, y0) = (u[0].min(k.rect[0]), u[1].min(k.rect[1]));
        let x1 = (u[0] + u[2]).max(k.rect[0] + k.rect[2]);
        let y1 = (u[1] + u[3]).max(k.rect[1] + k.rect[3]);
        [x0, y0, x1 - x0, y1 - y0]
    });
    let mut whole = layout.clone();
    whole.keys = layout
        .keys
        .iter()
        .filter_map(|k| {
            if !k.id.is_space_led() {
                return Some(k.clone());
            }
            (k.id == first.id).then(|| KeyDef {
                id: KeyId::Space,
                label: "Space".to_owned(),
                rect: union,
                matrix: k.matrix,
            })
        })
        .collect();
    whole
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

fn center(rect: [f32; 4]) -> (f32, f32) {
    (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0)
}

/// The key a keyboard cursor moves to from `from` (the first key when `from` is `None`): the nearest key in
/// that direction, weighting a sideways offset double so the cursor stays in its row or column.
pub fn neighbor(layout: &Layout, from: Option<KeyId>, dir: Dir) -> Option<KeyId> {
    let Some(from) = from.and_then(|k| layout.key(k)) else {
        return layout.keys.first().map(|k| k.id);
    };
    let (cx, cy) = center(from.rect);
    layout
        .keys
        .iter()
        .filter(|k| k.id != from.id)
        .filter_map(|k| {
            let (x, y) = center(k.rect);
            let (along, across) = match dir {
                Dir::Up => (cy - y, (x - cx).abs()),
                Dir::Down => (y - cy, (x - cx).abs()),
                Dir::Left => (cx - x, (y - cy).abs()),
                Dir::Right => (x - cx, (y - cy).abs()),
            };
            (along > 0.25).then_some((along + 2.0 * across, k.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    #[test]
    fn key_at_edges() {
        let l = Layout::generic_grid(2, 3);
        assert_eq!(key_at(&l, (0.0, 0.0)), Some(KeyId::Grid(0)));
        assert_eq!(key_at(&l, (0.999, 0.999)), Some(KeyId::Grid(0)));
        assert_eq!(
            key_at(&l, (1.0, 0.0)),
            Some(KeyId::Grid(1)),
            "right edge belongs to the next key"
        );
        assert_eq!(key_at(&l, (2.5, 1.5)), Some(KeyId::Grid(5)));
        assert_eq!(key_at(&l, (3.0, 0.5)), None);
        assert_eq!(key_at(&l, (-0.1, 0.5)), None);
    }

    #[test]
    fn box_selects_overlapped_keys_in_any_corner_order() {
        let l = Layout::generic_grid(3, 3);
        let ids = |v: Vec<KeyId>| v.into_iter().collect::<std::collections::BTreeSet<_>>();
        let want = ids(vec![
            KeyId::Grid(0),
            KeyId::Grid(1),
            KeyId::Grid(3),
            KeyId::Grid(4),
        ]);
        assert_eq!(ids(keys_in_box(&l, (0.5, 0.5), (1.5, 1.5))), want);
        assert_eq!(ids(keys_in_box(&l, (1.5, 1.5), (0.5, 0.5))), want);
        // Touching an edge only does not count.
        assert_eq!(
            ids(keys_in_box(&l, (1.0, 0.0), (2.0, 1.0))),
            ids(vec![KeyId::Grid(1)])
        );
        assert!(keys_in_box(&l, (5.0, 5.0), (6.0, 6.0)).is_empty());
    }

    #[test]
    fn a_fast_stroke_leaves_no_gap() {
        let l = Layout::generic_grid(1, 6);
        let keys = keys_on_segment(&l, (0.5, 0.5), (5.5, 0.5));
        assert_eq!(keys, (0..6).map(KeyId::Grid).collect::<Vec<_>>());
        // A stroke ending outside the keyboard still paints what it crossed.
        assert_eq!(
            keys_on_segment(&l, (4.5, 0.5), (9.0, 0.5)),
            vec![KeyId::Grid(4), KeyId::Grid(5)]
        );
        // A click is a zero-length stroke.
        assert_eq!(
            keys_on_segment(&l, (2.5, 0.5), (2.5, 0.5)),
            vec![KeyId::Grid(2)]
        );
        assert!(keys_on_segment(&l, (-3.0, -3.0), (-2.0, -2.0)).is_empty());
    }

    #[test]
    fn cursor_moves_to_the_neighbour_in_the_direction() {
        let l = Layout::generic_grid(3, 3);
        assert_eq!(
            neighbor(&l, Some(KeyId::Grid(4)), Dir::Up),
            Some(KeyId::Grid(1))
        );
        assert_eq!(
            neighbor(&l, Some(KeyId::Grid(4)), Dir::Down),
            Some(KeyId::Grid(7))
        );
        assert_eq!(
            neighbor(&l, Some(KeyId::Grid(4)), Dir::Left),
            Some(KeyId::Grid(3))
        );
        assert_eq!(
            neighbor(&l, Some(KeyId::Grid(4)), Dir::Right),
            Some(KeyId::Grid(5))
        );
        assert_eq!(
            neighbor(&l, Some(KeyId::Grid(0)), Dir::Up),
            None,
            "no wrap at the edge"
        );
        assert_eq!(neighbor(&l, Some(KeyId::Grid(2)), Dir::Right), None);
        assert_eq!(neighbor(&l, None, Dir::Right), Some(KeyId::Grid(0)));
    }

    fn space_bar_60() -> Layout {
        Layout::from_json(include_str!(
            "../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
        ))
        .unwrap()
    }

    #[test]
    fn the_segments_of_the_space_bar_join_in_the_middle_only() {
        let sides = |n| joins(KeyId::SpaceLed(n));
        assert_eq!(
            (1..=5).map(sides).collect::<Vec<_>>(),
            [
                (false, true),
                (true, true),
                (true, true),
                (true, true),
                (true, false)
            ]
        );
        assert_eq!(joins(KeyId::Space), (false, false));
        assert_eq!(joins(KeyId::KeyA), (false, false));
    }

    #[test]
    fn a_brush_across_the_bar_meets_five_segments_and_whole_keys_one_space() {
        let l = space_bar_60();
        let bar = l.key(KeyId::SpaceLed(1)).unwrap().rect;
        let y = bar[1] + 0.5;
        let keys = keys_on_segment(&l, (bar[0] + 0.1, y), (bar[0] + 6.1, y));
        assert_eq!(keys, (1..=5).map(KeyId::SpaceLed).collect::<Vec<_>>());

        let whole = whole_keys(&l);
        assert_eq!(whole.keys.len(), l.keys.len() - 4);
        let space = whole.key(KeyId::Space).expect("one Space key");
        assert_eq!(space.label, "Space");
        let last = l.key(KeyId::SpaceLed(5)).unwrap().rect;
        assert_eq!(space.rect[0], bar[0]);
        assert_eq!(space.rect[0] + space.rect[2], last[0] + last[2]);
        assert!(whole.keys.iter().all(|k| !k.id.is_space_led()));
        assert_eq!(
            whole.index_of(KeyId::Space),
            l.index_of(KeyId::SpaceLed(1)),
            "the key stays where the first segment was"
        );
        assert_eq!(key_at(&whole, (bar[0] + 5.0, y)), Some(KeyId::Space));
        // A layout without segments is returned as it is.
        let plain = sample::ansi_60(false);
        assert_eq!(whole_keys(&plain), plain);
    }

    #[test]
    fn cursor_crosses_rows_of_different_key_widths() {
        let l = sample::ansi_60(false);
        // The space bar is under V; going up from it reaches B, the key above its centre.
        assert_eq!(
            neighbor(&l, Some(KeyId::KeyV), Dir::Down),
            Some(KeyId::Space)
        );
        assert_eq!(neighbor(&l, Some(KeyId::Space), Dir::Up), Some(KeyId::KeyB));
    }
}
