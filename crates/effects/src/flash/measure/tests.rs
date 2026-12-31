//! What each measure counts, on one key fed with colours.

use led_core::Rgb;

use super::{GENERAL, HUE, Key, MEASURES, RED, SECOND, Sample, VALUE};
use crate::flash::MOST;

const OFF: Rgb = Rgb::BLACK;
const WHITE: Rgb = Rgb::WHITE;

/// Which measures count too many rises when the key goes from `a` to `b` and back, `times` a second, for three
/// seconds.
fn blinking(a: Rgb, b: Rgb, times: u32) -> [bool; MEASURES] {
    let half = SECOND / times / 2;
    let mut key = Key::default();
    let mut over = [false; MEASURES];
    for f in 0..3 * SECOND {
        let color = if (f / half).is_multiple_of(2) { a } else { b };
        let rose = key.frame(f, &Sample::of(color));
        for (m, rose) in rose.into_iter().enumerate() {
            over[m] |= rose && key.count(m) as usize > MOST;
        }
    }
    over
}

fn over(measures: &[usize]) -> [bool; MEASURES] {
    std::array::from_fn(|m| measures.contains(&m))
}

#[test]
fn three_a_second_pass_and_four_do_not() {
    assert_eq!(blinking(OFF, WHITE, 3), over(&[]));
    assert_eq!(blinking(OFF, WHITE, 5), over(&[VALUE, GENERAL]));
}

/// Each measure catches what the others let through.
#[test]
fn the_kinds_of_flash() {
    // Grey: the brightest channel moves 0.39, under 0.4, the luminance 0.13 from dark.
    let grey = Rgb::new(100, 100, 100);
    assert_eq!(blinking(OFF, grey, 5), over(&[GENERAL]));
    // Full blue is dim to the eye, 0.07 of luminance.
    assert_eq!(blinking(OFF, Rgb::new(0, 0, 255), 5), over(&[VALUE]));
    // Dim red against black: little light, a saturated red all the same.
    assert_eq!(blinking(OFF, Rgb::new(100, 0, 0), 5), over(&[RED]));
    // A red and a green of the same light: by both working definitions of a red flash.
    let kinds = blinking(Rgb::new(200, 0, 0), Rgb::new(0, 120, 0), 5);
    assert!(kinds[RED] && kinds[HUE] && !kinds[GENERAL], "{kinds:?}");
}

/// WCAG leaves out a swing whose darker state is above 0.8 of luminance. The app dims, and dimmed it is below.
#[test]
fn a_swing_between_two_bright_states_counts() {
    assert_eq!(
        blinking(Rgb::new(235, 235, 235), WHITE, 8),
        over(&[GENERAL])
    );
}

#[test]
fn what_is_no_flash() {
    // A step under each swing.
    assert_eq!(
        blinking(Rgb::new(0, 0, 100), Rgb::new(0, 0, 195), 8),
        over(&[])
    );
}

/// WCAG counts within any second, so four rises 0.9 s apart in all are too many and four over 1 s are not.
#[test]
fn the_second_slides() {
    let rises = |at: [u32; 4]| {
        let mut key = Key::default();
        let mut most = 0;
        for f in 0..200 {
            let color = if at.contains(&f) { WHITE } else { OFF };
            if key.frame(f, &Sample::of(color))[VALUE] {
                most = most.max(key.count(VALUE));
            }
        }
        most
    };
    assert_eq!(rises([10, 30, 50, 64]), 4);
    assert_eq!(rises([10, 30, 50, 70]), 3);
}
