//! The settings of the scenes made to lie below others: sand, stone, cloth and sky (`docs/EFFECT-SETTINGS.md` 5.6).

pub mod dunes {
    use crate::dial::{Dial, count, percent};

    pub const RIDGES: Dial = count("ridges", "Ridges", 2.0, 3.0, 5.0);
    pub const CREEP: Dial = percent("creep", "Creep", 20.0, 100.0, 400.0);
    pub const SHADOW: Dial = percent("shadow", "Hard shadow", 0.0, 100.0, 100.0);
    pub const GUSTS: Dial = percent("gusts", "Gusts", 0.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[RIDGES, CREEP, SHADOW, GUSTS];
}
pub mod marble {
    use crate::dial::{Dial, count, keys, percent};

    pub const VEINS: Dial = count("veins", "Veins", 1.0, 3.0, 5.0);
    pub const WIDTH: Dial = keys("width", "Vein width", 0.5, 1.0, 2.0);
    pub const FLOW: Dial = percent("flow", "Flow", 0.0, 100.0, 800.0);
    pub const POLISH: Dial = percent("polish", "Polish", 0.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[VEINS, WIDTH, FLOW, POLISH];
}
pub mod weave {
    use crate::dial::{Dial, choice, keys, percent};

    pub const WIDTH: Dial = keys("width", "Band width", 1.0, 3.0, 5.0);
    pub const SLIDE: Dial = percent("slide", "Slide", 0.0, 100.0, 500.0);
    pub const THREAD: Dial = choice("thread", "Thread", &["On", "Off"]);
    pub const CONTRAST: Dial = percent("contrast", "Over and under", 0.0, 50.0, 100.0);
    pub const ALL: &[Dial] = &[WIDTH, SLIDE, THREAD, CONTRAST];
}
pub mod daybreak {
    use crate::dial::{Dial, choice, keys, percent};

    pub const DAY: Dial = percent("day", "Length of a day", 35.0, 100.0, 1000.0);
    pub const NIGHT: Dial = percent("night", "Night", 0.0, 33.0, 60.0);
    pub const SUN: Dial = keys("sun", "Sun size", 2.0, 3.5, 5.0);
    pub const MOON: Dial = choice("moon", "Moon", &["On", "Off"]);
    pub const ALL: &[Dial] = &[DAY, NIGHT, SUN, MOON];
}
