//! The colour wheel of the calibration's result step (`docs/SWITCHES.md` §5): white, which is no correction, in the
//! middle, the hue around it, the strength outwards. A place on it is `[x, y]` from the middle, 1 at the edge, `y` down
//! as on screen. Every correction a switch can hold is one place.

use led_core::switches::{GAIN_MIN, Gains, NEUTRAL};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// The strongest correction: one channel at `GAIN_MIN`.
const STRONGEST: f32 = 1.0 - GAIN_MIN;
/// The strength grows with this power of the way out. Most housings need up to a quarter: with 1.5 that has the inner
/// half of the wheel, four times the room for each step at the edge. With 2 the first steps from white would be too
/// small to see on the keyboard.
const CURVE: f32 = 1.5;
/// The hue at the right. Warm is right, cool left, green up and pink down, as the nine blocks lie.
const RIGHT: f32 = 30.0;

/// One step of an arrow key, and with Shift or of a page key.
pub const STEP: f32 = 0.04;
pub const PAGE: f32 = 0.16;

/// `at`, or the nearest place on the edge when it is outside.
pub fn inside(at: [f32; 2]) -> [f32; 2] {
    let far = at[0].hypot(at[1]);
    if !far.is_finite() {
        [0.0, 0.0]
    } else if far > 1.0 {
        at.map(|x| x / far)
    } else {
        at
    }
}

/// The correction at a place, the largest gain 1.0.
pub fn gains_at(at: [f32; 2]) -> Gains {
    let [x, y] = inside(at);
    let strength = STRONGEST * x.hypot(y).min(1.0).powf(CURVE);
    let sixth = (RIGHT + (-y).atan2(x).to_degrees()).rem_euclid(360.0) / 60.0;
    [5.0, 3.0, 1.0].map(|n| {
        let k = (n + sixth) % 6.0;
        1.0 - strength * k.min(4.0 - k).clamp(0.0, 1.0)
    })
}

/// Hue in degrees and strength (0 to 0.75) of a correction.
fn hue_and_strength(gains: Gains) -> (f32, f32) {
    let [r, g, b] = gains;
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let span = max - min;
    if span <= 0.0 {
        return (0.0, 0.0);
    }
    let sixth = if max == r {
        (g - b) / span
    } else if max == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    ((sixth * 60.0).rem_euclid(360.0), span / max)
}

/// The place of a correction.
pub fn place_of(gains: Gains) -> [f32; 2] {
    let (hue, strength) = hue_and_strength(gains);
    let far = (strength / STRONGEST).min(1.0).powf(1.0 / CURVE);
    let (sin, cos) = (hue - RIGHT).to_radians().sin_cos();
    [far * cos, -far * sin]
}

/// What the colour is called, and how strong it is: ("A little red", "24%"). White has no strength to tell.
pub fn words(gains: Gains) -> (String, String) {
    let (hue, strength) = hue_and_strength(gains);
    let percent = (strength * 100.0).round();
    if percent < 1.0 {
        return ("White".into(), String::new());
    }
    let name = match hue {
        h if h < 15.0 => "red",
        h if h < 42.0 => "orange",
        h if h < 75.0 => "yellow",
        h if h < 155.0 => "green",
        h if h < 195.0 => "turquoise",
        h if h < 255.0 => "blue",
        h if h < 290.0 => "purple",
        h if h < 345.0 => "pink",
        _ => "red",
    };
    let much = match percent {
        p if p <= 30.0 => "A little",
        p if p <= 50.0 => "Quite",
        _ => "Very",
    };
    (format!("{much} {name}"), format!("{percent}%"))
}

/// The wheel, `size` pixels of the screen wide. The edge is smooth on any ground.
pub fn picture(size: i32) -> Image {
    // Larger than any screen draws it.
    let size = size.clamp(1, 2048) as u32;
    let radius = size as f32 / 2.0;
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    for (i, pixel) in out.make_mut_slice().iter_mut().enumerate() {
        let middle = |n: u32| n as f32 + 0.5 - radius;
        let (x, y) = (middle(i as u32 % size), middle(i as u32 / size));
        let cover = (radius - x.hypot(y) + 0.5).clamp(0.0, 1.0);
        let [r, g, b] = if cover > 0.0 {
            gains_at([x / radius, y / radius])
        } else {
            NEUTRAL
        }
        .map(|gain| (gain * 255.0).round() as u8);
        *pixel = Rgba8Pixel::new(r, g, b, (cover * 255.0).round() as u8);
    }
    Image::from_rgba8(out)
}

#[cfg(test)]
mod tests {
    use led_core::switches::{check_gains, from_uv, to_uv};

    use super::*;

    fn near(a: &[f32], b: &[f32], within: f32) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() <= within)
    }

    #[test]
    fn a_place_is_one_correction_and_back() {
        for ring in 0..=20 {
            for turn in 0..72 {
                let (far, angle) = (ring as f32 / 20.0, (turn as f32 * 5.0).to_radians());
                let at = [far * angle.cos(), far * angle.sin()];
                let gains = gains_at(at);
                check_gains(gains).unwrap();
                assert_eq!(gains.iter().cloned().fold(0.0, f32::max), 1.0);
                assert!(near(&place_of(gains), &at, 2e-3), "{at:?} {gains:?}");
                // The sliders say the same colour, and no trip between the two moves the handle.
                let mut uv = to_uv(gains);
                for _ in 0..50 {
                    uv = to_uv(gains_at(place_of(from_uv(uv))));
                }
                assert!(near(&from_uv(uv), &gains, 1e-3), "{at:?} {gains:?}");
            }
        }
    }

    #[test]
    fn every_correction_has_a_place_up_to_the_limits() {
        let steps = || (0..=15).map(|i| GAIN_MIN + i as f32 * 0.05);
        for a in steps() {
            for b in steps() {
                for gains in [[1.0, a, b], [a, 1.0, b], [a, b, 1.0]] {
                    let at = place_of(gains);
                    assert!(at[0].hypot(at[1]) <= 1.0 + 1e-5, "{gains:?} {at:?}");
                    assert!(near(&gains_at(at), &gains, 1e-4), "{gains:?} {at:?}");
                }
            }
        }
        // Outside is the edge, and nonsense is white.
        assert!(near(&gains_at([5.0, 0.0]), &gains_at([1.0, 0.0]), 1e-6));
        assert_eq!(gains_at([f32::NAN, 0.0]), NEUTRAL);
        assert_eq!(gains_at([0.0, 0.0]), NEUTRAL);
        assert_eq!(place_of(NEUTRAL), [0.0, 0.0]);
    }

    #[test]
    fn the_middle_has_room_and_the_sides_are_those_of_the_blocks() {
        let owner = place_of([1.0, 0.76, 0.81]);
        let far = owner[0].hypot(owner[1]);
        assert!((0.4..0.55).contains(&far), "{far}");
        // Warm right, cool left, green up, pink down.
        let [warm, cool] = [[0.4, 0.0], [-0.4, 0.0]].map(|uv| place_of(from_uv(uv)));
        assert!(warm[0] > 0.3 && warm[1].abs() < 0.1, "{warm:?}");
        assert!(cool[0] < -0.3 && cool[1].abs() < 0.1, "{cool:?}");
        let [green, pink] = [[0.0, -0.4], [0.0, 0.4]].map(|uv| place_of(from_uv(uv)));
        assert!(green[1] < -0.3 && green[0].abs() < 0.1, "{green:?}");
        assert!(pink[1] > 0.3 && pink[0].abs() < 0.1, "{pink:?}");
        // One arrow from white is seen on the keyboard, whose channels have 32 or 64 steps.
        let [_, _, b] = gains_at([STEP * 2.0, 0.0]);
        assert!(b < 1.0 - 1.0 / 64.0, "{b}");
    }

    #[test]
    fn the_words_say_colour_and_strength() {
        let said = |gains| {
            let (words, share) = words(gains);
            format!("{words} {share}")
        };
        assert_eq!(said([1.0, 0.76, 0.81]), "A little red 24%");
        assert_eq!(said(NEUTRAL), "White ");
        assert_eq!(said([1.0, 1.0, 0.998]), "White ");
        assert_eq!(said([1.0, 0.8, 0.6]), "Quite orange 40%");
        assert_eq!(said([0.25, 1.0, 0.25]), "Very green 75%");
        assert_eq!(said([0.9, 0.94, 1.0]), "A little blue 10%");
        assert_eq!(said([1.0, 0.7, 0.95]), "A little pink 30%");
    }

    #[test]
    fn the_picture_is_round_with_a_smooth_edge() {
        let buffer = picture(156).to_rgba8().unwrap();
        let at = |x: usize, y: usize| buffer.as_slice()[y * 156 + x];
        assert_eq!(at(0, 0).a, 0);
        assert_eq!((at(78, 78).a, at(78, 78).r), (255, 255));
        assert!(at(78, 78).b >= 253, "white in the middle");
        let edge = |p: &&Rgba8Pixel| p.a > 0 && p.a < 255;
        let soft = buffer.as_slice().iter().filter(edge).count();
        assert!(soft > 300, "{soft} pixels between the wheel and its ground");
        assert_eq!(picture(0).size().width, 1);
    }
}
