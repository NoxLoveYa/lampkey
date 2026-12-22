//! The picture: rounded lit keycaps at their places on a dark case, 3 frames a row.

use std::{fs::File, io::BufWriter, path::Path};

use led_core::{Layout, Rgb};

const COLUMNS: usize = 3;
/// Pixels the sheet aims to be wide.
const WIDTH: f32 = 1600.0;
const MARGIN: usize = 12;
/// Above each frame: its time.
const LABEL: usize = 16;
const PAGE: Rgb = Rgb::new(4, 4, 5);
const CASE: Rgb = Rgb::new(14, 14, 16);
const CAP: Rgb = Rgb::new(30, 30, 34);
const TEXT: Rgb = Rgb::new(150, 150, 156);

/// One frame of the sheet.
pub struct Shot {
    /// Seconds.
    pub at: f64,
    /// Layout key order.
    pub colors: Vec<Rgb>,
    /// Keys that are down: outlined.
    pub held: Vec<bool>,
}

pub struct Image {
    width: usize,
    height: usize,
    /// RGB, row by row.
    pixels: Vec<u8>,
}

impl Image {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: [PAGE.r, PAGE.g, PAGE.b].repeat(width * height),
        }
    }

    /// A rectangle `[x, y, w, h]` with round corners, antialiased, `opacity` over what is there.
    fn rounded(&mut self, [x, y, w, h]: [f32; 4], radius: f32, color: Rgb, opacity: f32) {
        let span = |from: f32, len: f32, max: usize| {
            (from.floor().max(0.0) as usize)..((from + len).ceil().max(0.0) as usize).min(max)
        };
        for py in span(y, h, self.height) {
            for px in span(x, w, self.width) {
                // Distance to the rounded rectangle's edge, negative inside.
                let dx = (px as f32 + 0.5 - (x + w / 2.0)).abs() - (w / 2.0 - radius);
                let dy = (py as f32 + 0.5 - (y + h / 2.0)).abs() - (h / 2.0 - radius);
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
                let cover = (0.5 - d).clamp(0.0, 1.0) * opacity;
                if cover > 0.0 {
                    let i = (py * self.width + px) * 3;
                    for (old, new) in self.pixels[i..i + 3]
                        .iter_mut()
                        .zip([color.r, color.g, color.b])
                    {
                        *old = (f32::from(*old) * (1.0 - cover) + f32::from(new) * cover).round()
                            as u8;
                    }
                }
            }
        }
    }

    /// Digits and `.` in a 3 x 5 font, 2 pixels a dot.
    fn number(&mut self, x: usize, y: usize, text: &str) {
        const DIGITS: [u16; 10] = [
            0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757,
            0o75717,
        ];
        for (n, c) in text.chars().enumerate() {
            let glyph = match c.to_digit(10) {
                Some(d) => DIGITS[d as usize],
                None => 0o00002,
            };
            for row in 0..5 {
                for col in 0..3 {
                    if glyph >> (14 - row * 3 - col) & 1 == 1 {
                        let dot = [(x + n * 8 + col * 2) as f32, (y + row * 2) as f32, 2.0, 2.0];
                        self.rounded(dot, 0.0, TEXT, 1.0);
                    }
                }
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), png::EncodingError> {
        let file = BufWriter::new(File::create(path)?);
        let mut encoder = png::Encoder::new(file, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&self.pixels)
    }
}

/// An LED's light over the dark cap (screen blend).
fn lit(led: Rgb) -> Rgb {
    let screen =
        |cap: u8, led: u8| 255 - ((255 - u16::from(cap)) * (255 - u16::from(led)) / 255) as u8;
    Rgb::new(
        screen(CAP.r, led.r),
        screen(CAP.g, led.g),
        screen(CAP.b, led.b),
    )
}

pub fn sheet(layout: &Layout, shots: &[Shot]) -> Image {
    let [w, h] = layout.size;
    // Pixels per key unit; `w + 0.5` for the case's rim.
    let unit = (WIDTH / COLUMNS as f32 / (w + 0.5))
        .floor()
        .clamp(12.0, 64.0);
    let frame_w = ((w + 0.5) * unit).ceil() as usize;
    let frame_h = ((h + 0.5) * unit).ceil() as usize;
    let rows = shots.len().div_ceil(COLUMNS);
    let mut image = Image::new(
        MARGIN + COLUMNS * (frame_w + MARGIN),
        MARGIN + rows * (LABEL + frame_h + MARGIN),
    );
    for (n, shot) in shots.iter().enumerate() {
        let x = MARGIN + (n % COLUMNS) * (frame_w + MARGIN);
        let y = MARGIN + (n / COLUMNS) * (LABEL + frame_h + MARGIN);
        image.number(x, y, &format!("{:.2}", shot.at));
        let case = [x as f32, (y + LABEL) as f32, frame_w as f32, frame_h as f32];
        image.rounded(case, unit * 0.2, CASE, 1.0);
        for ((key, &color), &held) in layout.keys.iter().zip(&shot.colors).zip(&shot.held) {
            let [kx, ky, kw, kh] = key.rect;
            // The cap with `grow` pixels around it, `gap` being what the plain cap leaves free.
            let gap = unit * 0.06;
            let cap = |grow: f32| {
                [
                    x as f32 + (kx + 0.25) * unit + gap - grow,
                    (y + LABEL) as f32 + (ky + 0.25) * unit + gap - grow,
                    kw * unit - 2.0 * (gap - grow),
                    kh * unit - 2.0 * (gap - grow),
                ]
            };
            // Light spills a little round the cap.
            image.rounded(cap(gap), unit * 0.18, color, 0.35);
            if held {
                image.rounded(cap(2.0), unit * 0.18, Rgb::WHITE, 1.0);
            }
            image.rounded(cap(0.0), unit * 0.14, lit(color), 1.0);
        }
    }
    image
}
