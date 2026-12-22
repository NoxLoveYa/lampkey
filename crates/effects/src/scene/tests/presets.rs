//! The check of `presets/lab/`, and the bench:
//! `cargo test --release -p effects -- --ignored bench_scenes --nocapture`.

use std::{fs, path::Path, time::Duration};

use led_core::{
    EffectSpec, KeyState, Layout, Scene,
    preset::{ONLINE_PRESET_LIMIT, Preset},
    profile_file::schema_for,
};

use super::{FRAME, Run, scene};
use crate::testing::board_60;

/// `presets/lab/`: one scene that lights the board (`effect`), or a stack of up to 3 layers with a scene among them
/// (`profile`); `cargo xtask presets check` looks for the base layer. A name is taken once, the shipped presets'
/// included, and it is not the label of another scene.
#[test]
fn lab_presets_are_valid_scene_presets() {
    let presets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets");
    let files = |folder: &str| {
        let mut files: Vec<_> = fs::read_dir(presets.join(folder))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        files
    };
    let read = |path: &Path| {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(path).unwrap();
        let preset =
            Preset::parse(&text, ONLINE_PRESET_LIMIT).unwrap_or_else(|e| panic!("{file}: {e}"));
        (file, text, preset)
    };
    let mut names: std::collections::BTreeSet<String> = ["effect", "profile"]
        .into_iter()
        .flat_map(files)
        .map(|path| read(&path).2.name.to_lowercase())
        .collect();
    let mut seen = Vec::new();
    for path in files("lab") {
        let (file, text, preset) = read(&path);
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let (kind, layers) = match value["kind"].as_str() {
            Some("effect") => (led_core::preset::Kind::Effect, 1..=1),
            Some("profile") => (led_core::preset::Kind::Profile, 2..=3),
            other => panic!("{file}: kind {other:?}"),
        };
        let slug = file
            .strip_suffix(".json")
            .expect("only .json in presets/lab");
        assert!(
            led_core::preset::PresetId::new(kind, slug).is_ok(),
            "{file}: a-z, 0-9 and '-' only"
        );
        preset.validate_for_sharing().unwrap();
        assert_eq!(value["schema"], schema_for(&preset.layers), "{file}");
        assert!(preset.meta.description.is_some(), "{file}: a description");
        assert!(
            names.insert(preset.name.to_lowercase()),
            "{file}: the name is taken"
        );
        assert!(layers.contains(&preset.layers.len()), "{file}: layers");
        let scenes: Vec<Scene> = preset
            .layers
            .iter()
            .filter_map(|l| match l.effect {
                EffectSpec::Scene { scene, .. } => Some(scene),
                _ => None,
            })
            .collect();
        let first = *scenes.first().unwrap_or_else(|| panic!("{file}: no scene"));
        let other = Scene::ALL
            .iter()
            .find(|s| !scenes.contains(s) && s.label().eq_ignore_ascii_case(&preset.name));
        assert_eq!(other, None, "{file}: named like another scene");
        // A `stack-` file mixes scenes: it does not stand in for a scene's own preset.
        if !file.starts_with("stack-") {
            seen.push(first);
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
    const BUDGET: f64 = 50.0;
    let full = Layout::from_json(include_str!(
        "../../../../provider-wooting/layouts/wooting/two-he-ansi.json"
    ))
    .unwrap();
    println!(
        "{:<22} {:>16} {:>16}",
        "scene (µs)",
        "60HE+ med / p95",
        format!("{} med / p95", full.keys.len())
    );
    let mut slow = Vec::new();
    for &s in Scene::ALL {
        let mut line = format!("{:<22}", format!("{s:?}"));
        for (layout, large) in [(board_60(), false), (full.clone(), true)] {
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
            if large && median >= BUDGET {
                slow.push((s, median));
            }
        }
        println!("{line}");
    }
    if !cfg!(debug_assertions) {
        assert!(slow.is_empty(), "over the {BUDGET} µs budget: {slow:?}");
    }
}
