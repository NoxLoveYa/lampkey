//! The rings on the keys: selected, under the pointer, and at the keyboard cursor. Each is two lines, one in the
//! ink of the theme and one in its opposite, so one of them stands out on any key colour.

use led_core::{KeyId, Layout, Rgb};
use slint::Rgb8Pixel;

use super::{
    caps::{Shape, cover, key_shape},
    floats,
    material::Material,
    paint::pixel,
    place::Place,
};

/// What is marked on a board.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    pub selected: Vec<KeyId>,
    pub hovered: Option<KeyId>,
    /// The keyboard cursor. Set it only while the board shows its focus (`BoardView.ring`).
    pub focused: Option<KeyId>,
    /// Keys held on the real keyboard: their caps are drawn pressed. A held Space is all its lights.
    pub down: Vec<KeyId>,
    /// The tool acts on one light of a space bar: the pointer and the cursor ring that one, not the whole bar.
    pub one_light: bool,
}

/// A line along the outline of a key: from `inner` to `outer` pixels off its cap (negative: on the cap).
struct Line {
    inner: f32,
    outer: f32,
    color: Rgb8Pixel,
    strength: f32,
}

/// One pixel of a ring: its index, its colour and how strong it is, 0 to 256.
pub type Mark = (u32, Rgb8Pixel, u16);

/// The pixels of all rings, in the order they are drawn: focus over selection over hover.
pub fn rings(marks: &Marks, layout: &Layout, place: &Place, dark: bool, scale: f32) -> Vec<Mark> {
    let ink = pixel(floats(Material::of(dark).ink));
    let other = pixel(floats(if dark {
        Rgb::new(0x0f, 0x0e, 0x0d)
    } else {
        Rgb::WHITE
    }));
    // Whole pixels, or the straight parts of a ring are blurred.
    let px = |v: f32| (v * scale).round().max(1.0);
    let line = |inner: f32, outer: f32, color, strength| Line {
        inner,
        outer,
        color,
        strength,
    };
    let (thin, thick, off) = (px(1.0), px(2.0), px(3.0));
    let hover = [
        line(-thick, 0.0, ink, 0.62),
        line(-thick - thin, -thick, other, 0.30),
    ];
    let selected = [
        line(0.0, thin, other, 1.0),
        line(-thick, 0.0, ink, 1.0),
        line(-thick - thin, -thick, other, 0.85),
    ];
    let focused = [
        line(off - thin, off, other, 0.9),
        line(off, off + thick, ink, 1.0),
        line(off + thick, off + thick + thin, other, 0.9),
    ];

    let whole = crate::geometry::whole_keys(layout);
    let mut out = Vec::new();
    let mut ring = |key: KeyId, lines: &[Line], one_light: bool| {
        let (of, key) = if one_light {
            (layout, key)
        } else {
            (&whole, key.base())
        };
        for index in of.slots(key) {
            draw(&key_shape(of, index, place), lines, place, &mut out);
        }
    };
    let is_selected = |key: KeyId| marks.selected.iter().any(|s| s.base() == key.base());
    if let Some(key) = marks.hovered.filter(|&k| !is_selected(k)) {
        ring(key, &hover, marks.one_light);
    }
    let mut selected_keys: Vec<KeyId> = marks.selected.iter().map(|k| k.base()).collect();
    // The lights of a space bar need not be neighbours in the selection.
    selected_keys.sort_unstable();
    selected_keys.dedup();
    for key in &selected_keys {
        ring(*key, &selected, false);
    }
    if let Some(key) = marks.focused {
        ring(key, &focused, marks.one_light);
    }
    out
}

fn draw(shape: &Shape, lines: &[Line], place: &Place, out: &mut Vec<Mark>) {
    let unit = place.unit as f32;
    let reach = lines.iter().map(|l| l.outer).fold(0.0, f32::max);
    let depth = lines.iter().map(|l| -l.inner).fold(0.0, f32::max);
    let around = shape.bounds().grow(reach as i32 + 1);
    for y in around.y0.max(0)..around.y1.min(place.height as i32) {
        for x in around.x0.max(0)..around.x1.min(place.width as i32) {
            let d = shape.distance(unit, x as f32 + 0.5, y as f32 + 0.5);
            if d < -depth - 1.0 || d > reach + 1.0 {
                continue;
            }
            for line in lines {
                let middle = (line.inner + line.outer) / 2.0;
                let half = (line.outer - line.inner) / 2.0;
                let strength = cover((d - middle).abs() - half) * line.strength * 256.0;
                if strength >= 1.0 {
                    let at = y as u32 * place.width + x as u32;
                    out.push((at, line.color, strength as u16));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{contrast::ratio, test_layout};

    #[test]
    fn a_selected_key_stands_out_on_any_colour_and_leaves_its_legend_free() {
        let layout = test_layout("60he-plus-ansi");
        let place = Place::fit(layout.size, (1100, 420), 0.0, 58.0);
        for dark in [true, false] {
            let marks = Marks {
                selected: vec![KeyId::KeyG],
                ..Marks::default()
            };
            let pixels = rings(&marks, &layout, &place, dark, 1.0);
            let solid = |c: Rgb8Pixel| pixels.iter().filter(|p| p.1 == c && p.2 > 200).count();
            let mut colors: Vec<Rgb8Pixel> = Vec::new();
            for p in &pixels {
                if !colors.contains(&p.1) {
                    colors.push(p.1);
                }
            }
            assert_eq!(colors.len(), 2);
            assert!(colors.iter().all(|c| solid(*c) > 150));
            // The better of the two lines keeps 3:1 on every key colour (WCAG 1.4.11).
            let lines = colors.map_floats();
            for r in (0..=255).step_by(17) {
                for g in (0..=255).step_by(17) {
                    for b in (0..=255).step_by(17) {
                        let key = [r as f32, g as f32, b as f32];
                        let best = lines.iter().map(|l| ratio(*l, key)).fold(0.0, f32::max);
                        assert!(best >= 3.0, "{key:?}: {best}");
                    }
                }
            }
            let key = key_shape(&layout, layout.index_of(KeyId::KeyG).unwrap(), &place).bounds();
            let middle = key.grow(-12);
            assert!(pixels.iter().all(|p| {
                let (x, y) = ((p.0 % 1100) as i32, (p.0 / 1100) as i32);
                !(middle.x0..middle.x1).contains(&x) || !(middle.y0..middle.y1).contains(&y)
            }));
        }
    }

    trait MapFloats {
        fn map_floats(&self) -> Vec<[f32; 3]>;
    }

    impl MapFloats for Vec<Rgb8Pixel> {
        fn map_floats(&self) -> Vec<[f32; 3]> {
            self.iter()
                .map(|c| [c.r, c.g, c.b].map(f32::from))
                .collect()
        }
    }

    #[test]
    fn hover_and_selection_of_one_key_draw_the_selection_only() {
        let layout = test_layout("60he-plus-ansi");
        let place = Place::fit(layout.size, (1100, 420), 0.0, 58.0);
        let of = |hovered, selected: &[KeyId]| {
            let marks = Marks {
                selected: selected.to_vec(),
                hovered,
                ..Marks::default()
            };
            rings(&marks, &layout, &place, true, 1.0)
        };
        let key = KeyId::SpaceLed(2);
        assert_eq!(of(Some(key), &[key]), of(None, &[key]));
        assert!(!of(Some(key), &[]).is_empty());
        assert!(of(None, &[]).is_empty());
    }

    #[test]
    fn a_key_chosen_twice_gets_one_ring() {
        let layout = test_layout("60he-plus-ansi");
        let place = Place::fit(layout.size, (1100, 420), 0.0, 58.0);
        let drawn = |selected: &[KeyId]| {
            let marks = Marks {
                selected: selected.to_vec(),
                ..Marks::default()
            };
            rings(&marks, &layout, &place, true, 1.0).len()
        };
        let (two, four) = (KeyId::SpaceLed(2), KeyId::SpaceLed(4));
        assert_eq!(drawn(&[two, KeyId::KeyA, four]), drawn(&[two, KeyId::KeyA]));
    }

    #[test]
    fn a_space_bar_has_one_ring_except_under_a_tool_for_one_light() {
        let layout = test_layout("60he-plus-ansi");
        let place = Place::fit(layout.size, (1100, 420), 0.0, 58.0);
        let lights: Vec<KeyId> = (1..=5).map(KeyId::SpaceLed).collect();
        // The columns of the pixels of the rings: their first and last.
        let span = |marks: &Marks| {
            let pixels = rings(marks, &layout, &place, true, 1.0);
            let columns = pixels.iter().map(|p| p.0 % 1100);
            (columns.clone().min().unwrap(), columns.max().unwrap())
        };
        let hovered = |one_light| Marks {
            hovered: Some(lights[2]),
            one_light,
            ..Marks::default()
        };
        let selected = Marks {
            selected: lights.clone(),
            ..Marks::default()
        };
        let whole = span(&selected);
        // The ring under the pointer is thinner than that of a selected key.
        assert!(span(&hovered(false)).0.abs_diff(whole.0) <= 8);
        let (from, to) = span(&hovered(true));
        assert!(from > whole.0 + 58 && to + 58 < whole.1, "{from} {to}");
        // No line between two lights: a column in the middle of the bar has only the top and the bottom edge.
        let pixels = rings(&selected, &layout, &place, true, 1.0);
        let joint = span(&hovered(true)).0 + 2;
        let tall = pixels.iter().filter(|p| p.0 % 1100 == joint).count();
        assert!(tall < 16, "{tall} pixels in column {joint}");
        let cursor = Marks {
            focused: Some(lights[2]),
            one_light: true,
            ..Marks::default()
        };
        assert!(span(&cursor).0 > whole.0 + 58);
    }
}
