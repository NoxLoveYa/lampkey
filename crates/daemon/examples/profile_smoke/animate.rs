//! Animated profiles: the real effects run in the daemon and the frame the board got changes over time.

use std::{collections::HashSet, thread, time::Duration};

use led_core::{
    DeviceId, EffectSpec, Frame, KeyId, Layer, Rgb,
    device::DeviceStatus,
    effect::{Direction, rainbow_palette, spectrum_palette},
    ipc::{Request, Response},
    settings::OnExit,
};

use crate::session::{PREFIX, Session};

const ORANGE: Rgb = Rgb::new(255, 138, 61);
const WHITE: Rgb = Rgb::new(255, 255, 255);
/// Keys painted white over the wave.
const PAINTED: [KeyId; 4] = [KeyId::KeyW, KeyId::KeyA, KeyId::KeyS, KeyId::KeyD];
const SAMPLE_EVERY: Duration = Duration::from_millis(100);
const SAMPLES: usize = 30;

fn wave() -> EffectSpec {
    EffectSpec::Wave {
        speed: 1.0,
        direction: Direction::Right,
        colors: rainbow_palette(),
        settings: Default::default(),
    }
}

/// The effect named on the command line, with default parameters.
pub fn effect(name: &str) -> Option<EffectSpec> {
    Some(match name {
        "static" => EffectSpec::solid(ORANGE),
        "breathing" => EffectSpec::Breathing {
            colors: vec![ORANGE],
            speed: 1.0,
            settings: Default::default(),
        },
        "wave" => wave(),
        "spectrum" => EffectSpec::Spectrum {
            speed: 1.0,
            colors: spectrum_palette(),
            settings: Default::default(),
        },
        "ripple" => EffectSpec::Ripple {
            colors: vec![ORANGE],
            speed: 1.0,
            settings: Default::default(),
        },
        "fade" => EffectSpec::Fade {
            colors: vec![ORANGE],
            speed: 1.0,
            settings: Default::default(),
        },
        _ => return None,
    })
}

/// `GetFrame` every 100 ms for 3 s.
fn sample(s: &mut Session, device: &DeviceId) -> Result<Vec<Frame>, String> {
    let mut frames = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        thread::sleep(SAMPLE_EVERY);
        frames.push(s.frame(device)?);
    }
    Ok(frames)
}

fn distinct(frames: &[Frame]) -> usize {
    frames
        .iter()
        .map(|f| f.to_vec())
        .collect::<HashSet<_>>()
        .len()
}

fn animates(s: &mut Session, device: &DeviceId, name: &str, spec: EffectSpec) {
    let shown = s
        .saved_profile(name, vec![Layer::new(spec)], Some(30))
        .and_then(|p| s.activate(&p))
        .and_then(|()| sample(s, device))
        .and_then(|frames| match distinct(&frames) {
            n if n >= SAMPLES / 2 => Ok(format!("{n} different frames in {SAMPLES} samples")),
            n => Err(format!("only {n} different frames in {SAMPLES} samples")),
        });
    s.check(&format!("{name} animates"), shown);
}

/// Paint layer on top of a wave: the painted keys never change, the rest of the board does.
fn paint_over_wave(s: &mut Session, device: &DeviceId) {
    let painted = Layer::new(EffectSpec::Paint {
        keys: PAINTED.iter().map(|&k| (k, WHITE)).collect(),
    });
    let result = (|| {
        let layout = s.layout(device)?;
        let slots: Vec<usize> = PAINTED
            .iter()
            .map(|&k| layout.index_of(k).ok_or(format!("layout has no {k:?}")))
            .collect::<Result<_, _>>()?;
        let p = s.saved_profile(
            "paint over wave",
            vec![painted, Layer::new(wave())],
            Some(30),
        )?;
        s.activate(&p)?;
        let frames = sample(s, device)?;
        let held = frames.iter().all(|f| slots.iter().all(|&i| f[i] == WHITE));
        let moving: HashSet<Rgb> = frames.iter().map(|f| f[0]).collect();
        let others = (0..frames[0].len())
            .filter(|i| !slots.contains(i))
            .filter(|&i| frames.iter().any(|f| f[i] != frames[0][i]))
            .count();
        if !held {
            return Err("a painted key changed".into());
        }
        if others < frames[0].len() / 2 {
            return Err(format!("only {others} other keys changed"));
        }
        Ok(format!(
            "{} painted keys fixed, {others} others changed, key 0 had {} colors",
            slots.len(),
            moving.len()
        ))
    })();
    s.check("paint over wave", result);
}

pub fn run(s: &mut Session, device: &DeviceId) {
    animates(
        s,
        device,
        "breathing",
        EffectSpec::Breathing {
            colors: vec![ORANGE],
            speed: 1.0,
            settings: Default::default(),
        },
    );
    animates(
        s,
        device,
        "spectrum",
        EffectSpec::Spectrum {
            speed: 1.0,
            colors: spectrum_palette(),
            settings: Default::default(),
        },
    );
    animates(s, device, "wave", wave());
    paint_over_wave(s, device);
    // A static profile stops the animation: the frame stays put.
    let still = s
        .saved_profile("static", vec![Layer::new(EffectSpec::solid(ORANGE))], None)
        .and_then(|p| s.activate(&p))
        .and_then(|()| {
            thread::sleep(Duration::from_millis(500));
            sample(s, device)
        })
        .and_then(|frames| match distinct(&frames) {
            1 => Ok("one frame in 30 samples".to_string()),
            n => Err(format!("{n} different frames after switching to static")),
        });
    s.check("back to static", still);
}

/// `set <effect> <fps>`: makes `smoke measure` with that effect, sets the fps cap and the profile's fps to `fps`, and
/// activates it. Left in place for `scripts/measure-idle.ps1`; `clean` undoes it.
pub fn set(s: &mut Session, name: &str, fps: &str) {
    let (Some(spec), Ok(fps)) = (effect(name), fps.parse::<u8>()) else {
        eprintln!("usage: set <static|breathing|wave|spectrum|ripple|fade> <15|30|60>");
        std::process::exit(2);
    };
    let result = s.settings().and_then(|mut settings| {
        settings.fps_cap = fps;
        s.ok(Request::SetSettings(settings))?;
        let p = s.saved_profile("measure", vec![Layer::new(spec)], Some(fps))?;
        s.activate(&p)
    });
    s.check(
        &format!("set {name} at {fps} fps"),
        result.map(|()| String::new()),
    );
}

/// `watch <seconds> <moving|still>`: samples the active profile's frame and checks that it changes (or does not), for
/// pause checks with `scripts/send-session-event.ps1`. Needs a connected board.
pub fn watch(s: &mut Session, seconds: &str, expect: &str) {
    let (Ok(seconds), true) = (seconds.parse::<u64>(), matches!(expect, "moving" | "still")) else {
        eprintln!("usage: watch <seconds> <moving|still>");
        std::process::exit(2);
    };
    let result = s.call(Request::ListDevices).and_then(|r| match r {
        Response::Devices(list) => list
            .into_iter()
            .find(|d| d.status == DeviceStatus::Ready)
            .map(|d| d.id)
            .ok_or_else(|| "no keyboard is ready".to_string()),
        other => Err(format!("expected devices, got {other:?}")),
    });
    let result = result.and_then(|device| {
        let mut frames = Vec::new();
        for _ in 0..seconds * 10 {
            thread::sleep(SAMPLE_EVERY);
            frames.push(s.frame(&device)?);
        }
        let n = distinct(&frames);
        match (expect, n) {
            ("moving", n) if n > 1 => Ok(format!("{n} different frames in {seconds} s")),
            ("still", 1) => Ok(format!("one frame in {seconds} s")),
            _ => Err(format!(
                "{n} different frames in {seconds} s, expected {expect}"
            )),
        }
    });
    s.check(&format!("frame is {expect}"), result);
}

/// `exit <keep|restore>`: the setting the daemon applies when it quits.
pub fn on_exit(s: &mut Session, mode: &str) {
    let on_exit = match mode {
        "keep" => OnExit::Keep,
        "restore" => OnExit::Restore,
        _ => {
            eprintln!("usage: exit <keep|restore>");
            std::process::exit(2);
        }
    };
    let result = s.settings().and_then(|mut settings| {
        settings.on_exit = on_exit;
        s.ok(Request::SetSettings(settings))
    });
    s.check(&format!("on_exit {mode}"), result.map(|()| String::new()));
}

/// Deletes every `smoke *` profile; the daemon picks another active one when the active one goes.
pub fn delete_smoke_profiles(s: &mut Session) {
    let Ok(Response::Profiles(list)) = s.call(Request::ListProfiles) else {
        return;
    };
    for p in list.profiles.iter().filter(|p| p.name.starts_with(PREFIX)) {
        if let Err(e) = s.ok(Request::DeleteProfile { id: p.id.clone() }) {
            println!("FAIL delete {}: {e}", p.name);
            s.failures += 1;
        }
    }
}

/// `clean`: removes the profiles of `set` and the checks, and puts the fps cap back to the default.
pub fn clean(s: &mut Session) {
    delete_smoke_profiles(s);
    let result = s.settings().and_then(|mut settings| {
        settings.fps_cap = led_core::Settings::default().fps_cap;
        s.ok(Request::SetSettings(settings))
    });
    s.check("clean", result.map(|()| String::new()));
}
