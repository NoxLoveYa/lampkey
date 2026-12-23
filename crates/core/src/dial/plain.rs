//! The settings of the plain effects (`docs/EFFECT-SETTINGS.md` 5.1). Painted keys has none.

pub mod still {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod breathing {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod wave {
    use crate::dial::{Dial, choice, percent};

    pub const LENGTH: Dial = percent("length", "Wave length", 30.0, 100.0, 300.0);
    pub const DARK: Dial = percent("dark", "Dark gap", 0.0, 0.0, 80.0);
    pub const TILT: Dial = percent("tilt", "Tilt", -100.0, 0.0, 100.0);
    pub const EDGES: Dial = choice("edges", "Colours", &["Blend", "Bands"]);
    pub const ALL: &[Dial] = &[LENGTH, DARK, TILT, EDGES];
}
pub mod spectrum {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod ripple {
    pub const ALL: &[crate::dial::Dial] = &[];
}
pub mod fade {
    pub const ALL: &[crate::dial::Dial] = &[];
}
