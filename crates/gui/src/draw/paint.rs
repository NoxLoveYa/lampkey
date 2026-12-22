//! Putting caps and legends into the pixels.

use slint::Rgb8Pixel;

use super::caps::{Cap, Run};

pub fn pixel(c: [f32; 3]) -> Rgb8Pixel {
    let [r, g, b] = c.map(|v| v.round() as u8);
    Rgb8Pixel { r, g, b }
}

/// `over` on `under` with a strength of 0 to 256.
pub fn blend(under: &mut Rgb8Pixel, over: Rgb8Pixel, strength: u32) {
    let channel = |u: u8, o: u8| {
        ((u32::from(u) * (256 - strength) + u32::from(o) * strength + 128) >> 8) as u8
    };
    *under = Rgb8Pixel {
        r: channel(under.r, over.r),
        g: channel(under.g, over.g),
        b: channel(under.b, over.b),
    };
}

fn shade(c: Rgb8Pixel, run: &Run) -> Rgb8Pixel {
    let (scale, add) = (u32::from(run.scale), u32::from(run.add));
    let channel = |v: u8| (((u32::from(v) * scale) >> 8) + add) as u8;
    Rgb8Pixel {
        r: channel(c.r),
        g: channel(c.g),
        b: channel(c.b),
    }
}

/// The picture being painted.
pub struct Canvas<'a> {
    pub pixels: &'a mut [Rgb8Pixel],
    pub width: usize,
}

impl Canvas<'_> {
    /// Draws a cap whose colour is `color(x)` at `x` pixels from its left. With `flat` that is one colour, which is
    /// the fast way.
    pub fn cap(&mut self, cap: &Cap, flat: bool, color: impl Fn(usize) -> Rgb8Pixel) {
        let bounds = cap.shape.bounds();
        let one = color(0);
        for (row, runs) in cap.stamp.rows.iter().enumerate() {
            let y = bounds.y0 + row as i32;
            let Some(line) = usize::try_from(y)
                .ok()
                .and_then(|y| self.pixels.get_mut(y * self.width..(y + 1) * self.width))
            else {
                continue;
            };
            let mut x = bounds.x0;
            for run in runs {
                let len = i32::from(run.len);
                let from = x.clamp(0, self.width as i32) as usize;
                let to = (x + len).clamp(0, self.width as i32) as usize;
                x += len;
                if run.cover == 0 {
                    continue;
                }
                let strength = u32::from(run.cover) + 1;
                if flat {
                    let shaded = shade(one, run);
                    if run.cover == 255 {
                        line[from..to].fill(shaded);
                    } else {
                        line[from..to]
                            .iter_mut()
                            .for_each(|p| blend(p, shaded, strength));
                    }
                } else {
                    for (i, p) in line[from..to].iter_mut().enumerate() {
                        let column = (from + i) as i32 - bounds.x0;
                        blend(p, shade(color(column as usize), run), strength);
                    }
                }
            }
        }
    }

    /// Draws the pixels of a mask (index and strength 0 to 256) in one colour.
    pub fn mask(&mut self, mask: &[(u32, u16)], color: Rgb8Pixel) {
        for &(at, strength) in mask {
            blend(&mut self.pixels[at as usize], color, u32::from(strength));
        }
    }
}
