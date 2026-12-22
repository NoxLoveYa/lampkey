//! Contact sheets: 12 frames of a scene or preset on one board, as a PNG to look at.
//!
//! ```text
//! cargo run --release -p effects --example sheet -- <scene|preset.json|folder|all>
//!     [--board <layout.json>] [--out <dir>] [--from <s>] [--span <s>]
//! ```
//!
//! An ambient sheet is 12 moments evenly over the span (default 0 to 12 s). A reactive one plays the script
//! in `script.rs` and shows one gesture per row; with `--from` or `--span` it is even moments of that script.

mod draw;
mod script;

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use effects::{Compositor, KeyGrid, scale_brightness};
use led_core::{
    EffectKind, EffectSpec, KeyEvent, KeyState, Layer, Layout, Scene,
    preset::{ONLINE_PRESET_LIMIT, Preset},
};

const USAGE: &str = "usage: sheet <scene|preset.json|folder|all> [--board <layout.json>] [--out <dir>] [--from <s>] [--span <s>]";
const DEFAULT_BOARD: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../provider-wooting/layouts/wooting/60he-plus-ansi.json"
);
/// One engine frame at 60 fps.
const FRAME: Duration = Duration::from_micros(16_667);
const FRAMES: usize = 12;
/// The longest script to simulate, in seconds.
const MAX_SECONDS: f64 = 600.0;

struct Args {
    target: String,
    board: PathBuf,
    out: PathBuf,
    from: Option<f64>,
    span: Option<f64>,
}

/// One sheet to draw.
struct Subject {
    name: String,
    layers: Vec<Layer>,
    brightness: f32,
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: impl Iterator<Item = String>) -> Result<(), String> {
    let args = parse_args(args)?;
    let text = read(&args.board)?;
    let layout = Layout::from_json(&text).map_err(|e| format!("{}: {e}", args.board.display()))?;
    let board = args
        .board
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    fs::create_dir_all(&args.out).map_err(|e| format!("{}: {e}", args.out.display()))?;
    for subject in subjects(&args.target)? {
        let shots = play(&subject, &layout, args.from, args.span);
        let path = args.out.join(format!("{}-{board}.png", subject.name));
        draw::sheet(&layout, &shots)
            .save(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let full = std::path::absolute(&path).unwrap_or(path);
        println!("{}", full.display());
    }
    Ok(())
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let (mut target, mut from, mut span) = (None, None, None);
    let (mut board, mut out) = (
        PathBuf::from(DEFAULT_BOARD),
        PathBuf::from("target/fx-sheets"),
    );
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))
        };
        let seconds = |v: String| {
            v.parse::<f64>()
                .ok()
                .filter(|s| (0.0..=MAX_SECONDS).contains(s))
                .ok_or_else(|| format!("`{v}` is not 0 to {MAX_SECONDS} seconds"))
        };
        match arg.as_str() {
            "--board" => board = value()?.into(),
            "--out" => out = value()?.into(),
            "--from" => from = Some(seconds(value()?)?),
            "--span" => span = Some(seconds(value()?)?),
            _ if target.is_none() && !arg.starts_with('-') => target = Some(arg),
            _ => return Err(format!("unexpected `{arg}`\n{USAGE}")),
        }
    }
    Ok(Args {
        target: target.ok_or(USAGE)?,
        board,
        out,
        from,
        span,
    })
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn subjects(target: &str) -> Result<Vec<Subject>, String> {
    let of_scene = |scene: Scene| Subject {
        name: serde_json::to_value(scene)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
        layers: vec![Layer::new(EffectSpec::default_for(EffectKind::Scene(
            scene,
        )))],
        brightness: 1.0,
    };
    if target == "all" {
        return Ok(Scene::ALL.iter().map(|&s| of_scene(s)).collect());
    }
    let path = Path::new(target);
    if path.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|e| format!("{target}: {e}"))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        return files.iter().map(|f| of_file(f)).collect();
    }
    if path.is_file() {
        return Ok(vec![of_file(path)?]);
    }
    serde_json::from_value::<Scene>(target.into())
        .map(|s| vec![of_scene(s)])
        .map_err(|_| format!("`{target}` is no scene, file or folder\n{USAGE}"))
}

fn of_file(path: &Path) -> Result<Subject, String> {
    let preset = Preset::parse(&read(path)?, ONLINE_PRESET_LIMIT)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Subject {
        name: path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned()),
        layers: preset.layers,
        brightness: preset.brightness,
    })
}

/// Runs the subject at 60 fps and takes the sheet's frames on the way.
fn play(
    subject: &Subject,
    layout: &Layout,
    from: Option<f64>,
    span: Option<f64>,
) -> Vec<draw::Shot> {
    let mut compositor = Compositor::new(&subject.layers);
    let grid = KeyGrid::from_layout(layout);
    let (events, times) = if compositor.needs_input() {
        let times = match (from, span) {
            (None, None) => script::MOMENTS.to_vec(),
            _ => even(from.unwrap_or(0.0), span.unwrap_or(script::LENGTH)),
        };
        (script::events(layout), times)
    } else {
        (Vec::new(), even(from.unwrap_or(0.0), span.unwrap_or(12.0)))
    };
    let mut shots = Vec::with_capacity(times.len());
    let mut held = vec![false; layout.keys.len()];
    let (mut t, mut dt, mut next) = (Duration::ZERO, Duration::ZERO, 0);
    for &at in &times {
        let at = Duration::from_secs_f64(at);
        loop {
            let mut input = Vec::new();
            while let Some(e) = events.get(next).filter(|e| e.at <= t) {
                let key = layout.keys[e.key].id.base();
                for (held, k) in held.iter_mut().zip(&layout.keys) {
                    if k.id.base() == key {
                        *held = e.down;
                    }
                }
                input.push(KeyEvent {
                    key,
                    state: if e.down { KeyState::Down } else { KeyState::Up },
                    t,
                });
                next += 1;
            }
            let (mut frame, _) = compositor.render(&grid.ctx(t, dt, &input));
            let reached = t >= at;
            if reached {
                scale_brightness(&mut frame, subject.brightness);
                shots.push(draw::Shot {
                    at: at.as_secs_f64(),
                    colors: frame.iter().copied().collect(),
                    held: held.clone(),
                });
            }
            (t, dt) = (t + FRAME, FRAME);
            if reached {
                break;
            }
        }
    }
    shots
}

/// [`FRAMES`] moments from `from` to `from + span`.
fn even(from: f64, span: f64) -> Vec<f64> {
    (0..FRAMES)
        .map(|i| from + span * i as f64 / (FRAMES - 1) as f64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        Layout::from_json(&read(Path::new(DEFAULT_BOARD)).unwrap()).unwrap()
    }

    #[test]
    fn a_scene_sheet_has_twelve_frames_and_shows_its_presses() {
        let layout = layout();
        let ambient = &subjects("nebula").unwrap()[0];
        let shots = play(ambient, &layout, None, Some(1.0));
        assert_eq!(shots.len(), FRAMES);
        assert_eq!(shots[11].at, 1.0);

        let reactive = &subjects("water_drop").unwrap()[0];
        let shots = play(reactive, &layout, None, None);
        assert_eq!(shots.len(), FRAMES);
        assert!(shots.iter().any(|s| s.held.contains(&true)));
        assert!(shots.iter().all(|s| s.colors.len() == layout.keys.len()));
    }

    #[test]
    fn arguments() {
        let parse = |a: &[&str]| parse_args(a.iter().map(|s| (*s).to_owned()));
        let args = parse(&["all", "--span", "2.5"]).unwrap();
        assert_eq!((args.target.as_str(), args.span), ("all", Some(2.5)));
        for bad in [
            &[][..],
            &["all", "--span"],
            &["all", "--from", "-1"],
            &["a", "b"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        assert!(subjects("no_such_scene").is_err());
    }
}
