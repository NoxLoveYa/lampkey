//! What the space and fire scenes share: moving lights, their fall-off, and the brightest one at a key.

use led_core::Rgb;

use super::tone::{alpha, dim};
use crate::Rgba;

/// `v` as a cycle number and the place in that cycle, `0.0..1.0`. The number seeds the cycle's hashes.
pub(crate) fn cycle(v: f64) -> (i64, f32) {
    let n = v.floor();
    (n as i64, (v - n) as f32)
}

/// A round light: 1 at the middle, 0 from `radius` on.
pub(crate) fn glow(distance: f32, radius: f32) -> f32 {
    let d = (distance / radius).clamp(-1.0, 1.0);
    (1.0 - d * d) * (1.0 - d * d)
}

/// How far `p` is from the line from `a` to `b`, and where along it the nearest point is (0 at `a`).
pub(crate) fn to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (px, py) = (p[0] - a[0], p[1] - a[1]);
    let along = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    ((px - dx * along).hypot(py - dy * along), along)
}

/// One of the listed colours, unblended, for `at` in `0.0..1.0`.
pub(crate) fn pick(colors: &[Rgb], at: f32) -> Rgb {
    let i = (at * colors.len() as f32) as usize;
    colors
        .get(i.min(colors.len().saturating_sub(1)))
        .copied()
        .unwrap_or(Rgb::BLACK)
}

/// The colours of body `i`: one of the list, and the one after it. With one colour, a darker shade of it.
pub(crate) fn pair(colors: &[Rgb], i: usize) -> [Rgb; 2] {
    match colors {
        [] => [Rgb::BLACK; 2],
        [one] => [*one, dim(*one, 0.45)],
        _ => [colors[i % colors.len()], colors[(i + 1) % colors.len()]],
    }
}

/// The brightest light seen so far at one key.
pub(crate) struct Light {
    pub level: f32,
    pub color: Rgb,
}

impl Light {
    pub(crate) const DARK: Light = Light {
        level: 0.0,
        color: Rgb::BLACK,
    };

    pub(crate) fn brighten(&mut self, level: f32, color: impl FnOnce() -> Rgb) {
        if level > self.level {
            self.level = level;
            self.color = color();
        }
    }

    /// As coverage, so a layer below shows through where it is dark.
    pub(crate) fn pixel(&self) -> Rgba {
        match alpha(self.level.min(1.0)) {
            0 => Rgba::CLEAR,
            a => Rgba::new(self.color, a),
        }
    }

    /// Over black.
    pub(crate) fn opaque(&self) -> Rgba {
        Rgba::opaque(dim(self.color, self.level.min(1.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cycle_counts_and_wraps() {
        assert_eq!(cycle(3.25), (3, 0.25));
        assert_eq!(cycle(-0.25), (-1, 0.75));
    }

    #[test]
    fn a_segment_ends_at_its_ends() {
        let (a, b) = ([0.0, 0.0], [4.0, 0.0]);
        assert_eq!(to_segment([1.0, 2.0], a, b), (2.0, 0.25));
        assert_eq!(to_segment([7.0, 4.0], a, b), (5.0, 1.0));
        // A line without a length is a point.
        assert_eq!(to_segment([3.0, 4.0], a, a), (5.0, 0.0));
    }

    #[test]
    fn the_brightest_light_wins() {
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        assert_eq!(Light::DARK.pixel(), Rgba::CLEAR);
        let mut light = Light::DARK;
        light.brighten(0.5, || red);
        light.brighten(0.2, || blue);
        assert_eq!(light.pixel(), Rgba::new(red, 128));
        light.brighten(3.0, || blue);
        assert_eq!(light.pixel(), Rgba::opaque(blue));
        assert_eq!((glow(9.0, 2.0), glow(-9.0, 2.0)), (0.0, 0.0));
        assert_eq!(
            (pick(&[red, blue], 0.6), pick(&[], 0.6)),
            (blue, Rgb::BLACK)
        );
    }
}
