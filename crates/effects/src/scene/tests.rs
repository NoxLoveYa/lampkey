//! What every scene must do, over `Scene::ALL` (no exception list), the check of `presets/lab/`, and the
//! bench: `cargo test --release -p effects -- --ignored bench_scenes --nocapture`.

use std::{fs, path::Path, time::Duration};

use led_core::{
    Direction, EffectSpec, KeyEvent, KeyState, Layout, LayoutVariant, Rgb, Scene,
    preset::{ONLINE_PRESET_LIMIT, Preset},
    profile_file::schema_for,
};

use super::build;
use crate::{Effect, KeyGrid, Next, Rgba, testing::ms};

/// One 60 fps frame.
const FRAME: Duration = Duration::from_micros(16_667);
const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Right,
    Direction::Up,
    Direction::Down,
];

fn board_60() -> Layout {
    Layout::from_json(include_str!(
        "../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
    ))
    .unwrap()
}

fn empty_board() -> Layout {
    Layout {
        id: "empty".into(),
        name: "Empty".into(),
        model: "Empty".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys: Vec::new(),
        size: [0.0, 0.0],
    }
}

fn scene_with(scene: Scene, colors: Vec<Rgb>, speed: f32) -> Box<dyn Effect> {
    build(scene, colors, speed, Direction::Right)
}

fn scene(scene: Scene) -> Box<dyn Effect> {
    scene_with(scene, scene.default_colors(), 1.0)
}

/// One effect instance driven like the engine does it.
struct Run {
    effect: Box<dyn Effect>,
    layout: Layout,
    grid: KeyGrid,
    t: Duration,
}

impl Run {
    fn new(effect: Box<dyn Effect>, layout: Layout) -> Self {
        let grid = KeyGrid::from_layout(&layout);
        Self {
            effect,
            layout,
            grid,
            t: Duration::ZERO,
        }
    }

    /// Renders `dt` after the last frame, with the keys of `slots` going `state`.
    fn frame(&mut self, dt: Duration, slots: &[usize], state: KeyState) -> (Vec<Rgba>, Next) {
        self.t += dt;
        let input: Vec<KeyEvent> = slots
            .iter()
            .filter_map(|&slot| self.layout.keys.get(slot))
            .map(|key| KeyEvent {
                key: key.id,
                state,
                t: self.t,
            })
            .collect();
        let mut out = vec![Rgba::CLEAR; self.grid.len()];
        let next = self
            .effect
            .render(&self.grid.ctx(self.t, dt, &input), &mut out);
        (out, next)
    }

    fn idle(&mut self, dt: Duration) -> (Vec<Rgba>, Next) {
        self.frame(dt, &[], KeyState::Down)
    }
}

/// How bright a key is over a black layer, `0.0..=1.0`.
fn light(px: Rgba) -> f32 {
    let [r, g, b] = [px.rgb.r, px.rgb.g, px.rgb.b].map(f32::from);
    (0.2126 * r + 0.7152 * g + 0.0722 * b) * f32::from(px.a) / (255.0 * 255.0)
}

fn lit(out: &[Rgba]) -> bool {
    out.iter().any(|px| light(*px) > 0.02)
}

#[test]
fn a_scene_reports_whether_it_reads_input() {
    for &s in Scene::ALL {
        assert_eq!(scene(s).needs_input(), s.needs_input(), "{s:?}");
    }
}

#[test]
fn survives_odd_boards_colors_speeds_and_frame_times() {
    let many: Vec<Rgb> = (0..16)
        .map(|i| Rgb::new(i * 16, 255 - i * 16, 90))
        .collect();
    for &s in Scene::ALL {
        for colors in [vec![Rgb::WHITE], many.clone()] {
            for speed in [0.1, 4.0] {
                for layout in [
                    board_60(),
                    Layout::generic_grid(6, 21),
                    Layout::generic_grid(1, 1),
                    empty_board(),
                ] {
                    for direction in DIRECTIONS {
                        let keys: Vec<usize> = (0..layout.keys.len()).collect();
                        let effect = build(s, colors.clone(), speed, direction);
                        let mut run = Run::new(effect, layout.clone());
                        run.idle(Duration::ZERO);
                        run.frame(Duration::ZERO, &keys, KeyState::Down);
                        run.frame(Duration::from_secs(10), &[], KeyState::Down);
                        run.frame(Duration::ZERO, &keys, KeyState::Up);
                        for &key in &keys {
                            run.frame(FRAME, &[key], KeyState::Down);
                            run.frame(ms(1), &[key], KeyState::Up);
                        }
                        run.frame(Duration::from_secs(10), &[], KeyState::Down);
                        // Days later.
                        run.frame(Duration::from_secs(1_000_000), &keys, KeyState::Down);
                        run.idle(FRAME);
                    }
                }
            }
        }
    }
}

#[test]
fn the_same_calls_give_the_same_frames() {
    for &s in Scene::ALL {
        let frames = || {
            let mut run = Run::new(scene(s), board_60());
            (0..240)
                .map(|i| match i % 40 {
                    3 => run.frame(FRAME, &[(i / 7) % 61], KeyState::Down).0,
                    9 => run.frame(FRAME, &[(i / 7) % 61], KeyState::Up).0,
                    _ => run.idle(FRAME).0,
                })
                .collect::<Vec<_>>()
        };
        assert!(frames() == frames(), "{s:?}");
    }
}

#[test]
fn lights_the_board_with_one_two_and_six_colors() {
    let six = led_core::effect::rainbow_palette();
    for &s in Scene::ALL {
        for colors in [vec![six[0]], six[..2].to_vec(), six.clone()] {
            let n = colors.len();
            let mut run = Run::new(scene_with(s, colors, 1.0), board_60());
            let (first, _) = run.idle(Duration::ZERO);
            if s.needs_input() {
                assert!(!lit(&first), "{s:?}: dark before a press");
                run.frame(FRAME, &[30], KeyState::Down);
            }
            let mut seen = false;
            for _ in 0..600 {
                let (out, _) = run.idle(FRAME);
                seen |= lit(&out);
                if s.covers() {
                    assert!(out.iter().all(|px| px.a == 255), "{s:?} says it covers");
                }
            }
            assert!(seen, "{s:?} with {n} colors stays black");
        }
    }
}

#[test]
fn a_reactive_scene_goes_dark_and_sleeps() {
    let reactive = Scene::ALL.iter().filter(|s| s.needs_input());
    for &s in reactive {
        for speed in [0.1, 1.0, 4.0] {
            let mut run = Run::new(scene_with(s, s.default_colors(), speed), board_60());
            let (out, next) = run.idle(Duration::ZERO);
            assert!(out.iter().all(|px| px.a == 0), "{s:?}: transparent at rest");
            assert_eq!(next, Next::OnInput, "{s:?}");
            let keys: Vec<usize> = (0..run.grid.len()).collect();
            run.frame(FRAME, &keys, KeyState::Down);
            run.frame(FRAME, &keys, KeyState::Up);
            // 30 s of scene time at most, in frames no longer than the engine's: a simulation caps its steps.
            let step = ms(33);
            let limit = (30.0 / speed / step.as_secs_f32()) as usize;
            let asleep = (0..limit).any(|_| {
                let (out, next) = run.idle(step);
                next == Next::OnInput && out.iter().all(|px| px.a == 0)
            });
            assert!(asleep, "{s:?} at speed {speed} is still busy after 30 s");
            // And it stays there.
            let (out, next) = run.idle(Duration::from_secs(60));
            assert!(out.iter().all(|px| px.a == 0));
            assert_eq!(next, Next::OnInput);
        }
    }
}

/// Never strobe. A key may go from dark to bright at most 3 times in any second, and the board as a whole
/// may not jump from dark to bright within 100 ms. White is the worst case. A reactive scene gets one press.
#[test]
fn never_flashes() {
    for &s in Scene::ALL {
        for colors in [vec![Rgb::WHITE], s.default_colors()] {
            for speed in [1.0, 4.0] {
                let mut run = Run::new(scene_with(s, colors.clone(), speed), board_60());
                let keys = run.grid.len();
                // Per key: whether it is bright, and when it last became so.
                let mut bright = vec![false; keys];
                let mut rises: Vec<Vec<usize>> = vec![Vec::new(); keys];
                let mut means = Vec::new();
                for frame in 0..1200 {
                    let (out, _) = match frame {
                        1 if s.needs_input() => run.frame(FRAME, &[30], KeyState::Down),
                        7 if s.needs_input() => run.frame(FRAME, &[30], KeyState::Up),
                        _ => run.idle(FRAME),
                    };
                    for (i, px) in out.iter().enumerate() {
                        let level = light(*px);
                        if !bright[i] && level > 0.4 {
                            bright[i] = true;
                            // The first frame of an ambient scene is not a change.
                            if frame > 0 {
                                rises[i].push(frame);
                                let recent = rises[i].iter().filter(|&&f| frame - f < 60).count();
                                assert!(recent <= 3, "{s:?} at speed {speed}: key {i} flashes");
                            }
                        } else if bright[i] && level < 0.15 {
                            bright[i] = false;
                        }
                    }
                    let mean = out.iter().map(|px| light(*px)).sum::<f32>() / keys as f32;
                    if let Some(&before) = means.iter().rev().nth(5) {
                        assert!(
                            mean - before < 0.5,
                            "{s:?} at speed {speed}: the board flashes"
                        );
                    }
                    means.push(mean);
                }
            }
        }
    }
}

#[test]
fn lab_presets_are_valid_scene_presets() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets/lab");
    let mut seen = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let slug = file
            .strip_suffix(".json")
            .expect("only .json in presets/lab");
        assert!(
            led_core::preset::PresetId::new(led_core::preset::Kind::Effect, slug).is_ok(),
            "{file}: a-z, 0-9 and '-' only"
        );
        let text = fs::read_to_string(&path).unwrap();
        let preset =
            Preset::parse(&text, ONLINE_PRESET_LIMIT).unwrap_or_else(|e| panic!("{file}: {e}"));
        preset.validate_for_sharing().unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["schema"], schema_for(&preset.layers), "{file}");
        assert_eq!(value["kind"], "effect", "{file}");
        assert!(preset.meta.description.is_some(), "{file}: a description");
        assert!(
            names.insert(preset.name.to_lowercase()),
            "{file}: the name is taken"
        );
        match &preset.layers[0].effect {
            EffectSpec::Scene { scene, .. } => seen.push(*scene),
            other => panic!("{file}: not a scene but {other:?}"),
        }
    }
    for s in Scene::ALL {
        assert!(seen.contains(s), "{s:?} has no preset in presets/lab");
    }
}

/// Median and 95th percentile of one render, per scene, at 60 fps with a key press every 0.25 s.
#[test]
#[ignore = "benchmark: run in release"]
fn bench_scenes() {
    const FRAMES: usize = 2000;
    let generic = Layout::generic_grid(6, 21);
    assert_eq!(generic.keys.len(), 126);
    println!(
        "{:<22} {:>16} {:>16}",
        "scene (µs)", "60HE+ med / p95", "126 med / p95"
    );
    let mut slow = Vec::new();
    for &s in Scene::ALL {
        let mut line = format!("{:<22}", format!("{s:?}"));
        for layout in [board_60(), generic.clone()] {
            let mut run = Run::new(scene(s), layout);
            let keys = run.grid.len();
            let mut times: Vec<Duration> = (0..FRAMES)
                .map(|i| {
                    let key = [(i / 15 * 17) % keys];
                    let (slots, state): (&[usize], _) = match i % 15 {
                        0 => (&key, KeyState::Down),
                        5 => (&key, KeyState::Up),
                        _ => (&[], KeyState::Down),
                    };
                    let start = std::time::Instant::now();
                    let out = run.frame(FRAME, slots, state);
                    let took = start.elapsed();
                    std::hint::black_box(out);
                    took
                })
                .collect();
            times.sort();
            let us = |d: Duration| d.as_secs_f64() * 1e6;
            let (median, p95) = (us(times[FRAMES / 2]), us(times[FRAMES * 95 / 100]));
            line += &format!(" {median:>7.1} / {p95:>6.1}");
            if layout_is_large(run.grid.len()) && median >= 60.0 {
                slow.push((s, median));
            }
        }
        println!("{line}");
    }
    if !cfg!(debug_assertions) {
        assert!(slow.is_empty(), "over the 60 µs budget: {slow:?}");
    }
}

fn layout_is_large(keys: usize) -> bool {
    keys == 126
}
