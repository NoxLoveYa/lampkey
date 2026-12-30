//! Whether a stack of layers flashes faster than WCAG 2.3.1 allows, on what reaches the keys. Shared presets are held
//! to it before the owner is asked (`cargo xtask share`), since a stranger's preset must not trigger seizures.
//!
//! The area of WCAG's exception is taken as the whole keyboard: any one key that flashes too often fails. More than
//! [`MOST`] of any of these within a second is too many:
//!
//! - a rise of the brightest channel by 0.4 of full after a fall as large (the measure the scenes are built to);
//! - a general flash: relative luminance up by 0.1 after a fall as large, the darker state below 0.8;
//! - a red flash: the same of a saturated red, `R / (R + G + B) >= 0.8` in linear light, in either state, by WCAG's
//!   two working definitions, `(R - G - B) * 320` changing by more than 20 or the CIE 1976 UCS chromaticity by
//!   more than 0.2.
//!
//! Plus the board as a whole must not jump from dark to bright within 100 ms.

mod measure;
mod play;

pub use play::{Flash, Scope, Verdict, check};

/// The most flashes of one kind within a second.
pub const MOST: usize = 3;
