//! Text over the light. WCAG AA asks for 4.5:1, so the page under a text may be only so bright (dark theme) or so
//! dark (light theme): the light is bent below that limit instead of being cut there, which would leave a flat spot
//! with an edge.

use std::sync::LazyLock;

use super::{floats, material::Material, mix};
use crate::legend;

/// What the light keeps to: a little over AA for the rounding and the dither of the drawn pixels.
const KEPT: f32 = 4.7;

/// The linear value of every step of a channel (sRGB, as WCAG 2.x writes it).
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|v| {
        let v = v as f32 / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
});

fn linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 254.99);
    let i = v as usize;
    LINEAR[i] + (LINEAR[i + 1] - LINEAR[i]) * (v - i as f32)
}

/// WCAG 2.x relative luminance of a colour with channels 0 to 255.
pub fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

pub fn ratio(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

/// The luminance a lit page may have.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Limit {
    /// Under light text.
    AtMost(f32),
    /// Under dark text.
    AtLeast(f32),
}

impl Limit {
    /// The limit under the ink of the theme (`t` = 0), under its soft text (1), or between.
    pub fn between(material: &Material, t: f32) -> Self {
        let [ink, soft, page] =
            [material.ink, material.soft, material.page].map(|c| luminance(floats(c)));
        let part = |of: fn(f32) -> f32| of(ink) + (of(soft) - of(ink)) * t;
        if ink > page {
            Self::AtMost(part(|text| (text + 0.05) / KEPT - 0.05))
        } else {
            Self::AtLeast(part(|text| (text + 0.05) * KEPT - 0.05))
        }
    }

    fn holds(self, luminance: f32) -> bool {
        match self {
            Self::AtMost(limit) => luminance <= limit,
            Self::AtLeast(limit) => luminance >= limit,
        }
    }

    /// How much of `light` may be mixed into `ground` when `wanted` (0 to 1) is asked for: the same when it is far
    /// from the limit, and never more than the limit allows.
    pub fn level(self, ground: [f32; 3], light: [f32; 3], wanted: f32) -> f32 {
        let holds = |t: f32| self.holds(luminance(mix(ground, light, t)));
        if holds(1.0) {
            return wanted;
        }
        let (mut low, mut high) = (0.0f32, 1.0f32);
        for _ in 0..7 {
            let middle = (low + high) / 2.0;
            if holds(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        if low <= 0.0 {
            return 0.0;
        }
        let over = wanted / low;
        wanted / (1.0 + over * over * over).cbrt()
    }
}

/// The two legend colours and how much of the face they cover: a little of the key shines through.
const INKS: [([f32; 3], f32); 2] = [([18.0, 16.0, 14.0], 0.86), ([255.0, 255.0, 255.0], 0.94)];

/// The colour of a legend on a face of colour `face`: a tinted dark or white, or the solid one where the tint is
/// not enough to read it.
pub fn legend_ink(face: [f32; 3]) -> [f32; 3] {
    let [dark, light] = INKS.map(|(ink, solid)| mix(face, ink, solid));
    let best = if ratio(face, dark) >= ratio(face, light) {
        dark
    } else {
        light
    };
    if ratio(face, best) >= KEPT {
        best
    } else {
        floats(legend::ink_for(super::rounded(face)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::material::{DARK, LIGHT};

    fn every_color(step: usize) -> impl Iterator<Item = [f32; 3]> {
        let axis = move || (0..=255u16).step_by(step).map(f32::from);
        axis().flat_map(move |r| axis().flat_map(move |g| axis().map(move |b| [r, g, b])))
    }

    #[test]
    fn any_light_leaves_the_text_readable() {
        for material in [&DARK, &LIGHT] {
            let page = floats(material.page);
            for (t, text) in [(0.0, material.ink), (1.0, material.soft)] {
                let limit = Limit::between(material, t);
                for light in every_color(51) {
                    for wanted in [0.1, 0.42, 0.74, 1.0] {
                        let kept = limit.level(page, light, wanted);
                        assert!(kept <= wanted);
                        let got = ratio(mix(page, light, kept), floats(text));
                        assert!(got >= 4.6, "{light:?} at {wanted}: {got}");
                    }
                }
            }
        }
    }

    #[test]
    fn weak_light_is_left_as_it_is_and_the_cap_is_smooth() {
        let limit = Limit::between(&DARK, 1.0);
        let level = |wanted: f32| limit.level(floats(DARK.page), [255.0; 3], wanted);
        assert!((level(0.05) - 0.05).abs() < 0.002, "{}", level(0.05));
        // More light asked is more light shown, all the way: no flat spot.
        let shown: Vec<f32> = (1..=20).map(|i| level(i as f32 / 20.0)).collect();
        assert!(shown.windows(2).all(|w| w[1] > w[0]), "{shown:?}");
    }

    #[test]
    fn a_legend_can_be_read_on_any_cap() {
        for face in every_color(15) {
            let got = ratio(face, legend_ink(face));
            assert!(got >= 4.5, "{face:?}: {got}");
        }
    }
}
