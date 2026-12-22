//! What is under the caps: the lit page, the case with the strip under it, and the plate.
//!
//! The three lit fields are drawn in blocks of 2 x 2 pixels, side by side and never over each other. The rounded
//! corners are the only place where they mix, a short list of pixels worked out once.

use slint::Rgb8Pixel;

use super::{
    caps::{Cap, cover, distance},
    floats,
    light::Lit,
    material::Material,
    mix,
    paint::{blend, pixel},
    place::{Place, RIM, even},
};

const CASE_RADIUS: f32 = 0.30;
/// Height of the strip under the case.
const LIP: f32 = 0.15;
/// The plate shows this far around the keys.
const PLATE_RIM: f32 = 0.05;
const PLATE_RADIUS: f32 = 0.16;

/// The layers from the page upwards.
#[derive(Clone, Copy, PartialEq)]
enum Layer {
    Lip,
    Case,
    Plate,
}

/// A rounded box in whole, even pixels.
#[derive(Clone, Copy)]
struct Outline {
    rect: [i32; 4],
    radius: f32,
}

impl Outline {
    fn cover(&self, x: i32, y: i32) -> f32 {
        let rect = self.rect.map(|v| v as f32);
        cover(distance(
            rect,
            [self.radius; 2],
            x as f32 + 0.5,
            y as f32 + 0.5,
        ))
    }

    /// The blocks of block row `row` that lie wholly inside, as a range.
    fn blocks(&self, row: i32) -> Option<(i32, i32)> {
        let [x0, y0, x1, y1] = self.rect;
        if 2 * row < y0 || 2 * row >= y1 {
            return None;
        }
        // Left and right are mirrored, so the left end tells both.
        let whole = |block: i32| {
            [(0, 0), (0, 1)]
                .iter()
                .all(|&(dx, dy)| self.cover(2 * block + dx, 2 * row + dy) > 0.998)
        };
        let (first, end) = (x0 / 2, x1 / 2);
        let start = (first..(first + end) / 2).find(|&b| whole(b))?;
        Some((start, first + end - start))
    }
}

struct Corner {
    x: u32,
    y: u32,
    layer: Layer,
    cover: f32,
}

pub struct Case {
    /// Per block row, the blocks where the strip, the case and the plate begin, and where they end in reverse order.
    rows: Vec<[usize; 6]>,
    /// Per block row, the blocks of the plate that no cap hides.
    plate: Vec<Vec<(usize, usize)>>,
    corners: Vec<Corner>,
    /// The light on the top edge: index of the pixel and strength, 0 to 256.
    edge: Vec<(u32, u32)>,
    edge_color: Rgb8Pixel,
    lip: Rgb8Pixel,
}

impl Case {
    pub fn new(size: [f32; 2], place: &Place, material: &Material, caps: &[Cap]) -> Self {
        let unit = place.unit as f32;
        let around = |rim: f32| {
            let rim = even(rim * unit);
            [
                place.x - rim,
                place.y - rim,
                even(place.x as f32 + size[0] * unit) + rim,
                even(place.y as f32 + size[1] * unit) + rim,
            ]
        };
        let case = Outline {
            rect: around(RIM),
            radius: CASE_RADIUS * unit,
        };
        let [x0, y0, x1, y1] = case.rect;
        let lip = Outline {
            rect: [x0, y0, x1, y1 + even(LIP * unit).max(2)],
            ..case
        };
        let plate = Outline {
            rect: around(PLATE_RIM),
            radius: PLATE_RADIUS * unit,
        };

        let (width, height) = (place.width as i32, place.height as i32);
        let (columns, middle) = ((width + 1) / 2, (y0 + y1) / 2);
        let mut rows = Vec::new();
        let mut corners = Vec::new();
        for row in 0..(height + 1) / 2 {
            // The strip and the case share the upper corners: only the lower half has a strip.
            let lower = 2 * row >= middle;
            let mut cuts = [columns, columns, columns, columns, columns, columns];
            let mut outer = (columns, columns);
            for (i, (outline, layer)) in [
                (if lower { lip } else { case }, Layer::Lip),
                (case, Layer::Case),
                (plate, Layer::Plate),
            ]
            .into_iter()
            .enumerate()
            {
                let inner = outline.blocks(row).unwrap_or((outer.1, outer.1));
                let clip = |v: i32| v.clamp(0, columns);
                (cuts[i], cuts[5 - i]) = (clip(inner.0), clip(inner.1));
                outer = inner;
                if layer == Layer::Lip && !lower {
                    continue;
                }
                let [left, top, right, bottom] = outline.rect;
                for y in (2 * row).max(top)..(2 * row + 2).min(bottom).min(height) {
                    let round = outline.radius.ceil() as i32 + 1;
                    if y > top + round && y < bottom - round {
                        continue;
                    }
                    let ends = (left..left + round).chain(right - round..right);
                    for x in ends.filter(|x| (0..width).contains(x)) {
                        let inside = x / 2 >= inner.0 && x / 2 < inner.1;
                        let cover = outline.cover(x, y);
                        if !inside && cover > 0.002 {
                            corners.push(Corner {
                                x: x as u32,
                                y: y as u32,
                                layer,
                                cover,
                            });
                        }
                    }
                }
            }
            rows.push(cuts.map(|v| v as usize));
        }

        let plate = rows
            .iter()
            .enumerate()
            .map(|(row, cuts)| seen(caps, unit, row, cuts[2], cuts[3]))
            .collect();
        Self {
            rows,
            plate,
            corners,
            edge: edge_light(&case, place, material.edge.1),
            edge_color: pixel(floats(material.edge.0)),
            lip: pixel(floats(material.lip)),
        }
    }

    /// Fills the whole picture, `width` pixels a row.
    pub fn paint(&self, lit: &mut Lit, out: &mut [Rgb8Pixel], width: usize) {
        let lines = self.rows.iter().zip(&self.plate);
        for (y, (rows, (cuts, seen))) in out.chunks_mut(2 * width).zip(lines).enumerate() {
            let [lip, case, plate, plate_end, case_end, lip_end] = *cuts;
            let (first, second) = rows.split_at_mut(width);
            lit.page.draw(first, y, 0, lip);
            lit.case.draw(first, y, case, plate);
            for &(from, to) in seen {
                lit.plate.draw(first, y, from, to);
            }
            lit.case.draw(first, y, plate_end, case_end);
            lit.page.draw(first, y, lip_end, width.div_ceil(2));
            for (from, to) in [(lip, case), (case_end, lip_end)] {
                first[(2 * from).min(width)..(2 * to).min(width)].fill(self.lip);
            }
            if !second.is_empty() {
                second.copy_from_slice(first);
            }
        }
        for corner in &self.corners {
            let at = (corner.y as usize) * width + corner.x as usize;
            let (x, y) = (corner.x as f32 / 2.0, corner.y as f32 / 2.0);
            let over = match corner.layer {
                Layer::Lip => floats(led_core::Rgb::new(self.lip.r, self.lip.g, self.lip.b)),
                Layer::Case => lit.case.at(x, y),
                Layer::Plate => lit.plate.at(x, y),
            };
            let under = out[at];
            let under = [under.r, under.g, under.b].map(f32::from);
            out[at] = pixel(mix(under, over, corner.cover));
        }
        for &(at, strength) in &self.edge {
            blend(&mut out[at as usize], self.edge_color, strength);
        }
    }
}

/// The blocks `from..to` of a block row without the ones under caps.
fn seen(caps: &[Cap], unit: f32, row: usize, from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut hidden: Vec<(i32, i32)> = caps
        .iter()
        .flat_map(|c| c.shape.hides(unit, 2 * row as i32))
        .collect();
    hidden.sort_unstable();
    let mut out = Vec::new();
    let mut at = from;
    for (start, end) in hidden {
        // Only whole blocks are hidden.
        let start = (start.max(0) as usize).div_ceil(2).min(to);
        let end = (end.max(0) as usize / 2).min(to);
        if start > at {
            out.push((at, start));
        }
        at = at.max(end);
    }
    if at < to {
        out.push((at, to));
    }
    out
}

/// The light on the upper edge of the case, gone at the end of its corners.
fn edge_light(case: &Outline, place: &Place, strength: f32) -> Vec<(u32, u32)> {
    let unit = place.unit as f32;
    let thick = (unit * 0.018).max(1.0);
    let [x0, y0, x1, y1] = case.rect;
    let mut out = Vec::new();
    for y in y0.max(0)..(y0 + case.radius as i32).min(place.height as i32) {
        let fade = 1.0 - (y - y0) as f32 / case.radius;
        for x in x0.max(0)..x1.min(place.width as i32) {
            // Under the first rows there is only the edge at both ends.
            if y > y0 + thick as i32 && x > x0 + case.radius as i32 && x < x1 - case.radius as i32 {
                continue;
            }
            let rect = [x0, y0, x1, y1].map(|v| v as f32);
            let d = distance(rect, [case.radius; 2], x as f32 + 0.5, y as f32 + 0.5);
            let line = cover((d + thick / 2.0).abs() - thick / 2.0) * case.cover(x, y);
            let strength = (line * fade * strength * 256.0) as u32;
            if strength > 1 {
                out.push((y as u32 * place.width + x as u32, strength));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{light::Glow, material::DARK, test_layout};
    use led_core::Rgb;

    #[test]
    fn every_pixel_is_drawn_at_any_size_and_the_layers_are_where_they_belong() {
        let layout = test_layout("60he-plus-ansi");
        for (w, h, unit) in [
            (1100, 421, 58.0),
            (333, 171, 16.0),
            (97, 41, 6.0),
            (5, 3, 9.0),
        ] {
            let place = Place::fit(layout.size, (w, h), 0.0, unit);
            let (mut glow, mut lit) = Glow::new(&layout, &place, &DARK, DARK.page, true);
            glow.shine(&vec![Rgb::BLACK; layout.keys.len()], &mut lit);
            let case = Case::new(layout.size, &place, &DARK, &[]);
            let unset = Rgb8Pixel { r: 1, g: 2, b: 3 };
            let mut out = vec![unset; (w * h) as usize];
            case.paint(&mut lit, &mut out, w as usize);
            assert!(!out.contains(&unset), "{w}x{h}");
            if unit < 16.0 {
                continue;
            }
            let at = |x: f32, y: f32| {
                let u = place.unit as f32;
                let (x, y) = (place.x as f32 + x * u, place.y as f32 + y * u);
                out[y as usize * w as usize + x as usize]
            };
            let near = |p: Rgb8Pixel, c: Rgb| {
                p.r.abs_diff(c.r) <= 2 && p.g.abs_diff(c.g) <= 2 && p.b.abs_diff(c.b) <= 2
            };
            assert!(near(at(7.0, 2.5), DARK.plate), "{:?}", at(7.0, 2.5));
            assert!(near(at(7.0, 5.2), DARK.case[1]), "{:?}", at(7.0, 5.2));
            assert!(near(at(7.0, 5.0 + RIM + 0.07), DARK.lip));
            assert!(at(7.0, -0.2).r > at(7.0, 5.2).r, "lighter at the top");
        }
    }

    #[test]
    fn a_close_up_runs_off_the_picture() {
        let layout = test_layout("80he-ansi");
        let place = Place::close_up(layout.size, (326, 179), super::super::Crop::Letters);
        let (mut glow, mut lit) = Glow::new(&layout, &place, &DARK, DARK.sheet, false);
        glow.shine(&vec![Rgb::WHITE; layout.keys.len()], &mut lit);
        let mut out = vec![Rgb8Pixel::default(); 326 * 179];
        Case::new(layout.size, &place, &DARK, &[]).paint(&mut lit, &mut out, 326);
        assert!(out.iter().all(|p| p.r > 60), "lit plate everywhere");
    }
}
