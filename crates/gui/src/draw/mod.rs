//! The drawn keyboard: a [`Board`] is one picture of a layout with its light on the page around it, a [`Cover`] the
//! small picture of a lighting. `ui/board.slint` shows a board and takes the pointer and the keys.
//!
//! What does not depend on the key colours is worked out once per size and theme, so a new frame costs a few
//! milliseconds at most.

mod board;
mod caps;
mod case;
mod contrast;
mod cover;
mod dither;
mod glyphs;
mod icon_mask;
mod light;
mod marks;
mod material;
mod names;
mod paint;
mod place;

use led_core::Rgb;

pub use board::{Board, Style};
pub use cover::{Cover, Framing};
pub use icon_mask::icon_masks;
pub use light::SOFT_TEXT_FROM;
pub use marks::Marks;
pub use material::Ground;
pub use names::board_keys;
pub use place::{Crop, Place};

fn floats(c: Rgb) -> [f32; 3] {
    [f32::from(c.r), f32::from(c.g), f32::from(c.b)]
}

/// The nearest colour with whole channels.
fn rounded(c: [f32; 3]) -> Rgb {
    let [r, g, b] = c.map(|v| v.round() as u8);
    Rgb::new(r, g, b)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// A layout of a real board, by its file name.
#[cfg(test)]
fn test_layout(name: &str) -> led_core::Layout {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../provider-wooting/layouts/wooting"
    );
    let json = std::fs::read_to_string(format!("{folder}/{name}.json")).unwrap();
    led_core::Layout::from_json(&json).unwrap()
}
