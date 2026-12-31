//! The 10 degree circles of sight over a keyboard, and how much of some keys lies within each of them.

use led_core::Layout;

/// The radius of a circle 10 degrees across seen from 50 cm, `500 mm * tan 5°`, in key units of 19.05 mm.
const RADIUS: f32 = 43.744 / 19.05;
/// The key units of flashing that may be seen at once in one circle. WCAG's 0.006 steradian at 50 cm is 15 cm², 4.13
/// units of 3.63 cm²; less is taken, as the light of a lit key spills past its own place.
pub(super) const MOST_UNITS: f32 = 3.5;
/// How far apart the centres of the circles that are looked at are, in key units.
const STEP: f32 = 0.5;
/// The width of the slices a key is cut into to find how much of it a circle covers, in key units.
const SLICE: f32 = 0.05;

/// The circles of one layout.
pub(super) struct Sight {
    /// The area of each key, in key units.
    units: Vec<f32>,
    /// For each key, the circles it reaches into and how much of it lies in each.
    shares: Vec<Vec<(u32, f32)>>,
    circles: usize,
}

impl Sight {
    pub(super) fn new(layout: &Layout) -> Self {
        let [width, height] = layout.size;
        let along = |length: f32| (0..=(length / STEP).ceil() as usize).map(|i| i as f32 * STEP);
        let centres: Vec<[f32; 2]> = along(height)
            .flat_map(|y| along(width).map(move |x| [x, y]))
            .collect();
        let shares = layout
            .keys
            .iter()
            .map(|key| {
                centres
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &centre)| {
                        let share = covered(key.rect, centre);
                        (share > 0.0).then_some((i as u32, share))
                    })
                    .collect()
            })
            .collect();
        Self {
            units: layout.keys.iter().map(|k| k.rect[2] * k.rect[3]).collect(),
            shares,
            circles: centres.len(),
        }
    }

    pub(super) fn circles(&self) -> usize {
        self.circles
    }

    /// The area of the key in slot `key`, in key units.
    pub(super) fn units(&self, key: usize) -> f32 {
        self.units[key]
    }

    /// Fills `sums` with the key units of `keys` within each circle.
    pub(super) fn within(&self, keys: &[usize], sums: &mut Vec<f32>) {
        sums.clear();
        sums.resize(self.circles, 0.0);
        for &key in keys {
            self.add(key, 1.0, sums);
        }
    }

    /// Adds `sign` times the key units of the key in slot `key` within each circle to `sums`, one for each circle.
    pub(super) fn add(&self, key: usize, sign: f32, sums: &mut [f32]) {
        for &(circle, share) in &self.shares[key] {
            sums[circle as usize] += sign * share;
        }
    }

    /// The key units of the key in slot `key` within `circle`.
    pub(super) fn share(&self, key: usize, circle: usize) -> f32 {
        let shares = &self.shares[key];
        shares
            .binary_search_by_key(&(circle as u32), |s| s.0)
            .map_or(0.0, |i| shares[i].1)
    }
}
/// The key units of the rect `[x, y, w, h]` within the circle around `[cx, cy]`.
fn covered([x, y, w, h]: [f32; 4], [cx, cy]: [f32; 2]) -> f32 {
    let (from, to) = (x.max(cx - RADIUS), (x + w).min(cx + RADIUS));
    if from >= to {
        return 0.0;
    }
    let slices = ((to - from) / SLICE).ceil();
    let width = (to - from) / slices;
    (0..slices as usize)
        .map(|i| {
            let dx = from + (i as f32 + 0.5) * width - cx;
            let half = (RADIUS * RADIUS - dx * dx).max(0.0).sqrt();
            ((y + h).min(cy + half) - y.max(cy - half)).max(0.0) * width
        })
        .sum()
}
