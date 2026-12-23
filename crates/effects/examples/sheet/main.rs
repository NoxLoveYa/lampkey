//! Contact sheets: 12 frames of an effect or preset on one board, as a PNG to look at.
//!
//! ```text
//! cargo run --release -p effects --example sheet -- <effect|preset.json|folder|all|dials>
//!     [--set <setting>=<value>]... [--board <layout.json>] [--out <dir>] [--from <s>] [--span <s>]
//! ```
//!
//! `all` is every scene. `dials` is every effect with settings: as it comes, then each setting at each end (or each
//! other choice). `--set` draws one effect with settings changed, as the screen would: `tide --set rest_low=3`.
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

const USAGE: &str = "usage: sheet <effect|preset.json|folder|all|dials> [--set <setting>=<value>]... [--board <layout.json>] [--out <dir>] [--from <s>] [--span <s>]";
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
    set: Vec<(String, f32)>,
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
    for subject in subjects(&args.target, &args.set)? {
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
    let mut set = Vec::new();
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
            "--set" => {
                let pair = value()?;
                let parsed = pair
                    .split_once('=')
                    .and_then(|(id, v)| Some((id.to_owned(), v.parse::<f32>().ok()?)));
                set.push(parsed.ok_or_else(|| format!("`{pair}` is not <setting>=<number>"))?);
            }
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
        set,
        board,
        out,
        from,
        span,
    })
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn kinds() -> impl Iterator<Item = EffectKind> {
    let scenes = Scene::ALL.iter().map(|&s| EffectKind::Scene(s));
    EffectKind::ALL.into_iter().chain(scenes)
}

/// The name in files.
fn name_of(kind: EffectKind) -> String {
    let spec = serde_json::to_value(EffectSpec::default_for(kind)).ok();
    spec.and_then(|s| {
        let name = s.get("scene").or_else(|| s.get("type"))?;
        name.as_str().map(str::to_owned)
    })
    .unwrap_or_default()
}

/// The effect as one layer, with these of its settings changed.
fn of_kind(kind: EffectKind, set: &[(String, f32)]) -> Result<Subject, String> {
    let mut spec = EffectSpec::default_for(kind);
    let mut name = name_of(kind);
    for (id, value) in set {
        let known = kind.dials().iter().any(|d| d.id == id);
        let Some(settings) = spec.settings_mut().filter(|_| known) else {
            return Err(format!("{} has no setting `{id}`", name_of(kind)));
        };
        settings.set(kind.dials(), id, *value);
        name += &format!("-{id}={value}");
    }
    Ok(Subject {
        name,
        layers: vec![Layer::new(spec)],
        brightness: 1.0,
    })
}

fn subjects(target: &str, set: &[(String, f32)]) -> Result<Vec<Subject>, String> {
    if let Some(kind) = kinds().find(|&k| name_of(k) == target) {
        return Ok(vec![of_kind(kind, set)?]);
    }
    if !set.is_empty() {
        return Err(format!("--set needs an effect, not `{target}`\n{USAGE}"));
    }
    if target == "all" {
        return Scene::ALL
            .iter()
            .map(|&s| of_kind(EffectKind::Scene(s), &[]))
            .collect();
    }
    if target == "dials" {
        let mut all = Vec::new();
        for kind in kinds().filter(|k| !k.dials().is_empty()) {
            all.push(of_kind(kind, &[])?);
            for dial in kind.dials() {
                for value in dial.others() {
                    all.push(of_kind(kind, &[(dial.id.to_owned(), value)])?);
                }
            }
        }
        return Ok(all);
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
    Err(format!("`{target}` is no effect, file or folder\n{USAGE}"))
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
        let ambient = &subjects("nebula", &[]).unwrap()[0];
        let shots = play(ambient, &layout, None, Some(1.0));
        assert_eq!(shots.len(), FRAMES);
        assert_eq!(shots[11].at, 1.0);

        let reactive = &subjects("water_drop", &[]).unwrap()[0];
        let shots = play(reactive, &layout, None, None);
        assert_eq!(shots.len(), FRAMES);
        assert!(shots.iter().any(|s| s.held.contains(&true)));
        assert!(shots.iter().all(|s| s.colors.len() == layout.keys.len()));
    }

    #[test]
    fn settings_are_drawn_at_their_ends_or_as_set() {
        let all = subjects("dials", &[]).unwrap();
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        for name in [
            "wave",
            "wave-edges=1",
            "tide",
            "tide-rest_low=10",
            "tide-low=10",
        ] {
            assert!(names.contains(&name), "{name} in {names:?}");
        }
        let args = parse_args(
            ["tide", "--set", "rest_low=3"]
                .map(str::to_owned)
                .into_iter(),
        );
        let args = args.unwrap();
        let tide = &subjects(&args.target, &args.set).unwrap()[0];
        assert_eq!(tide.name, "tide-rest_low=3");
        assert!(!tide.layers[0].effect.settings().unwrap().is_empty());
        assert!(subjects("tide", &[("dark".to_owned(), 1.0)]).is_err());
        assert!(subjects("all", &args.set).is_err());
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
        assert!(subjects("no_such_scene", &[]).is_err());
    }
}
