//! Never strobe.

use std::{fs, path::Path};

use led_core::{
    Direction, KeyState, Rgb, Scene,
    preset::{ONLINE_PRESET_LIMIT, Preset},
};

use super::{FRAME, Run, Stack, in_parallel, on_keyboard, scene_with};
use crate::{Compositor, Effect, Rgba, limiter, testing::board_60, testing::light};

/// A key event of a test script: the frame it happens in, the slot, down or up.
type Stroke = (usize, usize, KeyState);

/// `count` presses, `per_second`, the key up again after 4 frames.
fn typing(per_second: f32, count: usize, slot: impl Fn(usize) -> usize) -> Vec<Stroke> {
    (0..count)
        .flat_map(|i| {
            let at = 1 + (i as f32 * 60.0 / per_second) as usize;
            [
                (at, slot(i), KeyState::Down),
                (at + 4, slot(i), KeyState::Up),
            ]
        })
        .collect()
}

pub(super) fn gestures() -> Vec<(&'static str, Vec<Stroke>)> {
    let held = |keys: usize| {
        (0..keys)
            .map(|i| (1 + i, 10 + i * 6, KeyState::Down))
            .collect()
    };
    vec![
        ("in a row", typing(10.0, 30, |i| 15 + i % 10)),
        ("everywhere", typing(10.0, 30, |i| (i * 23 + 5) % 65)),
        ("two keys", typing(10.0, 30, |i| 30 + i % 2)),
        ("one key", typing(8.0, 24, |_| 30)),
        ("one held", vec![(1, 32, KeyState::Down)]),
        (PALM, held(8)),
    ]
}

/// The most rises of `swing` or more, each after a fall as large, within any 60 frames.
fn flashes(series: &[f32], swing: f32) -> usize {
    let (mut low, mut high, mut up) = (series[0], series[0], false);
    let mut rises = Vec::new();
    for (i, &x) in series.iter().enumerate() {
        if up {
            high = high.max(x);
            if high - x >= swing {
                (up, low) = (false, x);
            }
        } else {
            low = low.min(x);
            if x - low >= swing {
                (up, high) = (true, x);
                rises.push(i);
            }
        }
    }
    (0..rises.len())
        .map(|a| {
            rises[a..]
                .iter()
                .take_while(|&&r| r - rises[a] < 60)
                .count()
        })
        .max()
        .unwrap_or(0)
}

/// Eight keys within 100 ms are a palm: the whole board lights once, as it must.
const PALM: &str = "eight held";

/// Plays `script` on the 60HE+. No key, pressed or not, may flash more than 3 times in any second: its
/// brightest channel rising by 0.4 of full after a fall as large. Unless the gesture is `name`d a palm, the
/// board as a whole may not jump from dark to bright within 100 ms.
pub(super) fn strobes(
    effect: Box<dyn Effect>,
    name: &str,
    script: &[Stroke],
    frames: usize,
) -> Option<String> {
    let mut run = Run::new(effect, board_60());
    let mut keys = vec![Vec::with_capacity(frames); run.grid.len()];
    let mut means: Vec<f32> = Vec::with_capacity(frames);
    for frame in 0..frames {
        let now: Vec<_> = script
            .iter()
            .filter(|s| s.0 == frame)
            .map(|s| (s.1, s.2))
            .collect();
        let (out, _) = run.play(FRAME, &now);
        for (series, px) in keys.iter_mut().zip(&out) {
            series.push(f32::from(value(*px)));
        }
        let mean = out.iter().map(|px| light(*px)).sum::<f32>() / out.len() as f32;
        if name != PALM && means.len() > 5 && mean - means[means.len() - 6] >= 0.5 {
            return Some(format!("the board flashes at frame {frame}"));
        }
        means.push(mean);
    }
    let (key, most) = keys
        .iter()
        .map(|series| flashes(series, 102.0))
        .enumerate()
        .max_by_key(|&(_, n)| n)?;
    (most > 3).then(|| format!("key {key} flashes {most} times in a second"))
}

/// The brightest channel of an opaque pixel.
fn value(px: Rgba) -> u8 {
    px.rgb.r.max(px.rgb.g).max(px.rgb.b)
}

/// The most key frames the limiter may change in all the runs of a scene below; none for a scene not listed. It
/// would hide any strobe from the check: a scene that leans on it more is to be calmed, or raised here on purpose.
const LEANS: &[(Scene, usize)] = &[
    (Scene::BubbleBlower, 6192),
    (Scene::Butterflies, 7797),
    (Scene::Candles, 370),
    (Scene::Dominoes, 4384),
    (Scene::DrippingGoo, 85),
    (Scene::Echo, 9994),
    (Scene::Equaliser, 856),
    (Scene::FallingBlocks, 1492),
    (Scene::Fire, 81),
    (Scene::FireflySwarm, 4223),
    (Scene::Fireworks, 13937),
    (Scene::Footprints, 1838),
    (Scene::FrostCrystals, 4668),
    (Scene::Galaxy, 12),
    (Scene::GravityWell, 7124),
    (Scene::InkBloom, 2190),
    (Scene::InkInWater, 59),
    (Scene::JellyPoke, 18971),
    (Scene::Koi, 1161),
    (Scene::Lightning, 3461),
    (Scene::MeteorShower, 215),
    (Scene::MeteorStrike, 7002),
    (Scene::NightTrain, 1200),
    (Scene::PaintSplat, 5704),
    (Scene::PaperFan, 7714),
    (Scene::Portal, 21023),
    (Scene::Rain, 46),
    (Scene::Shockwave, 28424),
    (Scene::SilkRibbon, 347),
    (Scene::SlimeCells, 910),
    (Scene::Snake, 366),
    (Scene::Snowfall, 592),
    (Scene::SolarWind, 3),
    (Scene::Sparks, 27318),
    (Scene::StickyGoo, 6011),
    (Scene::Supernova, 5470),
    (Scene::TidalPull, 14008),
    (Scene::TugOfWar, 5404),
    (Scene::TypingHeat, 37),
    (Scene::Vines, 120),
    (Scene::Vortex, 804),
    (Scene::Warp, 16748),
    (Scene::WaterDrop, 54118),
    (Scene::Zip, 10081),
];

#[test]
fn no_scene_flashes_more_than_three_times_a_second() {
    let palettes = |s: Scene| {
        [
            ("white", vec![Rgb::WHITE]),
            ("red", vec![Rgb::new(255, 0, 0)]),
            ("blue", vec![Rgb::new(0, 0, 255)]),
            ("default", s.default_colors()),
        ]
    };
    let failed = in_parallel(Scene::ALL, |&s| {
        let mut failed = Vec::new();
        let before = limiter::CHANGED.get();
        for (shade, colors) in palettes(s) {
            for speed in [1.0, 4.0] {
                let play = |name: &str, script: &[Stroke], frames| {
                    let effect = on_keyboard(s, colors.clone(), speed, Direction::Right);
                    strobes(effect, name, script, frames)
                        .map(|why| format!("{s:?}, {shade}, speed {speed}, {name}: {why}"))
                };
                if !s.needs_input() {
                    failed.extend(play("nobody typing", &[], 900));
                    continue;
                }
                for (name, script) in gestures() {
                    failed.extend(play(name, &script, 240));
                }
            }
        }
        let leant = limiter::CHANGED.get() - before;
        let most = LEANS.iter().find(|l| l.0 == s).map_or(0, |l| l.1);
        if leant > most {
            failed.push(format!("LEANS (Scene::{s:?}, {leant}),"));
        }
        failed
    });
    assert!(failed.is_empty(), "strobes: {failed:#?}");
}

/// The limit holds for a stack with its layers' light put together, in every preset of `presets/`; with typing, in
/// Lampkey's own. A shared preset is held to more before it is published ([`crate::flash`]), and one that flashes
/// only while someone types may be published with a warning.
#[test]
fn no_preset_flashes() {
    let presets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets");
    let own: std::collections::BTreeSet<String> = led_core::preset::builtin()
        .iter()
        .map(|(id, _)| format!("{id}.json"))
        .collect();
    let paths: Vec<_> = ["effect", "profile"]
        .into_iter()
        .flat_map(|folder| fs::read_dir(presets.join(folder)).unwrap())
        .map(|e| e.unwrap().path())
        .collect();
    let failed = in_parallel(&paths, |path| {
        let text = fs::read_to_string(path).unwrap();
        let preset = Preset::parse(&text, ONLINE_PRESET_LIMIT).unwrap();
        let file = path.file_name().unwrap().to_string_lossy();
        let effect = || Box::new(Stack(Compositor::new(&preset.layers))) as Box<dyn Effect>;
        let play = |name: &str, script: &[Stroke], frames| {
            strobes(effect(), name, script, frames).map(|why| format!("{file}, {name}: {why}"))
        };
        let folder = path.parent().and_then(Path::file_name).unwrap();
        let shared = !own.contains(&format!("{}/{file}", folder.to_string_lossy()));
        if shared || !effect().needs_input() {
            return play("nobody typing", &[], 600).into_iter().collect();
        }
        let gestures = gestures().into_iter();
        gestures
            .filter(|(name, _)| ["everywhere", "two keys", PALM].contains(name))
            .filter_map(|(name, script)| play(name, &script, 240))
            .collect()
    });
    assert!(failed.is_empty(), "strobes: {failed:#?}");
}

/// The WCAG general flash: relative luminance up by 0.1 or more after a fall as large. These three twinkle
/// enough to meet it, so the scene itself holds it: the limiter, on value, is not what keeps them calm.
#[test]
fn the_twinkling_scenes_hold_the_wcag_flash_limit_themselves() {
    let cases = [
        (Scene::Plankton, &[1.0][..]),
        (Scene::Jelly, &[1.0]),
        (Scene::PoolLight, &[1.0, 2.0, 4.0]),
    ];
    let failed = in_parallel(&cases, |&(s, speeds)| {
        let mut failed = Vec::new();
        for (shade, colors) in [("white", vec![Rgb::WHITE]), ("default", s.default_colors())] {
            for &speed in speeds {
                let most = wcag_flashes(scene_with(s, colors.clone(), speed), 3600);
                if most > 3 {
                    failed.push(format!("{s:?}, {shade}, speed {speed}: {most} a second"));
                }
            }
        }
        failed
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The most WCAG general flashes within a second on any key of the 60HE+, over `frames` with nobody typing.
pub(super) fn wcag_flashes(effect: Box<dyn Effect>, frames: usize) -> usize {
    let mut run = Run::new(effect, board_60());
    let mut keys = vec![Vec::with_capacity(frames); run.grid.len()];
    for _ in 0..frames {
        for (series, px) in keys.iter_mut().zip(run.idle(FRAME).0) {
            series.push(luminance(px));
        }
    }
    keys.iter().map(|k| flashes(k, 0.1)).max().unwrap_or(0)
}

/// The relative luminance of a pixel over black, from its sRGB channels.
fn luminance(px: Rgba) -> f32 {
    let linear = |c: u8| {
        let c = (f32::from(c) * f32::from(px.a) / 255.0).round() / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(px.rgb.r) + 0.7152 * linear(px.rgb.g) + 0.0722 * linear(px.rgb.b)
}

#[test]
fn a_flash_is_a_rise_after_a_fall_as_large() {
    let series = |values: &[f32]| flashes(values, 0.4);
    assert_eq!(series(&[1.0, 0.7, 1.0, 0.7, 1.0]), 0);
    assert_eq!(series(&[0.0, 0.5, 0.0, 0.5, 0.0, 0.5]), 3);
    assert_eq!(series(&[0.0, 0.2, 0.4, 0.6, 0.0]), 1);
    let apart: Vec<f32> = (0..180)
        .map(|i| if i % 60 == 1 { 1.0 } else { 0.0 })
        .collect();
    assert_eq!(series(&apart), 1);
}
