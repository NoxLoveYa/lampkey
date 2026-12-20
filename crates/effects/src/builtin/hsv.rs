//! Hue to color.

use led_core::Rgb;

/// HSV to RGB: `hue` in degrees (any value, wrapped), `sat` and `val` in `0.0..=1.0`.
pub(crate) fn hsv_to_rgb(hue: f32, sat: f32, val: f32) -> Rgb {
    let hue = hue.rem_euclid(360.0);
    let channel = |n: f32| {
        let k = (n + hue / 60.0) % 6.0;
        let v = val - val * sat * k.min(4.0 - k).clamp(0.0, 1.0);
        (v * 255.0).round() as u8
    };
    Rgb::new(channel(5.0), channel(3.0), channel(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primaries_and_wrap() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), Rgb::new(255, 0, 0));
        assert_eq!(hsv_to_rgb(120.0, 1.0, 1.0), Rgb::new(0, 255, 0));
        assert_eq!(hsv_to_rgb(240.0, 1.0, 1.0), Rgb::new(0, 0, 255));
        assert_eq!(hsv_to_rgb(360.0 + 120.0, 1.0, 1.0), Rgb::new(0, 255, 0));
        assert_eq!(hsv_to_rgb(-120.0, 1.0, 1.0), Rgb::new(0, 0, 255));
        assert_eq!(hsv_to_rgb(77.0, 0.0, 1.0), Rgb::WHITE);
    }
}
