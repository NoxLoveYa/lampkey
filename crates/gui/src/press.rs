//! A pressed key cap: the colour it is drawn in (the top face darkens by 24 %, mockup README "Key presses").
//! The 2 px sink and the 60 ms down / 140 ms up easing are drawn by `ui/keyboard.slint`.

use led_core::Rgb;

/// Share of its light a pressed key's top face loses.
pub const DARKEN: f32 = 0.24;

/// The face colour of a cap showing `color`, pressed or not.
pub fn face(color: Rgb, down: bool) -> Rgb {
    if !down {
        return color;
    }
    let k = 1.0 - DARKEN;
    let ch = |v: u8| (f32::from(v) * k).round() as u8;
    Rgb::new(ch(color.r), ch(color.g), ch(color.b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pressed_face_is_darker_and_an_unpressed_one_untouched() {
        let c = Rgb::new(200, 100, 50);
        assert_eq!(face(c, false), c);
        assert_eq!(face(c, true), Rgb::new(152, 76, 38));
        assert_eq!(face(Rgb::BLACK, true), Rgb::BLACK);
        assert_eq!(face(Rgb::WHITE, true), Rgb::new(194, 194, 194));
    }
}
