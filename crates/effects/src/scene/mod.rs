//! The scenes: one file each in `ambient/` or `reactive/`, over the helpers here. `README.md` says how to
//! add one.

// shortcut: a helper no scene calls yet would fail `-D warnings`; drop this once the scenes are in.
#![allow(dead_code)]

mod ambient;
mod field;
mod noise;
mod presses;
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

        // End of the reactive scenes.
    }
}
