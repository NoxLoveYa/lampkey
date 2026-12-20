//! Colour picker model: HSV, the brightness scale and the recent colours.

use led_core::Rgb;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    /// Degrees, 0 to 360.
    pub h: f32,
    /// 0 to 1.
    pub s: f32,
    /// 0 to 1.
    pub v: f32,
}

impl Hsv {
    pub fn to_rgb(self) -> Rgb {
        let (h, s, v) = (
            self.h.rem_euclid(360.0),
            self.s.clamp(0.0, 1.0),
            self.v.clamp(0.0, 1.0),
        );
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = v - c;
        let (r, g, b) = match (h / 60.0) as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let byte = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgb::new(byte(r), byte(g), byte(b))
    }

    /// `previous_hue` is kept when the colour has none (greys), so dragging into grey doesn't reset the hue.
    pub fn from_rgb(c: Rgb, previous_hue: f32) -> Hsv {
        let (r, g, b) = (
            f32::from(c.r) / 255.0,
            f32::from(c.g) / 255.0,
            f32::from(c.b) / 255.0,
        );
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let h = if delta == 0.0 {
            previous_hue
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        Hsv {
            h,
            s: if max == 0.0 { 0.0 } else { delta / max },
            v: max,
        }
    }
}

/// `color` scaled by `brightness` (0 to 1), channel by channel.
pub fn scaled(color: Rgb, brightness: f32) -> Rgb {
    let k = brightness.clamp(0.0, 1.0);
    let ch = |v: u8| (f32::from(v) * k).round() as u8;
    Rgb::new(ch(color.r), ch(color.g), ch(color.b))
}

/// Accepts `#rrggbb` and `rrggbb`, either case, surrounding spaces ignored.
pub fn parse_hex(text: &str) -> Option<Rgb> {
    let text = text.trim();
    let text = if text.starts_with('#') {
        text.to_owned()
    } else {
        format!("#{text}")
    };
    text.parse().ok()
}

pub const RECENT_COUNT: usize = 8;

/// The recent colours, newest first. Starts with the mockup's preset row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recents(Vec<Rgb>);

impl Default for Recents {
    fn default() -> Self {
        Recents(vec![
            Rgb::new(255, 255, 255),
            Rgb::new(255, 59, 59),
            Rgb::new(255, 140, 46),
            Rgb::new(245, 208, 58),
            Rgb::new(47, 213, 161),
            Rgb::new(34, 196, 240),
            Rgb::new(59, 123, 255),
            Rgb::new(255, 92, 122),
        ])
    }
}

impl Recents {
    /// Moves `color` to the front; the oldest drops out past [`RECENT_COUNT`].
    pub fn push(&mut self, color: Rgb) {
        self.0.retain(|&c| c != color);
        self.0.insert(0, color);
        self.0.truncate(RECENT_COUNT);
    }

    pub fn get(&self, i: usize) -> Option<Rgb> {
        self.0.get(i).copied()
    }

    pub fn as_slice(&self) -> &[Rgb] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primaries_and_back() {
        for (hsv, rgb) in [
            (
                Hsv {
                    h: 0.0,
                    s: 1.0,
                    v: 1.0,
                },
                Rgb::new(255, 0, 0),
            ),
            (
                Hsv {
                    h: 120.0,
                    s: 1.0,
                    v: 1.0,
                },
                Rgb::new(0, 255, 0),
            ),
            (
                Hsv {
                    h: 240.0,
                    s: 1.0,
                    v: 1.0,
                },
                Rgb::new(0, 0, 255),
            ),
            (
                Hsv {
                    h: 60.0,
                    s: 1.0,
                    v: 0.5,
                },
                Rgb::new(128, 128, 0),
            ),
            (
                Hsv {
                    h: 0.0,
                    s: 0.0,
                    v: 1.0,
                },
                Rgb::WHITE,
            ),
        ] {
            assert_eq!(hsv.to_rgb(), rgb, "{hsv:?}");
            assert_eq!(Hsv::from_rgb(rgb, 0.0).to_rgb(), rgb);
        }
    }

    #[test]
    fn every_rgb_survives_a_round_trip_within_one_step() {
        for (r, g, b) in [
            (1, 2, 3),
            (200, 17, 99),
            (255, 254, 0),
            (13, 13, 14),
            (90, 180, 45),
        ] {
            let c = Rgb::new(r, g, b);
            let back = Hsv::from_rgb(c, 0.0).to_rgb();
            assert!(
                c.r.abs_diff(back.r) <= 1 && c.g.abs_diff(back.g) <= 1 && c.b.abs_diff(back.b) <= 1,
                "{c} {back}"
            );
        }
    }

    #[test]
    fn grey_keeps_the_previous_hue() {
        assert_eq!(Hsv::from_rgb(Rgb::new(10, 10, 10), 200.0).h, 200.0);
        assert_eq!(Hsv::from_rgb(Rgb::BLACK, 42.0).s, 0.0);
    }

    #[test]
    fn out_of_range_values_clamp() {
        assert_eq!(
            Hsv {
                h: 360.0,
                s: 2.0,
                v: 2.0
            }
            .to_rgb(),
            Rgb::new(255, 0, 0)
        );
        assert_eq!(
            Hsv {
                h: -60.0,
                s: 1.0,
                v: 1.0
            }
            .to_rgb(),
            Rgb::new(255, 0, 255)
        );
    }

    #[test]
    fn brightness_scales_and_clamps() {
        assert_eq!(scaled(Rgb::new(200, 100, 50), 0.5), Rgb::new(100, 50, 25));
        assert_eq!(scaled(Rgb::WHITE, 1.0), Rgb::WHITE);
        assert_eq!(scaled(Rgb::WHITE, 0.0), Rgb::BLACK);
        assert_eq!(scaled(Rgb::WHITE, 7.0), Rgb::WHITE);
    }

    #[test]
    fn hex_forms() {
        assert_eq!(parse_hex("#FF8000"), Some(Rgb::new(255, 128, 0)));
        assert_eq!(parse_hex(" ff8000 "), Some(Rgb::new(255, 128, 0)));
        for bad in ["", "#", "#ff80", "#ff80000", "#gg0000", "red"] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn recents_are_newest_first_unique_and_capped() {
        let mut r = Recents::default();
        assert_eq!(r.as_slice().len(), RECENT_COUNT);
        let c = Rgb::new(1, 2, 3);
        r.push(c);
        assert_eq!(r.get(0), Some(c));
        assert_eq!(r.as_slice().len(), RECENT_COUNT);
        r.push(Rgb::WHITE);
        r.push(c);
        assert_eq!(r.get(0), Some(c));
        assert_eq!(r.as_slice().iter().filter(|&&x| x == c).count(), 1);
        assert_eq!(r.as_slice().iter().filter(|&&x| x == Rgb::WHITE).count(), 1);
        assert_eq!(r.get(RECENT_COUNT), None);
    }
}
