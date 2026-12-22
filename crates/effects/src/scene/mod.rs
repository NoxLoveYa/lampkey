//! The scenes: one file each in `ambient/` or `reactive/`, over the helpers here. `README.md` says how to
//! add one.

// shortcut: a helper no scene calls yet would fail `-D warnings`; drop this once the scenes are in.
#![allow(dead_code)]

mod amb_a_shared;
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
        Scene::StarField => Box::new(ambient::StarField::new(colors, speed, direction)),
        Scene::NightSky => Box::new(ambient::NightSky::new(colors, speed, direction)),
        Scene::Galaxy => Box::new(ambient::Galaxy::new(colors, speed, direction)),
        Scene::BlackHole => Box::new(ambient::BlackHole::new(colors, speed, direction)),
        Scene::Pulsar => Box::new(ambient::Pulsar::new(colors, speed, direction)),
        Scene::MeteorShower => Box::new(ambient::MeteorShower::new(colors, speed, direction)),
        Scene::Comet => Box::new(ambient::Comet::new(colors, speed, direction)),
        Scene::SolarWind => Box::new(ambient::SolarWind::new(colors, speed, direction)),
        Scene::Fire => Box::new(ambient::Fire::new(colors, speed, direction)),
        Scene::Embers => Box::new(ambient::Embers::new(colors, speed, direction)),
        Scene::LavaLamp => Box::new(ambient::LavaLamp::new(colors, speed, direction)),
        Scene::Candles => Box::new(ambient::Candles::new(colors, speed, direction)),
        Scene::PlasmaStorm => Box::new(ambient::PlasmaStorm::new(colors, speed, direction)),

        // Ambient B: water, goo and patterns.

        // Reactive.
        Scene::WaterDrop => Box::new(reactive::WaterDrop::new(colors, speed, direction)),
        // Reactive A: liquid and slow.

        // Reactive B: space and energy.

        // End of the reactive scenes.
    }
}
