//! The scenes: the effects of [`EffectSpec::Scene`](crate::EffectSpec::Scene), as names and metadata.
//! The code that draws them is in `effects/src/scene/`.
//!
//! To add one, add an entry at the end of its block in the `scenes!` call below. The block decides
//! [`Scene::needs_input`].

use serde::{Deserialize, Serialize};

use crate::{color::Rgb, effect::Role};

/// Ambient scenes that light most of the board on their own, though they leave some keys clear.
const FULL_ENOUGH: [Scene; 6] = [
    Scene::Fire,
    Scene::Embers,
    Scene::LavaLamp,
    Scene::Tide,
    Scene::AuroraCurtains,
    Scene::DrippingGoo,
];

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

            pub fn role(self) -> Role {
                if self.needs_input() {
                    Role::Reactive
                } else if self.covers() || FULL_ENOUGH.contains(&self) {
                    Role::Base
                } else {
                    Role::Animated
                }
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
        // Space and fire.
        StarField {
            label: "Star field",
            description: "Stars fly out of the middle and grow bright toward the edges.",
            colors: [0x7fd0ff, 0x2f7bff, 0x9a4dff],
            direction: false,
            covers: false,
        },
        NightSky {
            label: "Night sky",
            description: "A few stars turn slowly together, and now and then one falls.",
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

        // Water, goo and patterns.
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
        // Grounds: sand, stone, cloth and sky.
        Dunes {
            label: "Dunes",
            description: "Ridges of sand creep over the board, each with a hard shadow behind it.",
            colors: [0xfff0b8, 0xffbe3a, 0x8a3a10],
            direction: true,
            covers: true,
        },
        Marble {
            label: "Marble",
            description: "Pale stone with a few veins, and light that slides over the polish.",
            colors: [0xfff8ee, 0xffe0c0, 0xd09a30],
            direction: true,
            covers: true,
        },
        Weave {
            label: "Weave",
            description: "Broad bands of cloth go over and under each other, with a thin thread in it.",
            colors: [0x0aa04a, 0x0a3a6a, 0xe8e03a],
            direction: true,
            covers: true,
        },
        Daybreak {
            label: "Daybreak",
            description: "The sun rises, crosses the board and sets, then the moon has its turn.",
            colors: [0x10205a, 0xff6a5a, 0xffd08a, 0x6ac8ff],
            direction: false,
            covers: true,
        },

        // Bodies that move over any base.
        SilkRibbon {
            label: "Silk ribbon",
            description: "A ribbon waves from edge to edge, twists and shows its back.",
            colors: [0xff1f3c, 0xffc030],
            direction: false,
            covers: false,
        },
        Koi {
            label: "Koi",
            description: "Fish swim in wide curves, turn, rest and pass below each other.",
            colors: [0xff5a1a, 0xffe6c8, 0xe02010],
            direction: false,
            covers: false,
        },
        Butterflies {
            label: "Butterflies",
            description: "Wings open and close in small hops across the board, and sit down.",
            colors: [0xffb01a, 0xff3f7a, 0x7a2cff],
            direction: false,
            covers: false,
        },
        Pendulum {
            label: "Pendulum",
            description: "A round weight swings from edge to edge and leaves a fading arc.",
            colors: [0xffe0a0, 0xe09a20],
            direction: false,
            covers: false,
        },
        Eclipse {
            label: "Eclipse",
            description: "A black disc with a burning rim crosses the board and puts out what lies below.",
            colors: [0xfffbe0, 0xffb84a],
            direction: false,
            covers: false,
        },
        Searchlights {
            label: "Searchlights",
            description: "Beams stand on the bottom edge, lean across the board and cross.",
            colors: [0xffe9a8, 0x5ad0ff],
            direction: false,
            covers: false,
        },
        Equaliser {
            label: "Equaliser",
            description: "Columns jump to a steady built-in beat, each with a cap that hangs and falls.",
            colors: [0xe8ff3a, 0x2ad03a, 0x0a8a3a],
            direction: false,
            covers: false,
        },
        NightTrain {
            label: "Night train",
            description: "A lit train passes, window by window, and then the board waits for the next one.",
            colors: [0xfff6d8, 0xffc45a, 0xff3a2a],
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
        // Liquid and slow.
        JellyPoke {
            label: "Jelly press",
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

        // Space and energy.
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

        // Shapes that open, stack, unfold and take sides.
        Zip {
            label: "Zip",
            description: "Each press unzips its row to the lining; let go and the sliders close it again.",
            colors: [0x0a4aff, 0xc8e8ff],
            direction: false,
            covers: false,
        },
        FallingBlocks {
            label: "Falling blocks",
            description: "Each press drops a block; they pile up, and a full row glows and is gone.",
            colors: [0xd8ff1a, 0xff2e88, 0x00d6c8, 0xff9a00],
            direction: false,
            covers: false,
        },
        PaperFan {
            label: "Paper fan",
            description: "A fan unfolds rib by rib from each key, sways while you hold it and folds up again.",
            colors: [0xffd23a, 0x00e0a0, 0x0a6cff],
            direction: false,
            covers: false,
        },
        TugOfWar {
            label: "Tug of war",
            description: "Each key pushes the border to the other side; at the edge of the board one side wins.",
            colors: [0xff3a1f, 0x00d0b0],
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
