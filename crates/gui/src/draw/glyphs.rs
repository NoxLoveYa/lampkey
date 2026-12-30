//! Legends as coverage masks, from the embedded Hanken Grotesk, or from a font of the system for a character it does
//! not have (the arrows, Japanese legends).

use std::cell::RefCell;

use slint::fontique_012::fontique;
use swash::{
    FontRef, Setting,
    scale::{Render, ScaleContext, Source},
    tag_from_bytes,
    zeno::Vector,
};

static FONT: &[u8] = include_bytes!(concat!(env!("NUK_UI_DIR"), "/fonts/HankenGrotesk.ttf"));

/// The scripts a legend can be in when the embedded font doesn't have it.
const SCRIPTS: [&[u8; 4]; 8] = [
    b"Hira", b"Hani", b"Hang", b"Cyrl", b"Arab", b"Hebr", b"Thai", b"Zsym",
];

/// The pixels a legend covers, each with its coverage.
pub type Mask = Vec<(i32, i32, u8)>;

struct System {
    collection: fontique::Collection,
    sources: fontique::SourceCache,
}

thread_local! {
    /// The fonts of the system, listed at the first character that needs one.
    static SYSTEM: RefCell<Option<System>> = const { RefCell::new(None) };
}

/// The first font of the system that has `c`.
fn system_font(c: char) -> Option<fontique::QueryFont> {
    SYSTEM.with(|system| {
        let mut system = system.borrow_mut();
        let System {
            collection,
            sources,
        } = system.get_or_insert_with(|| System {
            collection: fontique::Collection::new(fontique::CollectionOptions::default()),
            sources: fontique::SourceCache::default(),
        });
        SCRIPTS.iter().find_map(|script| {
            let mut found = None;
            let mut query = collection.query(sources);
            query.set_families([
                fontique::GenericFamily::SystemUi,
                fontique::GenericFamily::SansSerif,
            ]);
            query.set_fallbacks(fontique::FallbackKey::new(
                fontique::Script::from_bytes(**script),
                None,
            ));
            query.matches_with(|font| {
                let has = FontRef::from_index(font.blob.data(), font.index as usize)
                    .is_some_and(|f| f.charmap().map(c) != 0);
                if has {
                    found = Some(font.clone());
                    fontique::QueryStatus::Stop
                } else {
                    fontique::QueryStatus::Continue
                }
            });
            found
        })
    })
}

/// Draws the legends of one picture.
pub struct Typesetter {
    context: ScaleContext,
}

impl Typesetter {
    pub fn new() -> Self {
        Self {
            context: ScaleContext::new(),
        }
    }

    /// `text` at `size` pixels with its middle at `middle`: sideways by its width, up and down by its capitals. No
    /// wider than `room`: it shrinks, but not below `floor` pixels, where what does not fit is cut and ends in "…".
    /// Characters that no font has are left out.
    pub fn mask(
        &mut self,
        text: &str,
        (size, floor): (f32, f32),
        weight: f32,
        room: f32,
        middle: (f32, f32),
    ) -> Mask {
        let own = FontRef::from_index(FONT, 0).expect("the embedded font");
        let system: Vec<_> = text
            .chars()
            .map(|c| (own.charmap().map(c) == 0).then(|| system_font(c)))
            .collect();
        let mut glyphs: Vec<(FontRef, u16)> = text
            .chars()
            .zip(&system)
            .filter_map(|(c, system)| {
                let font = match system {
                    None => own,
                    Some(found) => {
                        let found = found.as_ref()?;
                        FontRef::from_index(found.blob.data(), found.index as usize)?
                    }
                };
                Some((font, font.charmap().map(c)))
            })
            .collect();
        let setting = Setting {
            tag: tag_from_bytes(b"wght"),
            value: weight,
        };
        let advance = |(font, glyph): &(FontRef, u16)| {
            let coords: Vec<_> = font.variations().normalized_coords([setting]).collect();
            font.glyph_metrics(&coords).scale(1.0).advance_width(*glyph)
        };
        let mut width: f32 = glyphs.iter().map(advance).sum();
        let mut size = size.min(room / width.max(0.01)).max(floor.min(size));
        // Wider than the room only at the floor. The margin is for the sum of the advances.
        if width * size > room + 0.01 {
            let dots = (own, own.charmap().map('\u{2026}'));
            width += advance(&dots);
            while width * size > room
                && let Some(last) = glyphs.pop()
            {
                width -= advance(&last);
            }
            glyphs.push(dots);
            size = size.min(room / width.max(0.01));
        }

        let capitals = own.metrics(&[]).scale(size).cap_height;
        let mut pen = middle.0 - width * size / 2.0;
        // The baseline on a whole pixel keeps the feet of the letters sharp.
        let baseline = (middle.1 + capitals / 2.0).round() as i32;
        let mut mask = Mask::new();
        for glyph in &glyphs {
            let mut scaler = self
                .context
                .builder(glyph.0)
                .size(size)
                .variations([setting])
                .build();
            let image = Render::new(&[Source::Outline])
                .offset(Vector::new(pen - pen.floor(), 0.0))
                .render(&mut scaler, glyph.1);
            if let Some(image) = image {
                let p = image.placement;
                let (x, y) = (pen.floor() as i32 + p.left, baseline - p.top);
                for (n, &cover) in image.data.iter().enumerate().filter(|(_, c)| **c > 0) {
                    let (n, w) = (n as i32, p.width as i32);
                    mask.push((x + n % w, y + n / w, cover));
                }
            }
            pen += advance(glyph) * size;
        }
        mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(mask: &Mask) -> [i32; 4] {
        let solid = mask.iter().filter(|p| p.2 > 90);
        solid.fold([999, 999, -999, -999], |b, p| {
            [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]
        })
    }

    #[test]
    fn a_legend_is_centred_and_a_heavier_weight_is_heavier() {
        let mut t = Typesetter::new();
        let ink = |m: &Mask| m.iter().map(|p| f32::from(p.2)).sum::<f32>();
        let regular = t.mask("H", (40.0, 0.0), 400.0, 99.0, (100.0, 50.0));
        let bold = t.mask("H", (40.0, 0.0), 700.0, 99.0, (100.0, 50.0));
        assert!(ink(&bold) > ink(&regular) * 1.25, "the weight axis works");
        let [x0, y0, x1, y1] = bounds(&bold);
        assert!((x0 + x1 + 1 - 200).abs() <= 2, "{x0}..{x1}");
        assert!((y0 + y1 + 1 - 100).abs() <= 2, "{y0}..{y1}");
    }

    #[test]
    fn a_long_legend_shrinks_into_its_cap() {
        let mut t = Typesetter::new();
        let [x0, _, x1, _] = bounds(&t.mask("Scroll Lock", (20.0, 0.0), 500.0, 40.0, (0.0, 0.0)));
        assert!(x1 - x0 <= 40 && x1 - x0 > 30, "{x0}..{x1}");
        // With a floor under its size it is cut there instead: still in the room, and still to be read.
        let [x0, y0, x1, y1] =
            bounds(&t.mask("Scroll Lock", (20.0, 16.0), 500.0, 40.0, (0.0, 0.0)));
        assert!(x1 - x0 <= 40 && y1 - y0 >= 10, "{x0}..{x1} {y0}..{y1}");
        assert!(t.mask("", (20.0, 0.0), 500.0, 40.0, (0.0, 0.0)).is_empty());
    }

    #[test]
    fn a_character_the_font_lacks_comes_from_the_system_or_not_at_all() {
        let mut t = Typesetter::new();
        let own = t.mask("Up", (20.0, 0.0), 500.0, 60.0, (0.0, 0.0));
        // A machine without fonts draws none: no box, no panic. Windows has both.
        for text in ["↑", "半", "Ж"] {
            let mask = t.mask(text, (20.0, 0.0), 500.0, 60.0, (0.0, 0.0));
            assert!(!cfg!(windows) || mask.len() > 20, "{text}");
        }
        assert!(own.len() > 20);
    }
}
