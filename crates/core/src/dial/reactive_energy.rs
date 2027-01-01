//! The settings of the reactive scenes, space and energy (`docs/EFFECT-SETTINGS.md` 5.5).

pub mod supernova {
    use crate::dial::{Dial, keys, percent};

    pub const REACH: Dial = keys("reach", "Burst size", 2.5, 4.6, 8.0);
    pub const TORN: Dial = percent("torn", "Ragged edge", 0.0, 100.0, 150.0);
    pub const SWELL: Dial = percent("swell", "Swell when held", 0.0, 100.0, 150.0);
    pub const STAY: Dial = percent("stay", "Cloud stays", 30.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[REACH, TORN, SWELL, STAY];
}
pub mod gravity_well {
    use crate::dial::{Dial, count, percent};

    pub const SIZE: Dial = percent("size", "Size", 60.0, 100.0, 140.0);
    pub const ARMS: Dial = count("arms", "Arms", 1.0, 2.0, 4.0);
    pub const WIND: Dial = percent("wind", "Winding", 0.0, 100.0, 200.0);
    pub const DARK: Dial = percent("dark", "Dark around it", 0.0, 100.0, 100.0);
    pub const ALL: &[Dial] = &[SIZE, ARMS, WIND, DARK];
}
pub mod constellation {
    use crate::dial::{Dial, choice, count, percent};

    pub const FIGURE: Dial = count("figure", "Stars", 3.0, 7.0, 14.0);
    pub const LINE: Dial = percent("line", "Line light", 0.0, 42.0, 80.0);
    pub const WALK: Dial = choice("walk", "Walking light", &["On", "Off"]);
    pub const STAY: Dial = percent("stay", "Stays for", 30.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[FIGURE, LINE, WALK, STAY];
}
pub mod warp {
    use crate::dial::{Dial, count, percent};

    pub const STARS: Dial = count("stars", "Stars", 6.0, 15.0, 22.0);
    pub const STREAK: Dial = percent("streak", "Streaks", 0.0, 100.0, 200.0);
    pub const PUSH: Dial = percent("push", "Push per press", 40.0, 100.0, 250.0);
    pub const COAST: Dial = percent("coast", "Coasting", 40.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[STARS, STREAK, PUSH, COAST];
}
pub mod meteor_strike {
    use crate::dial::{Dial, keys, percent};

    pub const PATH: Dial = keys("path", "Fall length", 4.0, 9.0, 14.0);
    pub const TRAIL: Dial = percent("trail", "Trail", 40.0, 100.0, 250.0);
    pub const CRATER: Dial = percent("crater", "Crater size", 60.0, 100.0, 170.0);
    pub const STAY: Dial = percent("stay", "Crater glows", 30.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[PATH, TRAIL, CRATER, STAY];
}
pub mod fireworks {
    use crate::dial::{Dial, count, keys, percent};

    pub const SPARKS: Dial = count("sparks", "Sparks", 5.0, 11.0, 20.0);
    pub const REACH: Dial = keys("reach", "Burst size", 2.0, 3.5, 6.0);
    pub const FALL: Dial = percent("fall", "Sparks fall", 0.0, 100.0, 250.0);
    pub const STAY: Dial = percent("stay", "Sparks glow", 50.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[SPARKS, REACH, FALL, STAY];
}
pub mod sparks {
    use crate::dial::{Dial, count, percent};

    pub const SPARKS: Dial = count("sparks", "Sparks", 3.0, 8.0, 16.0);
    pub const HELD: Dial = percent("held", "While held", 0.0, 100.0, 100.0);
    pub const FALL: Dial = percent("fall", "Weight", 30.0, 100.0, 200.0);
    pub const BOUNCE: Dial = percent("bounce", "Bounce", 0.0, 50.0, 85.0);
    pub const TAIL: Dial = percent("tail", "Streaks", 0.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[SPARKS, HELD, FALL, BOUNCE, TAIL];
}
pub mod lightning {
    use crate::dial::{Dial, choice, percent};

    pub const JAG: Dial = percent("jag", "Zigzag", 0.0, 100.0, 200.0);
    pub const FORK: Dial = percent("fork", "Forks", 0.0, 100.0, 150.0);
    pub const SECOND: Dial = choice("second", "Second stroke", &["On", "Off"]);
    pub const STAY: Dial = percent("stay", "Path stays", 0.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[JAG, FORK, SECOND, STAY];
}
pub mod shockwave {
    use crate::dial::{Dial, percent};

    pub const REACH: Dial = percent("reach", "Reach", 40.0, 100.0, 150.0);
    pub const BEND: Dial = percent("bend", "Arrow shape", 0.0, 100.0, 200.0);
    pub const WAKE: Dial = percent("wake", "Wake", 0.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[REACH, BEND, WAKE];
}
pub mod portal {
    use crate::dial::{Dial, keys, percent};

    pub const SIZE: Dial = percent("size", "Ring size", 60.0, 100.0, 160.0);
    pub const BOLTS: Dial = percent("bolts", "Bolts", 50.0, 100.0, 140.0);
    pub const LENGTH: Dial = keys("length", "Bolt length", 1.0, 2.0, 4.0);
    pub const STAY: Dial = percent("stay", "Stays open", 50.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[SIZE, BOLTS, LENGTH, STAY];
}
pub mod dominoes {
    use crate::dial::{Dial, count, percent};

    pub const RUN: Dial = count("run", "Keys that fall", 4.0, 17.0, 30.0);
    pub const NEXT: Dial = percent("next", "Between keys", 50.0, 100.0, 300.0);
    pub const LYING: Dial = percent("lying", "Light when down", 0.0, 34.0, 70.0);
    pub const STAY: Dial = percent("stay", "Stays down", 30.0, 100.0, 400.0);
    pub const ALL: &[Dial] = &[RUN, NEXT, LYING, STAY];
}
pub mod echo {
    use crate::dial::{Dial, count, keys, percent};

    pub const ECHOES: Dial = count("echoes", "Echoes", 2.0, 5.0, 8.0);
    pub const SIZE: Dial = keys("size", "Size", 1.2, 2.3, 3.5);
    pub const KEEP: Dial = percent("keep", "Size kept", 60.0, 86.0, 100.0);
    pub const GAP: Dial = percent("gap", "Between echoes", 50.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[ECHOES, SIZE, KEEP, GAP];
}
