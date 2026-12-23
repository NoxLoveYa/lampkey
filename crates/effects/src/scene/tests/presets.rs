//! The check of the shipped scene presets, and the bench:
//! `cargo test --release -p effects -- --ignored bench_scenes --nocapture`.

use std::{fs, path::Path, time::Duration};

use led_core::{
    Dials, EffectKind, EffectSpec, KeyState, Layout, Scene,
    preset::{Kind, ONLINE_PRESET_LIMIT, Preset, PresetId},
    profile_file::schema_for,
};

use super::{FRAME, Run, dials};
use crate::{build, testing::board_60};

/// A preset with a scene is valid by the rules of `presets/README.md`; `cargo xtask presets check` looks for the base
/// layer. A name is taken once over all of them, and it is not the label of another scene. Every scene has a preset of
/// its own, which draws no other.
#[test]
fn shipped_scene_presets_are_valid() {
    let presets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets");
    let mut names = std::collections::BTreeSet::new();
    let mut seen = Vec::new();
    for (folder, kind) in [("effect", Kind::Effect), ("profile", Kind::Profile)] {
        let mut files: Vec<_> = fs::read_dir(presets.join(folder))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        for path in files {
            let file = format!("{folder}/{}", path.file_name().unwrap().to_string_lossy());
            let text = fs::read_to_string(&path).unwrap();
            let preset =
                Preset::parse(&text, ONLINE_PRESET_LIMIT).unwrap_or_else(|e| panic!("{file}: {e}"));
            assert!(
                names.insert(preset.name.to_lowercase()),
                "{file}: the name is taken"
            );
            let scenes: Vec<Scene> = preset
                .layers
                .iter()
                .filter_map(|l| match l.effect {
                    EffectSpec::Scene { scene, .. } => Some(scene),
                    _ => None,
                })
                .collect();
            let Some(&first) = scenes.first() else {
                continue;
            };
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(preset.kind, kind, "{file}: kind");
            let slug = file
                .strip_suffix(".json")
                .and_then(|f| f.split_once('/'))
                .expect("only .json in presets/")
                .1;
            assert!(
                PresetId::new(kind, slug).is_ok(),
                "{file}: a-z, 0-9 and '-' only"
            );
            preset.validate_for_sharing().unwrap();
            assert_eq!(value["schema"], schema_for(&preset.layers), "{file}");
            let other = Scene::ALL
                .iter()
                .find(|s| !scenes.contains(s) && s.label().eq_ignore_ascii_case(&preset.name));
            assert_eq!(other, None, "{file}: named like another scene");
            if scenes.iter().all(|&s| s == first) {
                seen.push(first);
            }
        }
    }
    for s in Scene::ALL {
        assert!(
            seen.contains(s),
            "{s:?} has no preset of its own in presets/"
        );
    }
}

/// Median and 95th percentile of one render, per scene, at 60 fps with a key press every 0.25 s. A scene with
/// settings runs a second time with all of them at their maximum.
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
    let cases = Scene::ALL.iter().flat_map(|&s| {
        let kind = EffectKind::Scene(s);
        let at_max = (!kind.dials().is_empty())
            .then(|| (format!("{s:?} max"), s, dials::all_at(kind, true)));
        [(format!("{s:?}"), s, Dials::default())]
            .into_iter()
            .chain(at_max)
    });
    for (name, s, settings) in cases {
        let spec = dials::spec(EffectKind::Scene(s), &s.default_colors(), 1.0, &settings);
        let mut line = format!("{name:<22}");
        for (layout, large) in [(board_60(), false), (full.clone(), true)] {
            let mut run = Run::new(build(&spec), layout);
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
                slow.push((name.clone(), median));
            }
        }
        println!("{line}");
    }
    if !cfg!(debug_assertions) {
        assert!(slow.is_empty(), "over the {BUDGET} µs budget: {slow:?}");
    }
}
