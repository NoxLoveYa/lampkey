//! The caps of a layout: their outlines in pixels, and the shading that turns a flat colour into a cap.
//!
//! The shading of a cap does not depend on its colour, so it is worked out once per shape ([`Stamp`]) and kept as
//! runs of equal pixels: painting a cap is then filling short lines.

use std::rc::Rc;

use led_core::{KeyId, Layout};

use super::place::Place;

/// Gap between a cap and the edge of its key, in key units; so are the lengths below.
const GAP: f32 = 0.035;
const RADIUS: f32 = 0.15;
/// The face of the cap lies inside its skirt: this far from the sides, the top and the bottom.
const FACE: [f32; 3] = [0.10, 0.055, 0.16];
const FACE_RADIUS: f32 = 0.11;

/// Pixels `x0..x1` by `y0..y1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Area {
    pub fn width(&self) -> i32 {
        self.x1 - self.x0
    }

    pub fn grow(&self, by: i32) -> Self {
        Self {
            x0: self.x0 - by,
            y0: self.y0 - by,
            x1: self.x1 + by,
            y1: self.y1 + by,
        }
    }

    /// The box as `[x0, y0, x1, y1]`, smaller by `side`, `top` and `bottom`.
    pub fn inset(&self, [side, top, bottom]: [f32; 3]) -> [f32; 4] {
        [
            self.x0 as f32 + side,
            self.y0 as f32 + top,
            self.x1 as f32 - side,
            self.y1 as f32 - bottom,
        ]
    }
}

/// Distance from a point to a box `[x0, y0, x1, y1]` with corners rounded by `[left, right]` radii: negative inside.
pub fn distance([x0, y0, x1, y1]: [f32; 4], radii: [f32; 2], x: f32, y: f32) -> f32 {
    let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
    let (dx, dy) = (x - (x0 + hw), y - (y0 + hh));
    let r = radii[usize::from(dx > 0.0)].min(hw).min(hh).max(0.0);
    let (qx, qy) = (dx.abs() - hw + r, dy.abs() - hh + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// How much of a pixel lies inside an outline that is `distance` from its middle.
pub fn cover(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// An outline: one rounded box, or two for the ISO Enter.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub areas: Vec<Area>,
    /// The left or right side runs into a neighbour: square corners there.
    pub joined: [bool; 2],
}

impl Shape {
    pub fn bounds(&self) -> Area {
        self.areas.iter().skip(1).fold(self.areas[0], |b, a| Area {
            x0: b.x0.min(a.x0),
            y0: b.y0.min(a.y0),
            x1: b.x1.max(a.x1),
            y1: b.y1.max(a.y1),
        })
    }

    fn inset_distance(&self, inset: [f32; 3], radius: f32, x: f32, y: f32) -> f32 {
        let radii = self.joined.map(|joined| if joined { 0.0 } else { radius });
        self.areas
            .iter()
            .map(|a| distance(a.inset(inset), radii, x, y))
            .fold(f32::MAX, f32::min)
    }

    /// Distance to the outline of a cap of unit `unit`, negative inside.
    pub fn distance(&self, unit: f32, x: f32, y: f32) -> f32 {
        self.inset_distance([0.0; 3], RADIUS * unit, x, y)
    }

    /// Where a cap of this shape hides all of the pixel rows `y` and `y + 1`, as ranges of x.
    pub fn hides(&self, unit: f32, y: i32) -> impl Iterator<Item = (i32, i32)> {
        let round = (RADIUS * unit).ceil() as i32;
        self.areas
            .iter()
            .filter(move |a| y >= a.y0 && y + 2 <= a.y1)
            .map(move |a| {
                let straight = y >= a.y0 + round && y + 2 <= a.y1 - round;
                let inset = if straight { 0 } else { round };
                (a.x0 + inset, a.x1 - inset)
            })
            .filter(|(from, to)| from < to)
    }

    fn moved(&self, dx: i32, dy: i32) -> Self {
        let areas = self.areas.iter().map(|a| Area {
            x0: a.x0 + dx,
            y0: a.y0 + dy,
            x1: a.x1 + dx,
            y1: a.y1 + dy,
        });
        Self {
            areas: areas.collect(),
            joined: self.joined,
        }
    }
}

/// `len` pixels of a cap that look the same: the colour times `scale` / 256, plus `add`, covering `cover` / 255 of
/// what is under them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub len: u16,
    pub scale: u16,
    pub add: u8,
    pub cover: u8,
}

/// The shading of one shape, row by row.
#[derive(Debug)]
pub struct Stamp {
    /// Of a shape whose bounds start at 0, 0.
    shape: Shape,
    pub rows: Vec<Vec<Run>>,
}

impl Stamp {
    fn new(shape: Shape, unit: f32) -> Self {
        let size = shape.bounds();
        let rows = (0..size.y1)
            .map(|y| {
                let mut runs: Vec<Run> = Vec::new();
                for x in 0..size.x1 {
                    let run = Self::shade(&shape, unit, x as f32 + 0.5, y as f32 + 0.5);
                    match runs.last_mut() {
                        Some(last) if Run { len: 1, ..*last } == run => last.len += 1,
                        _ => runs.push(run),
                    }
                }
                runs
            })
            .collect();
        Self { shape, rows }
    }

    fn shade(shape: &Shape, unit: f32, x: f32, y: f32) -> Run {
        let height = shape.bounds().y1 as f32;
        let inset = FACE.map(|v| v * unit);
        let [_, top, bottom] = inset;
        // The skirt, darker towards the bottom.
        let t = y / height;
        let dark = if t < 0.7 {
            0.05 + 0.12 * t / 0.7
        } else {
            0.17 + 0.23 * (t - 0.7) / 0.3
        };
        // The face: a shallow dish lit from above, so its near side is the bright one.
        let face = cover(shape.inset_distance(inset, FACE_RADIUS * unit, x, y));
        let t = ((y - top) / (height - top - bottom)).clamp(0.0, 1.0);
        let light = 0.04 + 0.16 * t;
        let line = Self::rim(shape, unit, x, y);
        let scale = ((1.0 - face) * (1.0 - dark) + face * (1.0 - light)) * (1.0 - line);
        let add = face * light * (1.0 - line) + line;
        Run {
            len: 1,
            scale: (scale * 256.0).round() as u16,
            add: (add * 255.0).floor() as u8,
            cover: (cover(shape.distance(unit, x, y)) * 255.0).round() as u8,
        }
    }

    /// The near edge of the face catches a thin line of light.
    fn rim(shape: &Shape, unit: f32, x: f32, y: f32) -> f32 {
        if unit < 18.0 {
            return 0.0;
        }
        let half = (unit * 0.01).max(0.4);
        let [side, _, bottom] = FACE.map(|v| v * unit);
        let ends = side + FACE_RADIUS * unit;
        let line = |a: &Area, x1: f32| {
            let along = (x - a.x0 as f32 - ends).min(x1 - x);
            cover(-along) * cover((y - a.y1 as f32 + bottom).abs() - half)
        };
        let last = &shape.areas[shape.areas.len() - 1];
        let mut rim = line(last, last.x1 as f32 - ends);
        if shape.areas.len() > 1 {
            // Only the part of the upper box that hangs over has an edge of its own.
            rim = rim.max(line(&shape.areas[0], last.x0 as f32 + side));
        }
        rim * 0.26
    }
}

pub struct Cap {
    pub shape: Shape,
    pub stamp: Rc<Stamp>,
    /// The keys (LEDs) under the cap, as indices into the layout, with the middle of each in pixels from the left of
    /// the cap: one, or the segments of a space bar.
    pub parts: Vec<(usize, f32)>,
    /// Empty on the space bar.
    pub label: String,
}

fn area([x, y, w, h]: [f32; 4], place: &Place) -> Area {
    let u = place.unit as f32;
    // One whole number for every gap, or neighbours of the same size would differ by a pixel.
    let gap = (2.0 * GAP * u).round().max(1.0) as i32;
    let start = |origin: i32, v: f32| origin + ((v + GAP) * u).round() as i32;
    let (x0, y0) = (start(place.x, x), start(place.y, y));
    Area {
        x0,
        y0,
        x1: (start(place.x, x + w) - gap).max(x0 + 1),
        y1: (start(place.y, y + h) - gap).max(y0 + 1),
    }
}

/// The boxes of a key: an Enter two rows high also covers the hole to its left in the upper row (ISO).
fn key_areas(layout: &Layout, index: usize, place: &Place) -> Vec<Area> {
    let key = &layout.keys[index];
    let [x, y, w, h] = key.rect;
    let whole = area(key.rect, place);
    if key.id != KeyId::Enter || h < 2.0 {
        return vec![whole];
    }
    let hole = layout
        .keys
        .iter()
        .filter(|k| k.rect[1] == y && k.rect[0] < x)
        .map(|k| x - (k.rect[0] + k.rect[2]))
        .fold(f32::MAX, f32::min);
    if hole > 0.0 && hole <= 0.5 {
        vec![area([x - hole, y, w + hole, 1.0], place), whole]
    } else {
        vec![whole]
    }
}

/// The outline of one key, for a mark on it. The segments of a space bar share a cap, each has its part of it.
pub fn key_shape(layout: &Layout, index: usize, place: &Place) -> Shape {
    let mut areas = key_areas(layout, index, place);
    let segment = |i: usize| layout.keys.get(i).is_some_and(|k| k.id.is_space_led());
    let joined = if segment(index) {
        [index > 0 && segment(index - 1), segment(index + 1)]
    } else {
        [false; 2]
    };
    if joined[1] {
        areas[0].x1 = area(layout.keys[index + 1].rect, place).x0;
    }
    Shape { areas, joined }
}

/// Every cap of the layout. The segments of a space bar are one.
pub fn caps(layout: &Layout, place: &Place) -> Vec<Cap> {
    let mut shapes: Vec<(Shape, Vec<usize>)> = Vec::new();
    let mut bar: Option<usize> = None;
    for (i, key) in layout.keys.iter().enumerate() {
        let areas = key_areas(layout, i, place);
        if key.id.is_space_led() {
            if let Some(at) = bar {
                let (shape, parts) = &mut shapes[at];
                shape.areas[0].x0 = shape.areas[0].x0.min(areas[0].x0);
                shape.areas[0].x1 = shape.areas[0].x1.max(areas[0].x1);
                parts.push(i);
                continue;
            }
            bar = Some(shapes.len());
        }
        let joined = [false; 2];
        shapes.push((Shape { areas, joined }, vec![i]));
    }

    let unit = place.unit as f32;
    let mut stamps: Vec<Rc<Stamp>> = Vec::new();
    shapes
        .into_iter()
        .map(|(shape, parts)| {
            let bounds = shape.bounds();
            let home = shape.moved(-bounds.x0, -bounds.y0);
            let known = stamps.iter().find(|s| s.shape == home).cloned();
            let stamp = known.unwrap_or_else(|| {
                stamps.push(Rc::new(Stamp::new(home, unit)));
                stamps[stamps.len() - 1].clone()
            });
            let first = &layout.keys[parts[0]];
            let space = first.id == KeyId::Space || first.id.is_space_led();
            let middle = |i: usize| {
                let [x, _, w, _] = layout.keys[i].rect;
                place.x as f32 + (x + w / 2.0) * unit - bounds.x0 as f32
            };
            Cap {
                shape,
                stamp,
                label: if space {
                    String::new()
                } else {
                    first.label.clone()
                },
                parts: parts.into_iter().map(|i| (i, middle(i))).collect(),
            }
        })
        .collect()
}

/// The face a legend stands on: its middle and its width.
pub fn legend_place(shape: &Shape, unit: f32) -> ((f32, f32), f32) {
    let main = shape.areas[shape.areas.len() - 1];
    let [x0, y0, x1, y1] = main.inset(FACE.map(|v| v * unit));
    (((x0 + x1) / 2.0, (y0 + y1) / 2.0), x1 - x0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::test_layout as wooting;

    fn place(layout: &Layout, unit: f32) -> Place {
        Place::fit(layout.size, (3000, 2000), 0.0, unit)
    }

    #[test]
    fn caps_never_touch_and_gaps_are_equal() {
        for name in [
            "60he-plus-ansi",
            "80he-iso",
            "80he-jis",
            "two-he-iso",
            "60he-v2-ansi-split",
            "uwu-rgb-ansi",
        ] {
            let layout = wooting(name);
            for unit in [4.0, 6.0, 14.0, 38.0, 58.0, 87.0] {
                let caps = caps(&layout, &place(&layout, unit));
                for (i, a) in caps.iter().enumerate() {
                    for b in &caps[i + 1..] {
                        for a in &a.shape.areas {
                            for b in &b.shape.areas {
                                let apart =
                                    a.x1 < b.x0 || b.x1 < a.x0 || a.y1 < b.y0 || b.y1 < a.y0;
                                assert!(apart, "{name} at {unit}: {a:?} touches {b:?}");
                            }
                        }
                    }
                }
            }
            // Every key of one unit is the same picture.
            let caps = caps(&layout, &place(&layout, 58.0));
            let ones = caps
                .iter()
                .filter(|c| layout.keys[c.parts[0].0].rect[2..] == [1.0, 1.0]);
            let mut widths: Vec<i32> = ones.map(|c| c.shape.bounds().width()).collect();
            widths.dedup();
            assert!(
                widths == [54] || name.starts_with("uwu"),
                "{name}: {widths:?}"
            );
        }
    }

    #[test]
    fn a_space_bar_is_one_cap_with_all_its_lights() {
        let layout = wooting("60he-plus-ansi");
        let place = place(&layout, 58.0);
        let caps = caps(&layout, &place);
        assert_eq!(caps.len(), layout.keys.len() - 3);
        let bar = caps.iter().find(|c| c.parts.len() == 4).expect("the bar");
        assert!(bar.label.is_empty());
        assert!(
            bar.parts.windows(2).all(|p| p[0].1 < p[1].1),
            "left to right"
        );
        // The marks of its segments tile the bar.
        let first = bar.parts[0].0;
        let marks: Vec<Shape> = (0..4)
            .map(|i| key_shape(&layout, first + i, &place))
            .collect();
        assert_eq!(marks[0].areas[0].x0, bar.shape.areas[0].x0);
        assert_eq!(marks[3].areas[0].x1, bar.shape.areas[0].x1);
        assert!(
            marks
                .windows(2)
                .all(|m| m[0].areas[0].x1 == m[1].areas[0].x0)
        );
        assert_eq!(marks[0].joined, [false, true]);
        assert_eq!(marks[2].joined, [true, true]);
        assert_eq!(marks[3].joined, [true, false]);
    }

    #[test]
    fn an_iso_enter_fills_the_hole_beside_it() {
        for name in ["60he-plus-iso", "80he-iso", "two-he-iso"] {
            let layout = wooting(name);
            let caps = caps(&layout, &place(&layout, 58.0));
            let enter = caps.iter().find(|c| c.shape.areas.len() == 2).unwrap();
            assert_eq!(enter.label, "Enter");
            let (upper, lower) = (enter.shape.areas[0], enter.shape.areas[1]);
            assert_eq!((upper.x1, upper.y0), (lower.x1, lower.y0));
            assert!(upper.x0 < lower.x0 && upper.y1 < lower.y1);
            // Clear outside the corner, solid across the seam of the two boxes.
            let d = |x: i32, y: i32| enter.shape.distance(58.0, x as f32, y as f32);
            assert!(d(upper.x0 + 3, lower.y1 - 9) > 3.0);
            assert!(d(lower.x0, upper.y0 + 20) < -10.0);
        }
        // An ANSI Enter and the tall keys of a number pad are plain boxes.
        let full = wooting("two-he-ansi");
        assert!(
            caps(&full, &place(&full, 58.0))
                .iter()
                .all(|c| c.shape.areas.len() == 1)
        );
    }

    #[test]
    fn a_stamp_covers_its_box_and_has_the_depth_of_a_cap() {
        let shape = Shape {
            areas: vec![Area {
                x0: 0,
                y0: 0,
                x1: 54,
                y1: 54,
            }],
            joined: [false; 2],
        };
        let stamp = Stamp::new(shape, 58.0);
        let at = |x: usize, y: usize| {
            let pixels: Vec<Run> = stamp.rows[y]
                .iter()
                .flat_map(|r| std::iter::repeat_n(*r, usize::from(r.len)))
                .collect();
            assert_eq!(pixels.len(), 54);
            pixels[x]
        };
        assert_eq!(at(0, 0).cover, 0, "the corner is clear");
        assert_eq!(at(27, 0).cover, 255, "a straight edge is sharp");
        assert_eq!(at(0, 27).cover, 255);
        let shown = |r: Run, c: u32| c * u32::from(r.scale) / 256 + u32::from(r.add);
        for colour in [44, 200, 255] {
            let (face, side, front) = (at(27, 20), at(2, 27), at(27, 52));
            assert!(shown(face, colour) > shown(side, colour));
            assert!(shown(side, colour) > shown(front, colour));
        }
        // No pixel can leave the range of a channel, and a row is a few runs, not 54 pixels.
        assert!(stamp.rows.iter().flatten().all(|r| shown(*r, 255) <= 255));
        assert!(stamp.rows.iter().all(|r| r.len() < 30));
    }
}
