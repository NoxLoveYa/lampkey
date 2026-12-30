//! The nine colours the Presets page can be narrowed to, and which of them a preset has.

use led_core::Rgb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hue {
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Violet,
    Pink,
    White,
}

impl Hue {
    pub const ALL: [Hue; 9] = [
        Hue::Red,
        Hue::Orange,
        Hue::Yellow,
        Hue::Green,
        Hue::Cyan,
        Hue::Blue,
        Hue::Violet,
        Hue::Pink,
        Hue::White,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Hue::Red => "Red",
            Hue::Orange => "Orange",
            Hue::Yellow => "Yellow",
            Hue::Green => "Green",
            Hue::Cyan => "Cyan",
            Hue::Blue => "Blue",
            Hue::Violet => "Violet",
            Hue::Pink => "Pink",
            Hue::White => "White",
        }
    }

    /// The dot that stands for it.
    pub fn dot(self) -> Rgb {
        match self {
            Hue::Red => Rgb::new(0xff, 0x4a, 0x3d),
            Hue::Orange => Rgb::new(0xff, 0x9a, 0x2e),
            Hue::Yellow => Rgb::new(0xff, 0xd9, 0x3d),
            Hue::Green => Rgb::new(0x3f, 0xcf, 0x5a),
            Hue::Cyan => Rgb::new(0x25, 0xd0, 0xe0),
            Hue::Blue => Rgb::new(0x3a, 0x6b, 0xff),
            Hue::Violet => Rgb::new(0x8b, 0x4d, 0xff),
            Hue::Pink => Rgb::new(0xff, 0x5f, 0xb8),
            Hue::White => Rgb::new(0xfb, 0xf7, 0xf0),
        }
    }

    /// `None`: as good as unlit.
    fn of(color: Rgb) -> Option<Hue> {
        let [r, g, b] = [color.r, color.g, color.b].map(f32::from);
        let max = r.max(g).max(b);
        let spread = max - r.min(g).min(b);
        if max < 28.0 {
            return None;
        }
        if spread / max < 0.25 {
            return Some(Hue::White);
        }
        let sixth = if max == r {
            ((g - b) / spread).rem_euclid(6.0)
        } else if max == g {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        Some(match sixth * 60.0 {
            d if d < 15.0 => Hue::Red,
            d if d < 43.0 => Hue::Orange,
            d if d < 68.0 => Hue::Yellow,
            d if d < 162.0 => Hue::Green,
            d if d < 198.0 => Hue::Cyan,
            d if d < 250.0 => Hue::Blue,
            d if d < 288.0 => Hue::Violet,
            d if d < 345.0 => Hue::Pink,
            _ => Hue::Red,
        })
    }
}

/// The colours a preset is known by, one bit each in the order of [`Hue::ALL`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Hues(u16);

impl Hues {
    /// Of the colours the online list has for a preset (`Profile::summary`): those that are a fifth of them or more.
    /// A rainbow is no blue preset because one of its seven colours is blue.
    pub fn of(colors: &[Rgb]) -> Self {
        let mut counts = [0; Hue::ALL.len()];
        for hue in colors.iter().filter_map(|&c| Hue::of(c)) {
            counts[hue as usize] += 1;
        }
        let lit: usize = counts.iter().sum();
        let mut bits = 0;
        for (i, n) in counts.into_iter().enumerate() {
            if n > 0 && n * 5 >= lit {
                bits |= 1 << i;
            }
        }
        Self(bits)
    }

    pub fn has(self, hue: Hue) -> bool {
        self.0 & (1 << hue as u16) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use led_core::effect::rainbow_palette;

    #[test]
    fn every_dot_is_its_own_colour() {
        for hue in Hue::ALL {
            assert_eq!(Hue::of(hue.dot()), Some(hue));
        }
        assert_eq!(Hue::of(Rgb::new(255, 0, 20)), Some(Hue::Red), "past pink");
        assert_eq!(Hue::of(Rgb::new(12, 0, 20)), None);
    }

    #[test]
    fn a_preset_has_the_colours_that_are_a_good_part_of_it() {
        let [navy, amber] = [Rgb::new(10, 20, 120), Rgb::new(255, 160, 40)];
        let two = Hues::of(&[navy, amber, Rgb::BLACK]);
        assert!(two.has(Hue::Blue) && two.has(Hue::Orange) && !two.has(Hue::White));
        assert_eq!(
            Hues::of(&[navy, navy, navy, navy, navy, amber]),
            Hues::of(&[navy])
        );
        assert_eq!(Hues::of(&[]), Hues::default());
        assert_eq!(Hues::of(&rainbow_palette()), Hues::default());
    }
}
