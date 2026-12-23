//! Default is today: every effect, as a new layer of it, draws what it drew when the files in `golden/` were
//! recorded, before effects had settings. `GOLDEN_RECORD=<folder>` writes those files into the folder instead.

use std::{collections::BTreeMap, env, fs, path::Path};

use led_core::{EffectKind, EffectSpec, KeyState, Layer, Scene};

use super::{FRAME, Run, Stack, in_parallel};
use crate::{Compositor, testing::board_60};

/// The files, one for each file of dials.
const FILES: [&str; 5] = [
    "plain",
    "space_fire",
    "water_patterns",
    "reactive_slow",
    "reactive_energy",
];
/// The frames looked at, at 60 a second: 1, 4, 9 and 17 s.
const FRAMES: [usize; 4] = [60, 240, 540, 1020];
const KEYS: usize = 16;
/// Of 255: sine differs between systems.
const TOLERANCE: u8 = 3;

fn file(kind: EffectKind) -> &'static str {
    let EffectKind::Scene(scene) = kind else {
        return FILES[0];
    };
    let at = |s: Scene| Scene::ALL.iter().position(|&x| x == s);
    match scene.needs_input() {
        false if at(scene) < at(Scene::PoolLight) => FILES[1],
        false => FILES[2],
        true if at(scene) < at(Scene::Supernova) => FILES[3],
        true => FILES[4],
    }
}

/// The name in files.
fn name(kind: EffectKind) -> String {
    let spec = serde_json::to_value(EffectSpec::default_for(kind)).unwrap();
    let name = spec.get("scene").unwrap_or(&spec["type"]);
    name.as_str().unwrap().to_owned()
}

/// A line for each moment, `name second rrggbb...`: [`KEYS`] keys of the 60HE+ with 3 presses a second.
fn picture(kind: EffectKind) -> Vec<String> {
    let layer = Layer::new(EffectSpec::default_for(kind));
    let effect = Box::new(Stack(Compositor::new(&[layer])));
    let mut run = Run::new(effect, board_60());
    let keys = run.grid.len();
    let mut lines = Vec::new();
    run.idle(std::time::Duration::ZERO);
    for frame in 1..=FRAMES[FRAMES.len() - 1] {
        let slot = (frame / 20 * 23 + 5) % keys;
        let strokes: &[(usize, KeyState)] = match frame % 20 {
            0 => &[(slot, KeyState::Down)],
            8 => &[(slot, KeyState::Up)],
            _ => &[],
        };
        let (out, _) = run.play(FRAME, strokes);
        if FRAMES.contains(&frame) {
            let colors: Vec<String> = (0..KEYS)
                .map(|i| out[i * keys / KEYS].rgb)
                .map(|c| format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b))
                .collect();
            lines.push(format!(
                "{} {} {}",
                name(kind),
                frame / 60,
                colors.join(" ")
            ));
        }
    }
    lines
}

/// Whether two lines differ by more than [`TOLERANCE`] on a channel of a key.
fn differs(a: &str, b: &str) -> bool {
    let channels = |line: &str| -> Vec<u8> {
        line.split_whitespace()
            .skip(2)
            .flat_map(|key| (0..3).map(move |i| u8::from_str_radix(&key[2 * i..2 * i + 2], 16)))
            .map(Result::unwrap)
            .collect()
    };
    let (a, b) = (channels(a), channels(b));
    a.len() != b.len() || a.iter().zip(&b).any(|(a, b)| a.abs_diff(*b) > TOLERANCE)
}

#[test]
fn default_is_today() {
    let kinds: Vec<EffectKind> = EffectKind::ALL
        .into_iter()
        .chain(Scene::ALL.iter().map(|&s| EffectKind::Scene(s)))
        .collect();
    if let Some(folder) = env::var_os("GOLDEN_RECORD") {
        for golden in FILES {
            let of_file = kinds.iter().filter(|&&k| file(k) == golden);
            let text: String = of_file
                .flat_map(|&k| picture(k))
                .map(|l| l + "\n")
                .collect();
            let path = Path::new(&folder).join(format!("{golden}.txt"));
            fs::write(path, text).unwrap();
        }
        return;
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/scene/tests/golden");
    let recorded: BTreeMap<String, String> = FILES
        .iter()
        .flat_map(|golden| {
            let text = fs::read_to_string(folder.join(format!("{golden}.txt"))).unwrap();
            text.lines()
                .map(|line| {
                    let moment: Vec<&str> = line.split_whitespace().take(2).collect();
                    (moment.join(" "), line.to_owned())
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let failed = in_parallel(&kinds, |&kind| {
        let mut failed = Vec::new();
        for now in picture(kind) {
            let moment: Vec<&str> = now.split_whitespace().take(2).collect();
            match recorded.get(&moment.join(" ")) {
                Some(then) if !differs(then, &now) => {}
                Some(then) => failed.push(format!("was {then}\nis  {now}")),
                None => failed.push(format!("not recorded: {now}")),
            }
        }
        failed
    });
    assert!(
        failed.is_empty(),
        "not today's picture:\n{}",
        failed.join("\n")
    );
}
