//! Whether a stack of layers flashes more than WCAG 2.3.1 allows, on what reaches the keys. Shared presets are held
//! to it before the owner is asked (`cargo xtask share`), since a stranger's preset must not trigger seizures.
//!
//! # What refuses and what warns
//!
//! A stack that breaks a rule with nobody typing, or from one key pressed or held on a board at rest, is refused
//! ([`Verdict::Flashes`]). One that needs several presses for it, also seconds apart, is typing: it is for the owner
//! to decide ([`Verdict::WhileTyping`]). The rules are the same in both.
//!
//! # WCAG's rule
//!
//! Content passes with at most [`MOST`] general and at most [`MOST`] red flashes within any second, or when "the
//! combined area of flashes occurring concurrently occupies no more than a total of .006 steradians within any 10
//! degree visual field" (<https://www.w3.org/TR/WCAG22/#dfn-general-flash-and-red-flash-thresholds>).
//!
//! - A general flash: relative luminance up by 0.1 after a fall as large. WCAG leaves out a pair whose darker state is
//!   above 0.8; it is counted here, as the app dims and dimmed it is below.
//! - A red flash: the same of a saturated red, `R / (R + G + B) >= 0.8` in linear light, in either state, by WCAG's
//!   two working definitions, `(R - G - B) * 320` changing by more than 20 or the CIE 1976 UCS chromaticity by more
//!   than 0.2.
//!
//! # The area on a keyboard
//!
//! - The viewer is near: 50 cm from the keys, straight on. The 10 degree field is then a circle of 4.4 cm radius, and
//!   0.006 steradian is 15 cm².
//! - A key takes its whole place in the layout, `rect` in units of 19.05 mm, gaps included: 3.6 cm² for a key of one
//!   unit, so the area is 4.1 units. A space bar counts by what of it lies in the circle.
//! - A lit key's light spills past its own place, so 3.5 units are taken, not 4.1: three keys of one unit may flash at
//!   once, four side by side may not.
//! - Keys are squares far larger than 0.1 degree, so WCAG's exception for a fine checkerboard never applies.
//!
//! # "At the same time"
//!
//! WCAG gives no window, so both readings are held, and either one fails:
//!
//! - keys: keys that each flash more than [`MOST`] times a second, within the same second, add up, in step or not.
//! - areas in turns: in each circle, the area of the keys that got brighter within the last 100 ms, less the area of
//!   those that got darker, whichever keys they are. A change of more than the area up, then down, more than [`MOST`]
//!   times a second fails, though no key alone does. The circle's light has to go the same way, by at least what that
//!   area gains from 0.1 of luminance (or that much red). Light that moves across the board, rain or stars brighten
//!   about as much as they darken and do not count; areas that take turns with a dark gap between them do.
//!   Keys that darken a little would hold that difference down at full light and no longer count on a dimmed board,
//!   so it is also counted on the frame dimmed as the app dims it, to 90 to 40 % in steps of 10 and to the look's own
//!   brightness, each on its own.
//!
//! # Beside WCAG
//!
//! No one key may go from dark to bright more than [`MOST`] times a second by its brightest channel (a rise of 0.4 of
//! full after a fall as large, the measure the scenes are built to), and the board as a whole must not jump from dark
//! to bright within 100 ms.

mod area;
mod hands;
mod measure;
mod play;
mod watch;

pub use hands::Hands;
pub use play::{Flash, Scope, Verdict, check};

/// The most flashes of one kind within a second.
pub const MOST: usize = 3;

/// The rule a stack breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// One key goes from dark to bright too often, by its brightest channel.
    Brightness,
    /// Keys that cover more than the area each make too many general flashes.
    General,
    /// No key alone does, but areas take turns and make too many general flashes.
    GeneralInTurns,
    /// Keys that cover more than the area each make too many red flashes.
    Red,
    /// No key alone does, but areas take turns and make too many red flashes.
    RedInTurns,
    /// The board as a whole jumps from dark to bright.
    Jump,
}
