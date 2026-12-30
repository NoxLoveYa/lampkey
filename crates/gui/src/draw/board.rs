//! One keyboard as a picture, with its light on the page around it.

use std::collections::BTreeMap;

use led_core::{KeyId, Layout, Rgb};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

use super::{
    caps::{Cap, caps, cover, distance, legend_place},
    case::Case,
    contrast::legend_ink,
    floats,
    glyphs::Typesetter,
    light::{Glow, Lit},
    marks::{Mark, Marks, rings},
    material::{Ground, Material},
    mix,
    paint::{Canvas, blend, pixel},
    place::Place,
};
use crate::geometry;

/// Share of its light the top face of a pressed key loses (mockup README "Key presses").
const PRESSED_DARKEN: f32 = 0.24;

/// How a board looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// The theme (`Tokens.dark`).
    pub dark: bool,
    /// The surface the keyboard stands on: the picture has its colour where no light falls.
    pub ground: Ground,
    /// The light fades to the plain ground at the edge of the picture, so no edge shows. Without it the light fills
    /// the picture, for a card.
    pub fade: bool,
    pub legends: bool,
    /// Radius of the corners of the picture in physical pixels; outside them is the page. 0: square.
    pub radius: f32,
    /// Physical pixels per logical one, for the width of the marks.
    pub scale: f32,
}

impl Style {
    /// The large keyboard of a screen.
    pub fn stage(dark: bool, scale: f32) -> Self {
        Self {
            dark,
            ground: Ground::Page,
            fade: true,
            legends: true,
            radius: 0.0,
            scale,
        }
    }

    /// A card with rounded corners, `radius` in logical pixels, that the light fills.
    pub fn card(dark: bool, scale: f32, radius: f32) -> Self {
        Self {
            dark,
            ground: Ground::Sheet,
            fade: false,
            legends: true,
            radius: radius * scale,
            scale,
        }
    }
}

/// Legends smaller than this many pixels per key unit are left out: they would be dirt, not letters.
const LEGENDS_FROM: i32 = 20;

/// A keyboard at one size, in one theme. Make a new one when either changes, or the layout.
pub struct Board {
    layout: Layout,
    place: Place,
    style: Style,
    material: &'static Material,
    glow: Glow,
    lit: Lit,
    case: Case,
    caps: Vec<Cap>,
    /// Per cap, the pixels of its legend with their strength.
    legends: Vec<Vec<(u32, u16)>>,
    /// What the legends show in place of what stands on the caps.
    labels: BTreeMap<KeyId, String>,
    marks: Marks,
    /// Per key of the layout: `marks` holds it down.
    held: Vec<bool>,
    /// Of a cap with several lights, drawn last: the colours by their middles, then one per column of the cap. Kept so
    /// that no frame allocates them.
    parts: Vec<(f32, [f32; 3])>,
    columns: Vec<Rgb8Pixel>,
    rings: Vec<Mark>,
    /// Pixels at the rounded corners of the picture, with the strength of the page over them.
    corners: Vec<(u32, u16)>,
    /// Two buffers in turn: Slint still shows the last picture while the next is drawn, and none is allocated or
    /// copied again.
    buffers: [SharedPixelBuffer<Rgb8Pixel>; 2],
    colors: Vec<Rgb>,
    shown: Option<Image>,
}

impl Board {
    pub fn new(layout: &Layout, place: Place, style: Style) -> Self {
        let material = Material::of(style.dark);
        let ground = material.ground(style.ground);
        let (glow, lit) = Glow::new(layout, &place, material, ground, style.fade);
        let (w, h) = (place.width as i32, place.height as i32);
        let mut caps = caps(layout, &place);
        caps.retain(|c| {
            let b = c.shape.bounds();
            b.x1 > 0 && b.y1 > 0 && b.x0 < w && b.y0 < h
        });
        let labels = BTreeMap::new();
        let legends = legends(layout, &caps, &labels, style, &place);
        let buffer = || SharedPixelBuffer::new(place.width, place.height);
        Self {
            layout: layout.clone(),
            place,
            style,
            material,
            glow,
            lit,
            case: Case::new(layout.size, &place, material, &caps),
            caps,
            legends,
            labels,
            marks: Marks::default(),
            held: vec![false; layout.keys.len()],
            parts: Vec::new(),
            columns: Vec::new(),
            rings: Vec::new(),
            corners: corners(&place, style.radius),
            buffers: [buffer(), buffer()],
            colors: Vec::new(),
            shown: None,
        }
    }

    pub fn place(&self) -> Place {
        self.place
    }

    /// Writes `labels` on their keys in place of what stands on the caps, and on the others that again: the layout
    /// stays as it is. The next [`Board::draw`] shows them.
    pub fn set_labels(&mut self, labels: &BTreeMap<KeyId, String>) {
        if self.labels != *labels {
            self.labels.clone_from(labels);
            self.legends = legends(&self.layout, &self.caps, labels, self.style, &self.place);
            self.shown = None;
        }
    }

    /// Marks keys. The next [`Board::draw`] shows them.
    pub fn set_marks(&mut self, marks: Marks) {
        if marks != self.marks {
            let Style { dark, scale, .. } = self.style;
            self.rings = rings(&marks, &self.layout, &self.place, dark, scale);
            let down = |k: &led_core::KeyDef| marks.down.contains(&k.id.base());
            self.held = self.layout.keys.iter().map(down).collect();
            self.marks = marks;
            self.shown = None;
        }
    }

    /// The key at a point in key units, as `BoardView` reports it.
    pub fn key_at(&self, x: f32, y: f32) -> Option<KeyId> {
        geometry::key_at(&self.layout, (x, y)).or_else(|| {
            // The hook of an ISO Enter reaches out of its rect.
            let u = self.place.unit as f32;
            let (x, y) = (self.place.x as f32 + x * u, self.place.y as f32 + y * u);
            let hook = |c: &&Cap| c.shape.areas.len() > 1 && c.shape.distance(u, x, y) < 0.0;
            let cap = self.caps.iter().find(hook)?;
            Some(self.layout.keys[cap.parts[0].0].id)
        })
    }

    /// The picture with `colors`, one per key of the layout (missing ones are dark). The same colours and marks
    /// as last time give the same image, which Slint does not draw again.
    pub fn draw(&mut self, colors: &[Rgb]) -> Image {
        if let Some(image) = self.shown.as_ref().filter(|_| self.colors == colors) {
            return image.clone();
        }
        self.colors.clear();
        self.colors.extend_from_slice(colors);
        self.buffers.swap(0, 1);
        let mut buffer = std::mem::replace(&mut self.buffers[0], SharedPixelBuffer::new(0, 0));
        self.paint(buffer.make_mut_slice());
        self.buffers[0] = buffer.clone();
        let image = Image::from_rgb8(buffer);
        self.shown = Some(image.clone());
        image
    }

    fn paint(&mut self, pixels: &mut [Rgb8Pixel]) {
        let width = self.place.width as usize;
        self.glow.shine(&self.colors, &mut self.lit);
        self.case.paint(&mut self.lit, pixels, width);

        let off = floats(self.material.off);
        let cap_color = |key: usize| -> [f32; 3] {
            let c = floats(self.colors.get(key).copied().unwrap_or(Rgb::BLACK));
            let dark = 1.0 - c[0].max(c[1]).max(c[2]) / 255.0;
            let held = self.held.get(key) == Some(&true);
            let light = if held { 1.0 - PRESSED_DARKEN } else { 1.0 };
            std::array::from_fn(|i| (off[i] * dark + c[i]).min(255.0) * light)
        };
        let mut canvas = Canvas { pixels, width };
        for (cap, legend) in self.caps.iter().zip(&self.legends) {
            let color = cap_color(cap.parts[0].0);
            if cap.parts.len() == 1 {
                let flat = pixel(color);
                canvas.cap(cap, true, |_| flat);
            } else {
                let parts = &mut self.parts;
                parts.clear();
                let lights = cap.parts.iter();
                parts.extend(lights.map(|&(key, middle)| (middle, cap_color(key))));
                let width = 0..cap.shape.bounds().width();
                self.columns.clear();
                self.columns
                    .extend(width.map(|x| pixel(along(parts, x as f32 + 0.5))));
                let columns = &self.columns;
                canvas.cap(cap, false, |x| columns[x]);
            }
            if !legend.is_empty() {
                // The middle of the face is a little lighter than the cap.
                let face = mix(color, [255.0; 3], 0.12);
                canvas.mask(legend, pixel(legend_ink(face)));
            }
        }
        for &(at, color, strength) in &self.rings {
            blend(&mut canvas.pixels[at as usize], color, u32::from(strength));
        }
        canvas.mask(&self.corners, pixel(floats(self.material.page)));
    }
}

/// The colour at `x` between the parts of a cap with several lights.
fn along(parts: &[(f32, [f32; 3])], x: f32) -> [f32; 3] {
    let next = parts.partition_point(|p| p.0 <= x);
    if next == 0 {
        return parts[0].1;
    }
    let (from, a) = parts[next - 1];
    match parts.get(next) {
        Some(&(to, b)) => mix(a, b, (x - from) / (to - from)),
        None => a,
    }
}

/// A label shrinks into its cap down to this size, in key units, then it is cut.
const SMALLEST_LABEL: f32 = 0.16;

/// The legend of every cap: its own, or the one of `labels` for its key. A space bar has none of its own, and all
/// its lights are one key.
fn legends(
    layout: &Layout,
    caps: &[Cap],
    labels: &BTreeMap<KeyId, String>,
    style: Style,
    place: &Place,
) -> Vec<Vec<(u32, u16)>> {
    if !style.legends || place.unit < LEGENDS_FROM {
        return vec![Vec::new(); caps.len()];
    }
    let mut typesetter = Typesetter::new();
    let floor = SMALLEST_LABEL * place.unit as f32;
    let print = |cap: &Cap| match labels.get(&layout.keys[cap.parts[0].0].id) {
        Some(label) => legend(&mut typesetter, label, floor, cap, place),
        // What the layouts have on their caps is short enough to shrink as far as it must.
        None => legend(&mut typesetter, &cap.label, 0.0, cap, place),
    };
    caps.iter().map(print).collect()
}

fn legend(
    typesetter: &mut Typesetter,
    text: &str,
    floor: f32,
    cap: &Cap,
    place: &Place,
) -> Vec<(u32, u16)> {
    let unit = place.unit as f32;
    let (middle, width) = legend_place(&cap.shape, unit);
    let (size, weight) = if text.chars().count() > 1 {
        (0.215, 500.0)
    } else {
        (0.27, 600.0)
    };
    let room = width - 0.08 * unit;
    typesetter
        .mask(text, (size * unit, floor), weight, room, middle)
        .into_iter()
        .filter(|&(x, y, _)| {
            (0..place.width as i32).contains(&x) && (0..place.height as i32).contains(&y)
        })
        .map(|(x, y, c)| (y as u32 * place.width + x as u32, u16::from(c) + 1))
        .collect()
}

fn corners(place: &Place, radius: f32) -> Vec<(u32, u16)> {
    let (w, h) = (place.width, place.height);
    let mut out = Vec::new();
    if radius <= 0.0 {
        return out;
    }
    let r = radius.ceil() as u32;
    for y in (0..h).filter(|y| *y < r || *y + r >= h) {
        for x in (0..w).filter(|x| *x < r || *x + r >= w) {
            let rect = [0.0, 0.0, w as f32, h as f32];
            let d = distance(rect, [radius; 2], x as f32 + 0.5, y as f32 + 0.5);
            let page = ((1.0 - cover(d)) * 256.0) as u16;
            if page > 0 {
                out.push((y * w + x, page));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::test_layout;

    fn board(style: Style) -> Board {
        let layout = test_layout("60he-plus-ansi");
        let place = Place::fit(layout.size, (700, 320), 40.0, 58.0);
        Board::new(&layout, place, style)
    }

    fn pixels(image: &Image) -> Vec<Rgb8Pixel> {
        image.to_rgb8().unwrap().as_slice().to_vec()
    }

    #[test]
    fn the_same_colours_are_the_same_picture_and_new_ones_are_not() {
        let mut b = board(Style::stage(true, 1.0));
        let red = vec![Rgb::new(255, 0, 0); b.layout.keys.len()];
        let mut other = red.clone();
        other[3] = Rgb::new(0, 0, 255);
        let first = b.draw(&red);
        assert!(b.draw(&red) == first, "nothing to redraw");
        let kept = pixels(&first);
        let second = b.draw(&other);
        assert!(second != first);
        assert_eq!(pixels(&first), kept, "a picture on screen never changes");
        assert_eq!(
            pixels(&b.draw(&red)),
            kept,
            "nothing is left of the frame before"
        );
        b.set_marks(Marks::default());
        assert!(b.draw(&red) == b.draw(&red));
        b.set_marks(Marks {
            hovered: Some(KeyId::KeyA),
            ..Marks::default()
        });
        assert_ne!(pixels(&b.draw(&red)), kept);
        b.set_marks(Marks::default());
        assert_eq!(pixels(&b.draw(&red)), kept);
    }

    #[test]
    fn a_label_stands_for_the_caps_own_until_it_goes_also_on_a_bar_of_several_lights() {
        let mut b = board(Style::stage(true, 1.0));
        let own = pixels(&b.draw(&[]));
        for key in [KeyId::CapsLock, KeyId::SpaceLed(1)] {
            b.set_labels(&BTreeMap::from([(key, "Mute".to_owned())]));
            assert!(pixels(&b.draw(&[])) != own, "{key}");
        }
        b.set_labels(&BTreeMap::new());
        assert!(pixels(&b.draw(&[])) == own);
    }

    #[test]
    fn a_held_key_is_darker_lit_or_not_and_comes_back() {
        for (dark, color) in [(true, Rgb::new(200, 100, 40)), (false, Rgb::BLACK)] {
            let mut b = board(Style::stage(dark, 1.0));
            let colors = vec![color; b.layout.keys.len()];
            let up = pixels(&b.draw(&colors));
            let u = b.place.unit as f32;
            // On the face of the bar, which has no legend.
            let [x, y, w, _] = b.layout.key(KeyId::SpaceLed(2)).unwrap().rect;
            let (x, y) = (
                b.place.x as f32 + (x + w / 2.0) * u,
                b.place.y as f32 + (y + 0.4) * u,
            );
            let at = y as usize * 700 + x as usize;
            b.set_marks(Marks {
                down: vec![KeyId::Space],
                ..Marks::default()
            });
            let down = pixels(&b.draw(&colors));
            let sum = |p: Rgb8Pixel| u32::from(p.r) + u32::from(p.g) + u32::from(p.b);
            let (lit, held) = (sum(up[at]), sum(down[at]));
            assert!(held * 10 < lit * 9, "{held} of {lit}");
            b.set_marks(Marks::default());
            assert!(pixels(&b.draw(&colors)) == up);
        }
    }

    #[test]
    fn the_buffers_are_reused_once_the_screen_let_go_of_them() {
        let mut b = board(Style::stage(true, 1.0));
        let n = b.layout.keys.len();
        let mut shown = Image::default();
        let mut seen = Vec::new();
        for i in 0..6u8 {
            shown = b.draw(&vec![Rgb::new(i * 30, 9, 9); n]);
            seen.push(shown.to_rgb8().unwrap().as_slice().as_ptr());
        }
        drop(shown);
        assert_eq!(seen[2], seen[4]);
        assert_eq!(seen[3], seen[5]);
    }

    #[test]
    fn the_edge_of_the_picture_is_the_page() {
        for dark in [true, false] {
            let mut b = board(Style::stage(dark, 1.0));
            let out = pixels(&b.draw(&vec![Rgb::WHITE; b.layout.keys.len()]));
            let page = pixel(floats(Material::of(dark).page));
            for x in 0..700 {
                assert_eq!((out[x], out[319 * 700 + x]), (page, page));
            }
            for y in 0..320 {
                assert_eq!((out[y * 700], out[y * 700 + 699]), (page, page));
            }
        }
    }

    #[test]
    fn what_is_left_out_under_the_caps_is_never_seen() {
        for name in ["80he-iso", "two-he-ansi", "60he-v2-ansi-split"] {
            let layout = test_layout(name);
            for unit in [5.0, 17.0, 38.0, 87.0] {
                let place = Place::fit(layout.size, (2200, 800), 0.0, unit);
                let mut b = Board::new(&layout, place, Style::stage(true, 1.0));
                let colors = vec![Rgb::new(90, 200, 40); layout.keys.len()];
                let mut spared = vec![Rgb8Pixel::default(); 2200 * 800];
                b.colors = colors;
                b.paint(&mut spared);
                b.case = Case::new(layout.size, &place, b.material, &[]);
                let mut whole = vec![Rgb8Pixel::default(); 2200 * 800];
                b.paint(&mut whole);
                assert!(spared == whole, "{name} at {unit}");
            }
        }
    }

    #[test]
    fn a_card_is_round_and_light_fills_it() {
        let mut b = board(Style::card(true, 1.0, 12.0));
        let out = pixels(&b.draw(&vec![Rgb::new(255, 0, 0); b.layout.keys.len()]));
        assert_eq!(out[0], pixel(floats(Material::of(true).page)));
        assert!(out[350].r > 50 && out[350].g < 30, "{:?}", out[350]);
    }

    #[test]
    fn a_dark_key_is_a_cap_not_a_hole() {
        for dark in [true, false] {
            let mut b = board(Style::stage(dark, 1.0));
            let out = pixels(&b.draw(&[]));
            let u = b.place.unit as f32;
            let at = |x: f32, y: f32| {
                let (x, y) = (b.place.x as f32 + x * u, b.place.y as f32 + y * u);
                out[y as usize * 700 + x as usize]
            };
            // Beside the letter of the G key: lighter than the plate in the gap under it.
            let (face, gap) = (at(5.98, 2.3), at(6.25, 3.0));
            assert!(face.g > gap.g + 20, "{face:?} {gap:?}");
        }
    }

    #[test]
    fn the_hook_of_an_iso_enter_is_enter() {
        let layout = test_layout("80he-iso");
        let place = Place::fit(layout.size, (1200, 500), 40.0, 58.0);
        let b = Board::new(&layout, place, Style::stage(true, 1.0));
        let enter = layout.key(KeyId::Enter).unwrap().rect;
        assert_eq!(
            geometry::key_at(&layout, (enter[0] - 0.1, enter[1] + 0.5)),
            None
        );
        assert_eq!(b.key_at(enter[0] - 0.1, enter[1] + 0.5), Some(KeyId::Enter));
        assert_eq!(b.key_at(-3.0, 0.0), None);
    }
}
