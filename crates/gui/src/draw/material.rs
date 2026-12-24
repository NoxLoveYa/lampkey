//! What the drawn keyboard is made of, in both themes, and the page colours its light falls on. The page and text
//! colours are the ones of the UI kit's `tokens.slint` (a test holds them together).

use led_core::Rgb;

/// The two surfaces a keyboard is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    Page,
    Sheet,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// The case, top and bottom of its gradient.
    pub case: [Rgb; 2],
    /// The front of the case, a strip under it.
    pub lip: Rgb,
    /// The light on the top edge of the case.
    pub edge: (Rgb, f32),
    /// The plate between the caps.
    pub plate: Rgb,
    /// A cap whose LED is off.
    pub off: Rgb,
    pub shadow: (Rgb, f32),
    /// How strongly the light of the keys colours the page, the case and the plate.
    pub spill: f32,
    pub bezel: f32,
    pub well: f32,
    pub page: Rgb,
    pub sheet: Rgb,
    /// The two text colours that stand on the page.
    pub ink: Rgb,
    pub soft: Rgb,
}

const fn rgb(hex: u32) -> Rgb {
    Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const DARK: Material = Material {
    case: [rgb(0x3d_3a_36), rgb(0x2a_28_25)],
    lip: rgb(0x1c_1a_18),
    edge: (rgb(0xff_fa_f0), 0.30),
    plate: rgb(0x0f_0e_0d),
    off: rgb(0x2c_29_26),
    shadow: (rgb(0x00_00_00), 0.42),
    spill: 0.74,
    bezel: 0.30,
    well: 0.85,
    page: rgb(0x17_16_14),
    sheet: rgb(0x20_1e_1c),
    ink: rgb(0xf6_f3_ee),
    soft: rgb(0xbd_b7_af),
};

pub const LIGHT: Material = Material {
    case: [rgb(0xff_ff_ff), rgb(0xe8_e4_de)],
    lip: rgb(0xc6_c0_b6),
    edge: (rgb(0xff_ff_ff), 1.0),
    plate: rgb(0x8f_89_81),
    off: rgb(0xf0_ed_e7),
    shadow: (rgb(0x46_3a_28), 0.32),
    spill: 0.42,
    bezel: 0.34,
    well: 0.80,
    page: rgb(0xf1_ee_e9),
    sheet: rgb(0xfa_f8_f5),
    ink: rgb(0x1d_1b_19),
    soft: rgb(0x53_4d_46),
};

impl Material {
    pub fn of(dark: bool) -> &'static Self {
        if dark { &DARK } else { &LIGHT }
    }

    pub fn ground(&self, ground: Ground) -> Rgb {
        match ground {
            Ground::Page => self.page,
            Ground::Sheet => self.sheet,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `out property <color> name: root.dark ? #dark : #light;` of the kit's `tokens.slint`.
    fn token(name: &str) -> [Rgb; 2] {
        let source = include_str!(concat!(env!("NUK_UI_DIR"), "/tokens.slint"));
        let line = source
            .lines()
            .find(|l| l.contains(&format!("<color> {name}:")))
            .unwrap_or_else(|| panic!("no token {name}"));
        let mut hex = line.split('#').skip(1).map(|part| {
            let digits = part.get(..6).expect("six hex digits");
            rgb(u32::from_str_radix(digits, 16).expect("a colour"))
        });
        [hex.next().unwrap(), hex.next().unwrap()]
    }

    #[test]
    fn the_page_and_text_colours_are_the_tokens() {
        for (name, dark, light) in [
            ("page", DARK.page, LIGHT.page),
            ("sheet", DARK.sheet, LIGHT.sheet),
            ("ink", DARK.ink, LIGHT.ink),
            ("soft", DARK.soft, LIGHT.soft),
        ] {
            assert_eq!(token(name), [dark, light], "{name}");
        }
    }
}
