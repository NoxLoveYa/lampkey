//! The scenes: one file each in `ambient/` or `reactive/`, over the helpers here. `README.md` says how to
//! add one.

// shortcut: a helper no scene calls yet would fail `-D warnings`; drop this once the scenes are in.
#![allow(dead_code)]

mod amb_b_shared;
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
        Scene::PoolLight => Box::new(ambient::PoolLight::new(colors, speed, direction)),
        Scene::Tide => Box::new(ambient::Tide::new(colors, speed, direction)),
        Scene::Rain => Box::new(ambient::Rain::new(colors, speed, direction)),
        Scene::Snowfall => Box::new(ambient::Snowfall::new(colors, speed, direction)),
        Scene::AuroraCurtains => Box::new(ambient::AuroraCurtains::new(colors, speed, direction)),
        Scene::Plankton => Box::new(ambient::Plankton::new(colors, speed, direction)),
        Scene::DrippingGoo => Box::new(ambient::DrippingGoo::new(colors, speed, direction)),
        Scene::Jelly => Box::new(ambient::Jelly::new(colors, speed, direction)),
        Scene::SlimeCells => Box::new(ambient::SlimeCells::new(colors, speed, direction)),
        Scene::InkInWater => Box::new(ambient::InkInWater::new(colors, speed, direction)),
        Scene::OilSlick => Box::new(ambient::OilSlick::new(colors, speed, direction)),
        Scene::Vortex => Box::new(ambient::Vortex::new(colors, speed, direction)),
        Scene::Kaleidoscope => Box::new(ambient::Kaleidoscope::new(colors, speed, direction)),
        Scene::Fireflies => Box::new(ambient::Fireflies::new(colors, speed, direction)),
        Scene::Snake => Box::new(ambient::Snake::new(colors, speed, direction)),

        // Reactive.
        Scene::WaterDrop => Box::new(reactive::WaterDrop::new(colors, speed, direction)),
        // Reactive A: liquid and slow.

        // Reactive B: space and energy.

        // End of the reactive scenes.
    }
}
