//! What each measure counts, on one key fed with colours.

use led_core::Rgb;

use super::{Key, Kind, SECOND};

const OFF: Rgb = Rgb::BLACK;
const WHITE: Rgb = Rgb::WHITE;

/// The first flash too many when the key goes from `a` to `b` and back, `times` a second, for three seconds.
fn blinking(a: Rgb, b: Rgb, times: u32) -> Option<Kind> {
    let half = SECOND / times / 2;
    let mut key = Key::default();
    (0..3 * SECOND).find_map(|f| key.frame(f, if (f / half) % 2 == 0 { a } else { b }))
}

#[test]
fn three_a_second_pass_and_four_do_not() {
    assert_eq!(blinking(OFF, WHITE, 3), None);
    assert!(blinking(OFF, WHITE, 5).is_some());
}

/// Each measure catches what the others let through.
#[test]
fn the_kinds_of_flash() {
    // Grey: the brightest channel moves 0.33, under 0.4, the luminance 0.13 from dark.
    let grey = Rgb::new(100, 100, 100);
    assert_eq!(blinking(OFF, grey, 5), Some(Kind::General));
    // Full blue is dim to the eye, 0.07 of luminance.
    assert_eq!(blinking(OFF, Rgb::new(0, 0, 255), 5), Some(Kind::Value));
    // Dim red against black: little light, a saturated red all the same.
    assert_eq!(blinking(OFF, Rgb::new(100, 0, 0), 5), Some(Kind::Red));
    // A red and a green of the same light.
    assert_eq!(
        blinking(Rgb::new(200, 0, 0), Rgb::new(0, 120, 0), 5),
        Some(Kind::Red)
    );
}

#[test]
fn what_is_no_flash() {
    // The darker state is above 0.8: white twinkling near its top.
    assert_eq!(blinking(Rgb::new(235, 235, 235), WHITE, 8), None);
    // A step under each swing.
    assert_eq!(blinking(Rgb::new(0, 0, 100), Rgb::new(0, 0, 195), 8), None);
}

/// WCAG counts within any second, so four rises 0.9 s apart in all are too many and four over 1.1 s are not.
#[test]
fn the_second_slides() {
    let rises = |at: [u32; 4]| {
        let mut key = Key::default();
        (0..200).find_map(|f| key.frame(f, if at.contains(&f) { WHITE } else { OFF }))
    };
    assert!(rises([10, 30, 50, 64]).is_some());
    assert_eq!(rises([10, 30, 50, 70]), None);
}
