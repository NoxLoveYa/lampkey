//! What the 5075 V3 HE takes besides: the mode that shows a streamed colour, that colour, and the lighting it gets when
//! its own is not known.

use led_core::Rgb;

use super::{Lighting, Report};

/// The mode that shows the colour the computer streams ("screen sync").
pub const LIVE: Lighting = Lighting([21, 0, 4, 0, 0, 0, 0]);
/// The built-in fixed colour, in white. Of its options nibble, 8 is the colour of the packet and 7 rainbow.
pub const DEFAULT: Lighting = Lighting([1, 0, 4, 8, 255, 255, 255]);
/// Streams one colour; the keyboard does not save it.
pub const COLOUR: u8 = 0x0E;

impl Report {
    /// The colour of the whole board, in [`LIVE`].
    pub fn colour(colour: Rgb) -> Self {
        Self::new(&[COLOUR, colour.r, colour.g, colour.b], 7)
    }
}
