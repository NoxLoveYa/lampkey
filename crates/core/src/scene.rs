//! The scenes: the effects of [`EffectSpec::Scene`](crate::EffectSpec::Scene), as names and metadata.
//! The code that draws them is in `effects/src/scene/`.
//!
//! To add one, add an entry at the end of its block in the `scenes!` call below. The block decides
//! [`Scene::needs_input`].

use serde::{Deserialize, Serialize};

use crate::color::Rgb;

/// What a scene says about itself.
struct Info {
    label: &'static str,
    description: &'static str,
    /// `0xrrggbb`.
    colors: &'static [u32],
    direction: bool,
    covers: bool,
}

macro_rules! scenes {
    (
        ambient { $($a:ident {
            label: $al:literal, description: $ad:literal, colors: [$($ac:literal),+],
            direction: $adir:literal, covers: $acov:literal $(,)?
        }),* $(,)? }
        reactive { $($r:ident {
            label: $rl:literal, description: $rd:literal, colors: [$($rc:literal),+],
            direction: $rdir:literal, covers: $rcov:literal $(,)?
        }),* $(,)? }
    ) => {
        /// One scene. JSON: the name in snake_case (`water_drop`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Scene {
            $($a,)*
            $($r,)*
        }

        impl Scene {
            /// The ambient scenes, then the reactive ones.
            pub const ALL: &'static [Scene] = &[$(Scene::$a,)* $(Scene::$r,)*];

            /// True for the reactive scenes: they listen to key presses and are dark without them.
            pub fn needs_input(self) -> bool {
                matches!(self, $(Scene::$r)|*)
            }

            fn info(self) -> &'static Info {
                match self {
                    $(Scene::$a => &Info {
                        label: $al, description: $ad, colors: &[$($ac),+],
                        direction: $adir, covers: $acov,
                    },)*
                    $(Scene::$r => &Info {
                        label: $rl, description: $rd, colors: &[$($rc),+],
                        direction: $rdir, covers: $rcov,
                    },)*
                }
            }
        }
    };
}

scenes! {
    ambient {
        Nebula {
            label: "Nebula",
            description: "Slow clouds of colour drifting over black.",
            colors: [0x5b2bd8, 0x1f6feb, 0xff4fa0],
            direction: true,
            covers: true,
        },
        // Ambient A: space and fire.

        // Ambient B: water, goo and patterns.
        PoolLight {
            label: "Pool light",
            description: "The moving net of light on a pool floor.",
            colors: [0xd6fff6, 0x19c8ff, 0x0a4bd6],
            direction: true,
            covers: true,
        },
        Tide {
            label: "Tide",
            description: "Water swells and falls behind a line of foam.",
            colors: [0xe8fffb, 0x12b5e8, 0x1234c8],
            direction: true,
            covers: false,
        },
        Rain {
            label: "Rain",
            description: "Drops fall down the columns and splash on the bottom row.",
            colors: [0xaee4ff, 0x1f7bff, 0x1a35e0],
            direction: true,
            covers: false,
        },
        Snowfall {
            label: "Snowfall",
            description: "Slow flakes settle, build up and melt.",
            colors: [0xffffff, 0x9fd0ff, 0x2a5cff],
            direction: false,
            covers: false,
        },
        AuroraCurtains {
            label: "Aurora curtains",
            description: "Tall folds of light that hang and sway.",
            colors: [0x35ff9a, 0x12d6b0, 0x6a3cff, 0xc02bd8],
            direction: false,
            covers: false,
        },
        Plankton {
            label: "Plankton",
            description: "Something unseen darts through dark water and leaves a glowing wake.",
            colors: [0xb8fff0, 0x00c8ff, 0x1430ff],
            direction: false,
            covers: false,
        },
        DrippingGoo {
            label: "Dripping goo",
            description: "Thick slime hangs from the top, stretches, drops and pools.",
            colors: [0xe2ff3a, 0x4be01e, 0x0a9638],
            direction: false,
            covers: false,
        },
        Jelly {
            label: "Jelly",
            description: "A big soft body leaps, lands flat and wobbles.",
            colors: [0xffd0ec, 0xff3fa4, 0xa01cff],
            direction: false,
            covers: false,
        },
        SlimeCells {
            label: "Slime cells",
            description: "Cells grow, press together and divide.",
            colors: [0x8cff1a, 0x00e0a0, 0xffd21a],
            direction: false,
            covers: true,
        },
        InkInWater {
            label: "Ink in water",
            description: "Drops of colour bloom, curl and thin out.",
            colors: [0x2b4bff, 0xff2f6e, 0x00c9b7],
            direction: false,
            covers: false,
        },
        OilSlick {
            label: "Oil slick",
            description: "Bands of colour bend and slide on a dark film.",
            colors: [0xff2bb0, 0x7a2cff, 0x0096ff, 0x00e0a0, 0xffc21a],
            direction: true,
            covers: true,
        },
        Vortex {
            label: "Vortex",
            description: "A whirlpool winds colours into a spiral.",
            colors: [0x12e0ff, 0x2a4bff, 0xa02bff],
            direction: true,
            covers: true,
        },
        Kaleidoscope {
            label: "Kaleidoscope",
            description: "Mirrored shapes fold in and out from the middle.",
            colors: [0xff2e63, 0xffb400, 0x00c2d1, 0x6a2cff],
            direction: false,
            covers: true,
        },
        Fireflies {
            label: "Fireflies",
            description: "Soft lights wander and blink, now and then all together.",
            colors: [0xffe14a, 0xb6ff3a],
            direction: false,
            covers: false,
        },
        Snake {
            label: "Snake",
            description: "A line of light wanders over the keys, eats and grows.",
            colors: [0xf4ff7a, 0x2be86a, 0x008f7a],
            direction: false,
            covers: false,
        },

        // End of the ambient scenes.
    }
    reactive {
        WaterDrop {
            label: "Water drop",
            description: "Each press is a drop: rings spread, meet and bounce off the edges.",
            colors: [0xd8fbff, 0x1fa8ff, 0x2436d9],
            direction: false,
            covers: false,
        },
        // Reactive A: liquid and slow.

        // Reactive B: space and energy.

        // End of the reactive scenes.
    }
}

impl Scene {
    /// The name people see.
    pub fn label(self) -> &'static str {
        self.info().label
    }

    /// One line for a list.
    pub fn description(self) -> &'static str {
        self.info().description
    }

    /// The colours a new layer starts with.
    pub fn default_colors(self) -> Vec<Rgb> {
        self.info()
            .colors
            .iter()
            .map(|&c| Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8))
            .collect()
    }

    /// True when the direction parameter changes what the scene draws.
    pub fn uses_direction(self) -> bool {
        self.info().direction
    }

    /// True when the scene draws every key opaque, so it hides the layers below.
    pub fn covers(self) -> bool {
        self.info().covers
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_scene_has_its_metadata() {
        let mut labels = HashSet::new();
        for &scene in Scene::ALL {
            assert!(labels.insert(scene.label()), "{scene:?}: label used twice");
            assert!(!scene.description().is_empty(), "{scene:?}");
            assert!(!scene.description().contains('\n'), "{scene:?}");
            assert!(
                (1..=crate::effect::MAX_COLORS).contains(&scene.default_colors().len()),
                "{scene:?}"
            );
            assert!(
                !(scene.needs_input() && scene.covers()),
                "{scene:?}: a reactive scene is transparent when nothing happens"
            );
        }
    }

    #[test]
    fn scene_names_are_snake_case_in_json() {
        assert_eq!(
            serde_json::to_string(&Scene::WaterDrop).unwrap(),
            r#""water_drop""#
        );
        assert!(serde_json::from_str::<Scene>(r#""no_such_scene""#).is_err());
    }
}
