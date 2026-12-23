//! The settings of the scenes that tell a small story in light and shadow (`docs/EFFECT-SETTINGS.md` 5.6).

pub mod eclipse {
    use crate::dial::{Dial, Unit, dial, keys, percent};

    pub const SIZE: Dial = keys("size", "Disc size", 3.0, 5.0, 7.0).step(0.5);
    pub const CROSSING: Dial = percent("crossing", "Time to cross", 45.0, 100.0, 285.0);
    pub const RIM: Dial = keys("rim", "Rim width", 0.6, 1.0, 2.0);
    pub const WAIT: Dial = dial("wait", "Wait between", Unit::Seconds, [0.0, 6.0, 30.0], 0.5);
    pub const ALL: &[Dial] = &[SIZE, CROSSING, RIM, WAIT];
}
pub mod searchlights {
    use crate::dial::{Dial, Unit, count, dial, keys, percent};

    pub const BEAMS: Dial = count("beams", "Beams", 1.0, 2.0, 3.0);
    pub const WIDTH: Dial = keys("width", "Width at the top", 1.5, 3.0, 5.0);
    pub const LEAN: Dial = percent("lean", "Widest lean", 40.0, 100.0, 140.0);
    pub const PAUSE: Dial = dial(
        "pause",
        "Pause at the end",
        Unit::Seconds,
        [0.0, 0.4, 2.0],
        0.1,
    );
    pub const ALL: &[Dial] = &[BEAMS, WIDTH, LEAN, PAUSE];
}
pub mod equaliser {
    use crate::dial::{Dial, choice, count, percent};

    pub const BEAT: Dial = count("beat", "Beats a minute", 50.0, 100.0, 140.0).step(5.0);
    pub const COLUMNS: Dial = count("columns", "Columns", 3.0, 5.0, 6.0);
    pub const BOUNCE: Dial = percent("bounce", "Bounce", 0.0, 50.0, 100.0);
    pub const CAP: Dial = choice("cap", "Cap", &["On", "Off"]);
    pub const MIRROR: Dial = choice("mirror", "Mirrored", &["Off", "On"]);
    pub const ALL: &[Dial] = &[BEAT, COLUMNS, BOUNCE, CAP, MIRROR];
}
pub mod night_train {
    use crate::dial::{Dial, Unit, choice, count, dial, percent};

    pub const WAIT: Dial = dial("wait", "Wait between", Unit::Seconds, [1.0, 6.0, 60.0], 0.5);
    pub const COACHES: Dial = count("coaches", "Coaches", 2.0, 5.0, 10.0);
    pub const SHINE: Dial = percent("shine", "Ground shine", 0.0, 50.0, 100.0);
    pub const WAYS: Dial = choice("ways", "Both ways", &["On", "Off"]);
    pub const ALL: &[Dial] = &[WAIT, COACHES, SHINE, WAYS];
}
