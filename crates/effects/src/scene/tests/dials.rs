//! The checks of the settings (`docs/EFFECT-SETTINGS.md` 4), over every effect and whatever dials it declares, plain
//! ones included. There is no exception list: a range that fails is narrowed. Default is today is in `golden.rs`.

use led_core::{
    BlendMode, Dial, Dials, EffectKind, EffectSpec, KeyState, Layer, Layout, Rgb, Scene,
    dial::percent, effect::rainbow_palette,
};

use super::{FRAME, Run, controls::differ, empty_board, flashes, in_parallel, stack, survive};
use crate::{
    build,
    testing::{board_60, light, ms},
};

/// The extreme runs: an orthogonal array for up to seven things with two ends. Things 1 to 6 are the dials, thing 7
/// the speed. Each pair of ends meets in two runs.
const RUNS: u32 = 8;
const SPEED: u32 = 7;

fn at_max(run: u32, thing: u32) -> bool {
    (run & thing).count_ones() % 2 == 1
}

/// The settings and the speed of one extreme run.
fn extreme(kind: EffectKind, run: u32) -> (Dials, f32) {
    let all = kind.dials();
    let mut dials = Dials::default();
    for (thing, dial) in (1..).zip(all) {
        let end = if at_max(run, thing) {
            dial.max
        } else {
            dial.min
        };
        dials.set(all, dial.id, end);
    }
    (dials, if at_max(run, SPEED) { 4.0 } else { 1.0 })
}

/// Every dial of `kind` at one end.
pub(super) fn all_at(kind: EffectKind, max: bool) -> Dials {
    let all = kind.dials();
    let mut dials = Dials::default();
    for dial in all {
        dials.set(all, dial.id, if max { dial.max } else { dial.min });
    }
    dials
}

/// A new layer's spec of `kind` with these colours, this speed and these settings, where it has them.
pub(super) fn spec(kind: EffectKind, colors: &[Rgb], speed: f32, dials: &Dials) -> EffectSpec {
    let mut spec = EffectSpec::default_for(kind);
    if let Some(settings) = spec.settings_mut() {
        *settings = dials.clone();
    }
    let mut file = serde_json::to_value(&spec).unwrap();
    for (name, value) in [
        ("colors", serde_json::json!(colors)),
        ("speed", serde_json::json!(speed)),
    ] {
        if let Some(field) = file.get_mut(name) {
            *field = value;
        }
    }
    serde_json::from_value(file).unwrap()
}

/// Every effect with settings.
fn kinds() -> Vec<EffectKind> {
    let scenes = Scene::ALL.iter().map(|&s| EffectKind::Scene(s));
    let all = EffectKind::ALL.into_iter().chain(scenes);
    all.filter(|k| !k.dials().is_empty()).collect()
}

/// The ends and choices of `dials` that nobody would see on `kind`.
fn unseen(kind: EffectKind, dials: &[Dial]) -> Vec<String> {
    let mut colors = EffectSpec::default_for(kind)
        .colors()
        .map(<[Rgb]>::to_vec)
        .unwrap_or_default();
    // One colour is too few to show where colours sit.
    if colors.len() < 2 {
        colors = rainbow_palette();
    }
    let layers = |settings: &Dials| {
        let mut layers = vec![Layer::new(spec(kind, &colors, 1.0, settings))];
        // It only shades what is below, and black hides that in this mode only.
        if kind == EffectKind::Scene(Scene::GravityWell) {
            layers[0].blend = BlendMode::Cover;
            layers.push(Layer::new(EffectSpec::solid(Rgb::WHITE)));
        }
        layers
    };
    let usual = layers(&Dials::default());
    let mut failed = Vec::new();
    for dial in dials {
        for value in dial.others() {
            let mut changed = Dials::default();
            changed.set(dials, dial.id, value);
            if !differ(&usual, &layers(&changed), 40) {
                failed.push(format!("{kind:?}: {} at {value}", dial.id));
            }
        }
    }
    failed
}

#[test]
fn every_dial_shows() {
    let failed = in_parallel(&kinds(), |&kind| unseen(kind, kind.dials()));
    assert!(failed.is_empty(), "nobody can see: {failed:#?}");
}

/// The check above can fail: a dial that no effect reads is reported at both ends, the real one beside it is not.
#[test]
fn a_dial_that_does_nothing_is_reported() {
    let idle = percent("idle", "Idle", 0.0, 100.0, 200.0);
    let dials = [led_core::dial::wave::DARK, idle];
    assert_eq!(
        unseen(EffectKind::Wave, &dials),
        ["Wave: idle at 0", "Wave: idle at 200"]
    );
}

#[test]
fn the_extremes_do_not_strobe() {
    let failed = in_parallel(&kinds(), |&kind| {
        let mut failed = Vec::new();
        let own = EffectSpec::default_for(kind).colors().map(<[Rgb]>::to_vec);
        let palettes = [("white", Some(vec![Rgb::WHITE])), ("default", own)];
        for (shade, colors) in palettes.iter().filter_map(|(n, c)| Some((n, c.as_ref()?))) {
            for run in 0..RUNS {
                let (dials, speed) = extreme(kind, run);
                let layer = Layer::new(spec(kind, colors, speed, &dials));
                let mut play = |name: &str, script: &[_], frames| {
                    let effect = stack(std::slice::from_ref(&layer));
                    let why = flashes::strobes(effect, name, script, frames);
                    let at = format!("{kind:?}, {shade}, run {run}, {name}");
                    failed.extend(why.map(|why| format!("{at}: {why}")));
                };
                if !kind.needs_input() {
                    play("nobody typing", &[], 900);
                    continue;
                }
                for (name, script) in flashes::gestures() {
                    if ["everywhere", "one key", "one held"].contains(&name) {
                        play(name, &script, 240);
                    }
                }
            }
        }
        failed
    });
    assert!(failed.is_empty(), "strobes: {failed:#?}");
}

/// The most frames of 900 in a row without a key at 10 % light.
fn longest_dark(kind: EffectKind, speed: f32, dials: &Dials) -> usize {
    let layer = Layer::new(spec(kind, &[Rgb::WHITE], speed, dials));
    let mut run = Run::new(stack(&[layer]), board_60());
    let (mut dark, mut longest) = (0, 0);
    for _ in 0..900 {
        let (out, _) = run.idle(FRAME);
        dark = if out.iter().any(|px| light(*px) >= 0.1) {
            0
        } else {
            dark + 1
        };
        longest = longest.max(dark);
    }
    longest
}

/// Nobody typing, the board is never without light for more than 5 s, unless the effect is as it comes.
#[test]
fn the_extremes_are_not_dark() {
    let failed = in_parallel(&kinds(), |&kind| {
        let mut failed = Vec::new();
        for run in 0..RUNS {
            if kind.needs_input() {
                break;
            }
            let (dials, speed) = extreme(kind, run);
            let longest = longest_dark(kind, speed, &dials);
            if longest > 300 && longest > longest_dark(kind, speed, &Dials::default()) {
                failed.push(format!("{kind:?}, run {run}: dark for {longest} frames"));
            }
        }
        failed
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_twinkling_scenes_hold_the_wcag_flash_limit_at_the_extremes() {
    let mut cases = [Scene::Plankton, Scene::Jelly, Scene::PoolLight]
        .map(EffectKind::Scene)
        .to_vec();
    cases.retain(|k| !k.dials().is_empty());
    let failed = in_parallel(&cases, |&kind| {
        let mut failed = Vec::new();
        for run in 0..RUNS {
            let effect = build(&spec(kind, &[Rgb::WHITE], 1.0, &extreme(kind, run).0));
            let most = flashes::wcag_flashes(effect, 1800);
            if most > 3 {
                failed.push(format!("{kind:?}, run {run}: {most} a second"));
            }
        }
        failed
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn a_reactive_effect_at_its_ends_answers_and_goes_dark() {
    let reactive: Vec<_> = kinds().into_iter().filter(|k| k.needs_input()).collect();
    let failed = in_parallel(&reactive, |&kind| {
        let mut failed = Vec::new();
        for max in [false, true] {
            let effect = build(&spec(kind, &[Rgb::WHITE], 1.0, &all_at(kind, max)));
            let mut run = Run::new(effect, board_60());
            run.idle(FRAME);
            let (out, _) = run.frame(FRAME, &[30], KeyState::Down);
            if light(out[30]) <= 0.4 {
                failed.push(format!("{kind:?}, all at max {max}: the key stays dark"));
            }
            run.frame(FRAME, &[30], KeyState::Up);
            let asleep = (0..30_000 / 33).any(|_| {
                let (out, next) = run.idle(ms(33));
                next == crate::Next::OnInput && out.iter().all(|px| px.a == 0)
            });
            if !asleep {
                failed.push(format!("{kind:?}, all at max {max}: busy after 30 s"));
            }
        }
        failed
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_extremes_survive_odd_boards() {
    let failed = in_parallel(&kinds(), |&kind| {
        for run in 0..RUNS {
            let (dials, speed) = extreme(kind, run);
            let spec = spec(kind, &[Rgb::WHITE], speed, &dials);
            for layout in [
                empty_board(),
                Layout::generic_grid(1, 1),
                Layout::generic_grid(6, 21),
            ] {
                survive(build(&spec), &layout);
            }
        }
        Vec::new()
    });
    assert!(failed.is_empty());
}
