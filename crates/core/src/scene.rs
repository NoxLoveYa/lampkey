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
        Supernova {
            label: "Supernova",
            description: "The key swells while held, falls in, then bursts: a torn shell and a cooling cloud.",
            colors: [0xfff4dc, 0xff8a1f, 0xe0246b, 0x4a1fb8],
            direction: false,
            covers: false,
        },
        GravityWell {
            label: "Gravity well",
            description: "The key becomes a black hole: bright arms wind into it, wider the longer you hold.",
            colors: [0xffcf7a, 0xff5a1a, 0x8a1fff],
            direction: false,
            covers: false,
        },
        Constellation {
            label: "Constellation",
            description: "Keys turn into stars and thin lines join the last few in the order you typed them.",
            colors: [0xffffff, 0xffc46b, 0x9ad4ff, 0x2a4fff],
            direction: false,
            covers: false,
        },
        Warp {
            label: "Warp",
            description: "Typing is the throttle: stars stretch into streaks, then coast to a stop.",
            colors: [0xffffff, 0x6fc3ff, 0x3a4dff],
            direction: false,
            covers: false,
        },
        MeteorStrike {
            label: "Meteor strike",
            description: "A meteor crosses the board, hits the key and leaves a molten crater.",
            colors: [0xfff0c8, 0xff9a26, 0xe03010],
            direction: true,
            covers: false,
        },
        Fireworks {
            label: "Fireworks",
            description: "A shell climbs from the bottom row to the key and bursts into falling sparks.",
            colors: [0xffc83d, 0xff3d6e, 0x3dd6ff, 0x9a5cff],
            direction: false,
            covers: false,
        },
        Sparks {
            label: "Sparks",
            description: "Hot sparks spray off the key to one side, fall and bounce.",
            colors: [0xfff6d8, 0xffb52e, 0xff4a0a, 0x8a1200],
            direction: true,
            covers: false,
        },
        Lightning {
            label: "Lightning",
            description: "A forked arc jumps from the last key to this one and leaves a faint path.",
            colors: [0xf2f0ff, 0x7f8cff, 0x4a22d0],
            direction: false,
            covers: false,
        },
        Shockwave {
            label: "Shockwave",
            description: "The column of the key breaks in two and races off to both sides, bent like arrowheads.",
            colors: [0xffffff, 0x2fe6ff, 0x1450ff],
            direction: false,
            covers: false,
        },
        Portal {
            label: "Portal",
            description: "Two linked rings: light dives in at the key and comes out half a board away.",
            colors: [0x1fa2ff, 0xff8a1f],
            direction: true,
            covers: false,
        },
        Dominoes {
            label: "Dominoes",
            description: "Keys topple one after another along the row and round the corner, then stand up again.",
            colors: [0xffffff, 0x14e08a, 0x1450ff],
            direction: false,
            covers: false,
        },
        Echo {
            label: "Echo",
            description: "The press and its mirror image step across the board, smaller and weaker each time.",
            colors: [0xffd6f2, 0xff3dbb, 0x5a2bff],
            direction: false,
            covers: false,
        },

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
