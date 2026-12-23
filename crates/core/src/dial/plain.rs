//! The settings of the plain effects (`docs/EFFECT-SETTINGS.md` 5.1). Painted keys has none.

pub mod still {
    use crate::dial::{Dial, choice, percent};

    pub const EDGES: Dial = choice("edges", "Colours", &["Blend", "Bands"]);
    pub const MIDDLE: Dial = percent("middle", "Middle", 10.0, 50.0, 90.0);
    pub const TILT: Dial = percent("tilt", "Tilt", -100.0, 0.0, 100.0);
    pub const ALL: &[Dial] = &[EDGES, MIDDLE, TILT];
}
pub mod breathing {
    use crate::dial::{Dial, percent, seconds};

    pub const REST_DARK: Dial = seconds("rest_dark", "Rest when dark", 4.0);
    pub const REST_BRIGHT: Dial = seconds("rest_bright", "Rest when bright", 10.0);
    pub const LOW: Dial = percent("low", "Lowest light", 0.0, 0.0, 80.0);
    pub const ALL: &[Dial] = &[REST_DARK, REST_BRIGHT, LOW];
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
    use crate::dial::{Dial, percent, seconds};

    pub const REST: Dial = seconds("rest", "Rest on a colour", 30.0);
    pub const SPREAD: Dial = percent("spread", "Spread", 0.0, 0.0, 50.0);
    pub const ALL: &[Dial] = &[REST, SPREAD];
}
pub mod ripple {
    use crate::dial::{Dial, count, keys, percent};

    pub const WIDTH: Dial = keys("width", "Ring width", 1.0, 2.8, 6.0);
    pub const REACH: Dial = percent("reach", "Reach", 20.0, 100.0, 150.0);
    pub const RINGS: Dial = count("rings", "Rings per press", 1.0, 1.0, 3.0);
    pub const GLOW: Dial = percent("glow", "Key glow", 25.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[WIDTH, REACH, RINGS, GLOW];
}
pub mod fade {
    use crate::dial::{Dial, keys, percent};

    pub const GLOW: Dial = percent("glow", "Fade time", 25.0, 100.0, 400.0);
    pub const SPREAD: Dial = keys("spread", "Spread", 0.0, 0.0, 3.0);
    pub const ALL: &[Dial] = &[GLOW, SPREAD];
}
