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
        JellyPoke {
            label: "Jelly",
            description: "A jelly under each key: pushed flat while you hold it, wobbling when you let go.",
            colors: [0xffd0b8, 0xff3f7a, 0xd4146e],
            direction: false,
            covers: false,
        },
        StickyGoo {
            label: "Sticky goo",
            description: "A blob sits on your key and stretches to the next one like gum, until the thread snaps.",
            colors: [0xb6ff2e, 0x35e04a, 0x00a878],
            direction: false,
            covers: false,
        },
        InkBloom {
            label: "Ink bloom",
            description: "Drops of ink creep outward through wet paper, mix and thin out.",
            colors: [0x2440ff, 0xe0218a, 0x00b8d9],
            direction: false,
            covers: false,
        },
        PaintSplat {
            label: "Paint splat",
            description: "Each press throws paint: a blot, flying drops and a run that drips, then flakes off.",
            colors: [0xff2e63, 0xffc400, 0x00c2ff, 0x7dff3a],
            direction: false,
            covers: false,
        },
        BubbleBlower {
            label: "Bubbles",
            description: "Hold a key to blow a bubble; let go and it floats up and pops.",
            colors: [0x2fe0ff, 0xff4fc3, 0x7a55ff],
            direction: false,
            covers: false,
        },
        FrostCrystals {
            label: "Frost",
            description: "An ice crystal shoots out of each key, then thaws from the tips.",
            colors: [0xf2fbff, 0x6fd3ff, 0x2456ff],
            direction: false,
            covers: false,
        },
        Vines {
            label: "Vines",
            description: "A vine winds from key to key after your typing, flowers and withers.",
            colors: [0x1fbf3a, 0xa8e02a, 0xff4fa8],
            direction: false,
            covers: false,
        },
        TypingHeat {
            label: "Typing heat",
            description: "Keys heat up like metal where you type and cool slowly.",
            colors: [0xa81000, 0xff3000, 0xffa000, 0xfff0c0],
            direction: false,
            covers: false,
        },
        FireflySwarm {
            label: "Firefly swarm",
            description: "Presses scatter a few fireflies; a held key is a lamp they circle.",
            colors: [0xffb01f, 0xffe23c, 0xa6ff2e],
            direction: false,
            covers: false,
        },
        Footprints {
            label: "Footprints",
            description: "Something unseen walks from key to key after your fingers.",
            colors: [0xfff3d6, 0xffa03c, 0xb0381e],
            direction: false,
            covers: false,
        },
        TidalPull {
            label: "Tidal pull",
            description: "Your key pulls a hidden sea up from both sides; let go and it sloshes back.",
            colors: [0xdffcff, 0x17b8e8, 0x1a3fd6],
            direction: false,
            covers: false,
        },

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
