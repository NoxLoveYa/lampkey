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
        StarField {
            label: "Star field",
            description: "Stars fly out of the middle and grow bright toward the edges.",
            colors: [0x7fd0ff, 0x2f7bff, 0x9a4dff],
            direction: false,
            covers: false,
        },
        NightSky {
            label: "Night sky",
            description: "Single keys twinkle like stars, and now and then one falls.",
            colors: [0xffe0a0, 0x8fb8ff, 0x4a5cff],
            direction: false,
            covers: false,
        },
        Galaxy {
            label: "Galaxy",
            description: "Two spiral arms turn around a bright core.",
            colors: [0xffc870, 0x9a4dff, 0x1f4dff],
            direction: false,
            covers: true,
        },
        BlackHole {
            label: "Black hole",
            description: "Light spirals into a leaning ring around a black middle.",
            colors: [0xfff0c8, 0xff8a1f, 0xb01800],
            direction: false,
            covers: true,
        },
        Pulsar {
            label: "Pulsar",
            description: "Two beams sweep around a small beating core.",
            colors: [0xd8fff6, 0x00c8ff, 0x3a1fd0],
            direction: false,
            covers: false,
        },
        MeteorShower {
            label: "Meteor shower",
            description: "Streaks fall on a slant, their long tails burning out.",
            colors: [0xffe9b8, 0xff6a2a, 0xa0186a],
            direction: true,
            covers: false,
        },
        Comet {
            label: "Comet",
            description: "A big comet wanders off the board and back, its tail behind it.",
            colors: [0xeaffff, 0x38d8ff, 0x1c40ff],
            direction: false,
            covers: false,
        },
        SolarWind {
            label: "Solar wind",
            description: "Soft gusts stream off a sun at one edge.",
            colors: [0xfff0a0, 0xff8a00, 0xe0207a, 0x5a1ec8],
            direction: true,
            covers: true,
        },
        Fire {
            label: "Fire",
            description: "Flames lick up from the bottom row and tear off at the top.",
            colors: [0xffd870, 0xff8a00, 0xff2e00, 0x8a0800],
            direction: false,
            covers: false,
        },
        Embers {
            label: "Embers",
            description: "A dark bed of coals glows in patches and lets sparks float up.",
            colors: [0xffb040, 0xff4a00, 0xa01000],
            direction: false,
            covers: false,
        },
        LavaLamp {
            label: "Lava lamp",
            description: "Fat blobs rise warm, melt together, cool and sink.",
            colors: [0xff7a00, 0xff1f5b, 0x7a1fd8],
            direction: false,
            covers: false,
        },
        Candles {
            label: "Candles",
            description: "Separate flames flicker, and a draught bends them all.",
            colors: [0xffd890, 0xff8c1a, 0xd03a00],
            direction: false,
            covers: false,
        },
        PlasmaStorm {
            label: "Plasma storm",
            description: "Bright arcs writhe from side to side and strike again elsewhere.",
            colors: [0xf0e0ff, 0x9a40ff, 0x2a30ff],
            direction: false,
            covers: false,
        },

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
