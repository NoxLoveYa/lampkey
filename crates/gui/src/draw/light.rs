//! The light of the keys: how strongly each one reaches every point around it, and what that does to the page, the
//! case and the plate.
//!
//! The light is worked out on a coarse grid (one node per half key), refined along a smooth curve, and mixed with
//! what it falls on. On the page it is capped so that text over it stays readable (`contrast`).

use led_core::{Layout, Rgb};

use super::{
    contrast::Limit,
    dither::Field,
    floats,
    material::Material,
    mix,
    place::{Place, RIM},
};

/// Mixed light goes grey fast: keep some of each colour.
const SATURATION: f32 = 1.45;
const GAIN: f32 = 1.15;
/// The ink of the page may stand anywhere on the light, the soft text only this far from the case (key units).
pub const SOFT_TEXT_FROM: f32 = 1.0;

/// One value per node: the light times its colour, and the light alone.
type Light = [f32; 4];

/// What the light falls on.
pub struct Lit {
    pub page: Field,
    pub case: Field,
    pub plate: Field,
}

pub struct Glow {
    ground: [f32; 3],
    material: &'static Material,
    /// Columns and rows of the coarse grid; the fine one has twice as many.
    coarse: (usize, usize),
    /// Per key, its reach at every coarse node, as a part of the strongest sum of all.
    reach: Vec<f32>,
    limits: Vec<Limit>,
    /// Per fine node: how much of the light is left towards the edge of the picture, and the shadow of the case.
    fade: Vec<f32>,
    shadow: Vec<f32>,
    /// The unlit case by fine row.
    case: Vec<[f32; 3]>,
    sum: Vec<Light>,
    wide: Vec<Light>,
    fine: Vec<Light>,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The error function to 5e-4 (Abramowitz and Stegun 7.1.27): the edge of a blurred box.
fn erf(x: f32) -> f32 {
    let a = x.abs();
    let d = 1.0 + a * (0.278_393 + a * (0.230_389 + a * (0.000_972 + a * 0.078_108)));
    (1.0 - 1.0 / (d * d * d * d)).copysign(x)
}

impl Glow {
    /// The light of `layout` at `place` on a page of colour `ground`. With `fade` it ends at the edge of the
    /// picture, which is then exactly `ground`.
    pub fn new(
        layout: &Layout,
        place: &Place,
        material: &'static Material,
        ground: Rgb,
        fade: bool,
    ) -> (Self, Lit) {
        let unit = place.unit as f32;
        // What is under the caps is drawn in blocks of 2 x 2 pixels, `cell` blocks between two fine nodes.
        let cell = ((unit / 8.0).round() as usize).max(2);
        let nodes = |pixels: u32| (pixels.div_ceil(2) as usize).div_ceil(2 * cell) + 1;
        let coarse = (nodes(place.width), nodes(place.height));
        let (columns, rows) = (2 * coarse.0 - 1, 2 * coarse.1 - 1);
        let step = (2 * cell) as f32;
        // The case.
        let [lw, lh] = layout.size;
        let (x0, y0) = (place.x as f32 - RIM * unit, place.y as f32 - RIM * unit);
        let (x1, y1) = (x0 + (lw + 2.0 * RIM) * unit, y0 + (lh + 2.0 * RIM) * unit);

        let node = |i: usize| {
            let (column, row) = (i % coarse.0, i / coarse.0);
            (column as f32 * 2.0 * step, row as f32 * 2.0 * step)
        };
        let mut sums = vec![0.0f32; coarse.0 * coarse.1];
        let mut reach = Vec::with_capacity(layout.keys.len() * sums.len());
        for key in &layout.keys {
            let [kx, ky, kw, kh] = key.rect;
            for (i, sum) in sums.iter_mut().enumerate() {
                let (x, y) = node(i);
                let (x, y) = place.to_units(x, y);
                let (dx, dy) = (x - kx - kw / 2.0, y - ky - kh / 2.0);
                let far = 1.0 + (dx * dx + dy * dy) / 1.7;
                let weight = kw * kh / (far * far);
                *sum += weight;
                reach.push(weight);
            }
        }
        let top = sums.iter().copied().fold(f32::MIN_POSITIVE, f32::max) * 255.0;
        reach.iter_mut().for_each(|w| *w /= top);

        let limits = (0..sums.len())
            .map(|i| {
                let (x, y) = node(i);
                let (dx, dy) = ((x0 - x).max(x - x1), (y0 - y).max(y - y1));
                let away = dx.max(0.0).hypot(dy.max(0.0)) / unit;
                // Reached a node early: the curve between the nodes must not carry more light past the line.
                Limit::between(material, smooth(away / (SOFT_TEXT_FROM - 0.5)))
            })
            .collect();

        // The light is whole at the case and gone at the edge of the picture. It falls evenly: a curve that is flat
        // at the edge would be steep before it, and show as the side of a box.
        let side = |at: f32, room: f32| {
            let t = (at / room.max(1.0)).clamp(0.0, 1.0);
            t * (0.75 + t * (1.5 - 1.25 * t))
        };
        let blur = 0.45 * unit * std::f32::consts::SQRT_2;
        let edge = |v: f32, a: f32, b: f32| (erf((v - a) / blur) - erf((v - b) / blur)) / 2.0;
        // The last nodes inside the picture: from there on is no light.
        let last = |pixels: u32| pixels.saturating_sub(2) as f32 / step;
        let (w, h) = (
            last(place.width).floor() * step,
            last(place.height).floor() * step,
        );
        let (fade, shadow) = (0..columns * rows)
            .map(|i| {
                let (x, y) = ((i % columns) as f32 * step, (i / columns) as f32 * step);
                let left = if fade {
                    side(x, x0) * side(w - x, w - x1) * side(y, y0) * side(h - y, h - y1)
                } else {
                    1.0
                };
                let fall = edge(x, x0, x1) * edge(y, y0 + 0.56 * unit, y1 + 0.64 * unit);
                (left, fall * material.shadow.1 * left)
            })
            .unzip();
        let case = (0..rows)
            .map(|row| {
                let t = (row as f32 * step - y0) / (y1 - y0);
                let [top, bottom] = material.case.map(floats);
                mix(top, bottom, t.clamp(0.0, 1.0))
            })
            .collect();
        let field = || Field::new(cell, columns, rows);
        let lit = Lit {
            page: field(),
            case: field(),
            plate: field(),
        };
        let glow = Self {
            ground: floats(ground),
            material,
            coarse,
            reach,
            limits,
            fade,
            shadow,
            case,
            sum: vec![[0.0; 4]; coarse.0 * coarse.1],
            wide: vec![[0.0; 4]; columns * coarse.1],
            fine: vec![[0.0; 4]; columns * rows],
        };
        (glow, lit)
    }

    /// Lights the three fields with `colors`, one per key of the layout.
    pub fn shine(&mut self, colors: &[Rgb], lit: &mut Lit) {
        self.collect(colors);
        self.refine();
        let columns = 2 * self.coarse.0 - 1;
        let plate = floats(self.material.plate);
        let nodes = lit.case.nodes.iter_mut().zip(&mut lit.plate.nodes);
        for (i, ((case, well), light)) in nodes.zip(&self.fine).enumerate() {
            let on = |base: [f32; 3], k: f32| -> [f32; 3] {
                std::array::from_fn(|n| base[n] * (1.0 - light[3] * k) + light[n] * k)
            };
            *case = on(self.case[i / columns], self.material.bezel);
            *well = on(plate, self.material.well);
        }

        // On the page: as much as the text over it allows.
        for (light, limit) in self.sum.iter_mut().zip(&self.limits) {
            let level = light[3];
            if level > 0.0 {
                let full = [light[0] / level, light[1] / level, light[2] / level];
                let kept = limit.level(self.ground, full, level * self.material.spill);
                *light = [full[0] * kept, full[1] * kept, full[2] * kept, kept];
            }
        }
        self.refine();
        let shade = floats(self.material.shadow.0);
        for (i, (page, light)) in lit.page.nodes.iter_mut().zip(&self.fine).enumerate() {
            let (left, dark) = (self.fade[i], self.shadow[i]);
            let bright =
                std::array::from_fn(|n| self.ground[n] * (1.0 - light[3] * left) + light[n] * left);
            *page = mix(bright, shade, dark);
        }
        for field in [&mut lit.page, &mut lit.case, &mut lit.plate] {
            field.restart();
        }
    }

    /// The light of all keys at the coarse nodes.
    fn collect(&mut self, colors: &[Rgb]) {
        self.sum.fill([0.0; 4]);
        let nodes = self.sum.len();
        for (reach, color) in self.reach.chunks_exact(nodes).zip(colors) {
            if *color == Rgb::BLACK {
                continue;
            }
            let c = floats(*color);
            for (sum, w) in self.sum.iter_mut().zip(reach) {
                sum[0] += w * c[0];
                sum[1] += w * c[1];
                sum[2] += w * c[2];
            }
        }
        for light in &mut self.sum {
            let [r, g, b, _] = *light;
            let grey = (r + g + b) / 3.0;
            let vivid = [r, g, b].map(|v| (grey + (v - grey) * SATURATION).max(0.0));
            let strongest = vivid[0].max(vivid[1]).max(vivid[2]);
            let level = (strongest * GAIN).min(1.0);
            let k = if strongest > 0.0 {
                level * 255.0 / strongest
            } else {
                0.0
            };
            *light = [vivid[0] * k, vivid[1] * k, vivid[2] * k, level];
        }
    }

    /// `sum` on the fine grid, along a cubic B-spline: no creases at the nodes.
    fn refine(&mut self) {
        let (cw, ch) = self.coarse;
        let columns = 2 * cw - 1;
        let on = |a: Light, b: Light, c: Light| -> Light {
            std::array::from_fn(|i| (a[i] + 6.0 * b[i] + c[i]) * 0.125)
        };
        let half = |a: Light, b: Light| -> Light { std::array::from_fn(|i| (a[i] + b[i]) * 0.5) };
        let rows = self.sum.chunks_exact(cw);
        for (from, to) in rows.zip(self.wide.chunks_exact_mut(columns)) {
            for i in 0..cw {
                let next = from[(i + 1).min(cw - 1)];
                to[2 * i] = on(from[i.saturating_sub(1)], from[i], next);
                if i + 1 < cw {
                    to[2 * i + 1] = half(from[i], next);
                }
            }
        }
        let row = |j: usize| &self.wide[j * columns..][..columns];
        for j in 0..ch {
            let (above, here, below) = (row(j.saturating_sub(1)), row(j), row((j + 1).min(ch - 1)));
            for i in 0..columns {
                self.fine[2 * j * columns + i] = on(above[i], here[i], below[i]);
                if j + 1 < ch {
                    self.fine[(2 * j + 1) * columns + i] = half(here[i], below[i]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        draw::material::{DARK, LIGHT},
        sample,
    };

    const SIZE: (u32, u32) = (1100, 500);

    fn shine(material: &'static Material, color: impl Fn(f32) -> Rgb) -> (Lit, Place) {
        let layout = sample::ansi_60(false);
        let place = Place::fit(layout.size, SIZE, 90.0, 58.0);
        let (mut glow, mut lit) = Glow::new(&layout, &place, material, material.page, true);
        let colors: Vec<Rgb> = layout.keys.iter().map(|k| color(k.rect[0])).collect();
        glow.shine(&colors, &mut lit);
        (lit, place)
    }

    #[test]
    fn light_ends_at_the_edge_as_exactly_the_page() {
        for material in [&DARK, &LIGHT] {
            let (lit, place) = shine(material, |_| Rgb::new(255, 40, 200));
            let page = floats(material.page);
            let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
            for i in 0..=20 {
                let t = i as f32 / 20.0;
                for (x, y) in [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)] {
                    assert_eq!(lit.page.at(x / 2.0, y / 2.0), page, "{x},{y}");
                }
            }
            // And it is bright next to the case.
            let top = place.y as f32 - RIM * place.unit as f32;
            let near = lit.page.at(w / 4.0, (top - 8.0) / 2.0);
            let far = (0..3).map(|c| (near[c] - page[c]).abs());
            assert!(far.fold(0.0, f32::max) > 25.0, "{near:?}");
        }
    }

    #[test]
    fn a_dark_board_lights_nothing() {
        let (lit, _) = shine(&DARK, |_| Rgb::BLACK);
        let (x, y) = (SIZE.0 as f32 / 4.0, SIZE.1 as f32 / 4.0);
        let above = lit.page.at(x, 12.0);
        for (got, page) in above.iter().zip(floats(DARK.page)) {
            assert!((got - page).abs() < 0.5, "{above:?}");
        }
        assert_eq!(lit.plate.at(x, y), floats(DARK.plate));
    }

    #[test]
    fn the_plate_takes_the_colour_of_the_keys_near_it() {
        let (lit, place) = shine(&DARK, |x| {
            if x < 7.5 {
                Rgb::new(255, 0, 0)
            } else {
                Rgb::new(0, 0, 255)
            }
        });
        let at = |x: f32| {
            let u = place.unit as f32;
            let (x, y) = (place.x as f32 + x * u, place.y as f32 + 2.5 * u);
            lit.plate.at(x / 2.0, y / 2.0)
        };
        assert!(at(2.0)[0] > 2.0 * at(2.0)[2]);
        assert!(at(13.0)[2] > 2.0 * at(13.0)[0]);
    }
}
