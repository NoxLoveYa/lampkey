//! The scenes: one file each in `ambient/` or `reactive/`, over the helpers here. `README.md` says how to
//! add one.

// shortcut: a helper no scene calls yet would fail `-D warnings`; drop this once the scenes are in.
#![allow(dead_code)]

mod ambient;
mod field;
mod noise;
mod presses;
mod rea_b_shared;
mod reactive;
mod space;
mod stepper;
#[cfg(test)]
mod tests;
mod tone;

use led_core::{Direction, Rgb, Scene};

use crate::Effect;

/// A fresh instance of `scene`.
pub(crate) fn build(
    scene: Scene,
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
) -> Box<dyn Effect> {
    match scene {
        // Ambient.
        Scene::Nebula => Box::new(ambient::Nebula::new(colors, speed, direction)),
        // Ambient A: space and fire.

        // Ambient B: water, goo and patterns.

        // Reactive.
        Scene::WaterDrop => Box::new(reactive::WaterDrop::new(colors, speed, direction)),
        // Reactive A: liquid and slow.

        // Reactive B: space and energy.
        Scene::Supernova => Box::new(reactive::Supernova::new(colors, speed, direction)),
        Scene::GravityWell => Box::new(reactive::GravityWell::new(colors, speed, direction)),
        Scene::Constellation => Box::new(reactive::Constellation::new(colors, speed, direction)),
        Scene::Warp => Box::new(reactive::Warp::new(colors, speed, direction)),
        Scene::MeteorStrike => Box::new(reactive::MeteorStrike::new(colors, speed, direction)),
        Scene::Fireworks => Box::new(reactive::Fireworks::new(colors, speed, direction)),
        Scene::Sparks => Box::new(reactive::Sparks::new(colors, speed, direction)),
        Scene::Lightning => Box::new(reactive::Lightning::new(colors, speed, direction)),
        Scene::Shockwave => Box::new(reactive::Shockwave::new(colors, speed, direction)),
        Scene::Portal => Box::new(reactive::Portal::new(colors, speed, direction)),
        Scene::Dominoes => Box::new(reactive::Dominoes::new(colors, speed, direction)),
        Scene::Echo => Box::new(reactive::Echo::new(colors, speed, direction)),
        // End of the reactive scenes.
    }
}
