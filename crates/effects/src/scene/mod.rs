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
        Scene::JellyPoke => Box::new(reactive::JellyPoke::new(colors, speed, direction)),
        Scene::StickyGoo => Box::new(reactive::StickyGoo::new(colors, speed, direction)),
        Scene::InkBloom => Box::new(reactive::InkBloom::new(colors, speed, direction)),
        Scene::PaintSplat => Box::new(reactive::PaintSplat::new(colors, speed, direction)),
        Scene::BubbleBlower => Box::new(reactive::BubbleBlower::new(colors, speed, direction)),
        Scene::FrostCrystals => Box::new(reactive::FrostCrystals::new(colors, speed, direction)),
        Scene::Vines => Box::new(reactive::Vines::new(colors, speed, direction)),
        Scene::TypingHeat => Box::new(reactive::TypingHeat::new(colors, speed, direction)),
        Scene::FireflySwarm => Box::new(reactive::FireflySwarm::new(colors, speed, direction)),
        Scene::Footprints => Box::new(reactive::Footprints::new(colors, speed, direction)),
        Scene::TidalPull => Box::new(reactive::TidalPull::new(colors, speed, direction)),
        // Reactive B: space and energy.

        // End of the reactive scenes.
    }
}
