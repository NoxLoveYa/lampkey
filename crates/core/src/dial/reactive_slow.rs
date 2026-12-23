//! The settings of the reactive scenes, liquid and slow (`docs/EFFECT-SETTINGS.md` 5.4).

pub mod water_drop {
    use crate::dial::{Dial, keys, percent};

    pub const SIZE: Dial = keys("size", "Drop size", 1.0, 1.6, 2.2);
    pub const LIFE: Dial = percent("life", "Rings last", 40.0, 100.0, 200.0);
    pub const TROUGH: Dial = percent("trough", "Between rings", 0.0, 35.0, 80.0);
    pub const ALL: &[Dial] = &[SIZE, LIFE, TROUGH];
}
pub mod jelly_poke {
    use crate::dial::{Dial, keys, percent};

    pub const SIZE: Dial = keys("size", "Size", 1.3, 1.9, 3.0);
    pub const SQUASH: Dial = percent("squash", "Squash", 0.0, 100.0, 160.0);
    pub const WOBBLE: Dial = percent("wobble", "Wobble", 30.0, 100.0, 180.0);
    pub const STAY: Dial = percent("stay", "Stays for", 50.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[SIZE, SQUASH, WOBBLE, STAY];
}
pub mod sticky_goo {
    use crate::dial::{Dial, percent};

    pub const SIZE: Dial = percent("size", "Blob size", 60.0, 100.0, 150.0);
    pub const THREAD: Dial = percent("thread", "Thread width", 60.0, 100.0, 170.0);
    pub const SNAP: Dial = percent("snap", "Time to snap", 40.0, 100.0, 250.0);
    pub const STAY: Dial = percent("stay", "Stays for", 30.0, 100.0, 400.0);
    pub const ALL: &[Dial] = &[SIZE, THREAD, SNAP, STAY];
}
pub mod ink_bloom {
    use crate::dial::{Dial, percent};

    pub const SIZE: Dial = percent("size", "Drop size", 75.0, 100.0, 140.0);
    pub const CREEP: Dial = percent("creep", "Spread", 30.0, 100.0, 150.0);
    pub const STAY: Dial = percent("stay", "Stays for", 40.0, 100.0, 200.0);
    pub const ALL: &[Dial] = &[SIZE, CREEP, STAY];
}
pub mod paint_splat {
    use crate::dial::{Dial, count, keys, percent};

    pub const SIZE: Dial = keys("size", "Blot size", 0.6, 1.0, 2.0);
    pub const DROPS: Dial = count("drops", "Flying drops", 0.0, 6.0, 10.0);
    pub const DRIP: Dial = keys("drip", "Drip length", 0.0, 2.2, 4.0);
    pub const STAY: Dial = percent("stay", "Stays for", 40.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[SIZE, DROPS, DRIP, STAY];
}
pub mod bubble_blower {
    use crate::dial::{Dial, keys, percent};

    pub const SIZE: Dial = keys("size", "Largest bubble", 1.2, 2.3, 3.5);
    pub const RISE: Dial = percent("rise", "Rise", 40.0, 100.0, 200.0);
    pub const SWAY: Dial = percent("sway", "Sway", 0.0, 100.0, 250.0);
    pub const SPRAY: Dial = keys("spray", "Spray", 0.0, 1.5, 3.0);
    pub const ALL: &[Dial] = &[SIZE, RISE, SWAY, SPRAY];
}
pub mod frost_crystals {
    use crate::dial::{Dial, count, keys, percent};

    pub const SIZE: Dial = keys("size", "Arm length", 1.5, 3.0, 6.0);
    pub const ARMS: Dial = count("arms", "Arms", 4.0, 6.0, 8.0);
    pub const BRANCH: Dial = percent("branch", "Branches", 0.0, 100.0, 180.0);
    pub const STAY: Dial = percent("stay", "Stays for", 50.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[SIZE, ARMS, BRANCH, STAY];
}
pub mod vines {
    use crate::dial::{Dial, percent};

    pub const FLOWER: Dial = percent("flower", "Flower size", 60.0, 100.0, 250.0);
    pub const LEAVES: Dial = percent("leaves", "Leaves", 0.0, 100.0, 200.0);
    pub const WIND: Dial = percent("wind", "Winding", 0.0, 100.0, 180.0);
    pub const STAY: Dial = percent("stay", "Stays for", 40.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[FLOWER, LEAVES, WIND, STAY];
}
pub mod typing_heat {
    use crate::dial::{Dial, keys, percent};

    pub const SIZE: Dial = keys("size", "Touch size", 1.4, 2.1, 2.8);
    pub const HEAT: Dial = percent("heat", "Heat per press", 60.0, 100.0, 200.0);
    pub const SPREAD: Dial = percent("spread", "Spread", 0.0, 100.0, 300.0);
    pub const STAY: Dial = percent("stay", "Stays warm", 40.0, 100.0, 180.0);
    pub const ALL: &[Dial] = &[SIZE, HEAT, SPREAD, STAY];
}
pub mod firefly_swarm {
    use crate::dial::{Dial, count, keys, percent};

    pub const FLIES: Dial = count("flies", "Fireflies", 3.0, 7.0, 12.0);
    pub const SCARE: Dial = percent("scare", "Scatter", 0.0, 100.0, 170.0);
    pub const RING: Dial = keys("ring", "Lamp circle", 1.0, 1.75, 3.0).step(0.05);
    pub const STAY: Dial = percent("stay", "Stays for", 30.0, 100.0, 400.0);
    pub const ALL: &[Dial] = &[FLIES, SCARE, RING, STAY];
}
pub mod footprints {
    use crate::dial::{Dial, percent};

    pub const STRIDE: Dial = percent("stride", "Step length", 70.0, 100.0, 170.0);
    pub const PACE: Dial = percent("pace", "Haste", 50.0, 100.0, 200.0);
    pub const PRINTS: Dial = percent("prints", "Prints last", 40.0, 100.0, 300.0);
    pub const GLOW: Dial = percent("glow", "Key glow", 30.0, 100.0, 250.0);
    pub const ALL: &[Dial] = &[STRIDE, PACE, PRINTS, GLOW];
}
pub mod tidal_pull {
    use crate::dial::{Dial, percent};

    pub const HEIGHT: Dial = percent("height", "Hill height", 50.0, 100.0, 150.0);
    pub const WIDTH: Dial = percent("width", "Hill width", 60.0, 100.0, 180.0);
    pub const SLOSH: Dial = percent("slosh", "Slosh", 40.0, 100.0, 200.0);
    pub const STAY: Dial = percent("stay", "Water stays", 40.0, 100.0, 300.0);
    pub const ALL: &[Dial] = &[HEIGHT, WIDTH, SLOSH, STAY];
}
