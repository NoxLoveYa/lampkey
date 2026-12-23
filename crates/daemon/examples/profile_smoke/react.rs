//! Reactive effects: injected key presses light the board, the light stays while the key is held, fades after the
//! release, and the board goes back to its idle frame. The profile alone makes the daemon listen to keys (no preview
//! subscription is made), so this also checks that Raw Input is registered for a reactive profile.

use std::{
    thread,
    time::{Duration, Instant},
};

use led_core::{DeviceId, EffectSpec, Frame, Layer, Rgb};

use crate::{
    keys::{self, KEY},
    session::Session,
};

const ORANGE: Rgb = Rgb::new(255, 138, 61);
/// How long a light may take to show after the press.
const LIGHT_WITHIN: Duration = Duration::from_millis(250);
/// How long it may take to fade out after the release (ripple: 2.2 s at speed 1.0, plus the frame rate's slack).
const DARK_WITHIN: Duration = Duration::from_secs(5);
const HOLD: Duration = Duration::from_millis(1500);

fn level(frame: &Frame, slot: usize) -> u32 {
    let c = frame[slot];
    u32::from(c.r) + u32::from(c.g) + u32::from(c.b)
}

fn dark(frame: &Frame) -> bool {
    frame.iter().all(|c| *c == Rgb::BLACK)
}

/// Polls `GetFrame` until `done` or `within` has passed; returns the elapsed time and the last frame.
fn wait_for(
    s: &mut Session,
    device: &DeviceId,
    within: Duration,
    mut done: impl FnMut(&Frame) -> bool,
) -> Result<(Duration, Frame), String> {
    let start = Instant::now();
    loop {
        let frame = s.frame(device)?;
        if done(&frame) {
            return Ok((start.elapsed(), frame));
        }
        if start.elapsed() > within {
            return Err(format!("not after {within:?}"));
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn reactive(
    s: &mut Session,
    device: &DeviceId,
    name: &str,
    spec: EffectSpec,
) -> Result<String, String> {
    let layout = s.layout(device)?;
    let slot = layout
        .index_of(KEY)
        .ok_or_else(|| format!("layout has no {KEY:?}"))?;
    let profile = s.saved_profile(name, vec![Layer::new(spec)], Some(30))?;
    s.activate(&profile)?;
    thread::sleep(Duration::from_millis(500));
    if !dark(&s.frame(device)?) {
        return Err("the board is not dark before the key press".into());
    }

    // Press: lit within the limit.
    keys::press();
    let (lit_after, first) = wait_for(s, device, LIGHT_WITHIN, |f| level(f, slot) > 0)
        .inspect_err(|_| keys::release())?;
    if lit_after > LIGHT_WITHIN {
        keys::release();
        return Err(format!("lit after {lit_after:?}"));
    }

    // Held: still lit at the end, and no dimmer than a moment after the press.
    let mut held_min = u32::MAX;
    let mut others = 0;
    let end = Instant::now() + HOLD;
    while Instant::now() < end {
        let frame = s.frame(device)?;
        held_min = held_min.min(level(&frame, slot));
        others = others.max(
            (0..frame.len())
                .filter(|&i| i != slot && level(&frame, i) > 0)
                .count(),
        );
        thread::sleep(Duration::from_millis(50));
    }
    let at_press = level(&first, slot);
    if held_min * 2 < at_press {
        keys::release();
        return Err(format!(
            "lit {at_press} at the press, but {held_min} while held"
        ));
    }

    // Release: fades (a dimmer frame shows on the way), then all dark.
    keys::release();
    let mut dimmer = false;
    let (dark_after, _) = wait_for(s, device, DARK_WITHIN, |f| {
        dimmer |= level(f, slot) > 0 && level(f, slot) < held_min;
        dark(f)
    })?;
    if !dimmer {
        return Err("no fading step was seen after the release".into());
    }

    // A tap (press and release 30 ms later) lights and fades as well.
    keys::press();
    thread::sleep(Duration::from_millis(30));
    keys::release();
    wait_for(s, device, LIGHT_WITHIN, |f| level(f, slot) > 0)
        .map_err(|e| format!("a tap did not light the key: {e}"))?;
    wait_for(s, device, DARK_WITHIN, dark)
        .map_err(|e| format!("the board did not go dark after a tap: {e}"))?;

    Ok(format!(
        "lit {lit_after:?} after the press at level {at_press}, held {held_min}+ for {HOLD:?}, \
         dark {dark_after:?} after the release, up to {others} other keys lit"
    ))
}

pub fn run(s: &mut Session, device: &DeviceId) {
    for (name, spec) in [
        (
            "fade",
            EffectSpec::Fade {
                colors: vec![ORANGE],
                speed: 1.0,
                settings: Default::default(),
            },
        ),
        (
            "ripple",
            EffectSpec::Ripple {
                colors: vec![ORANGE],
                speed: 1.0,
                settings: Default::default(),
            },
        ),
    ] {
        let result = reactive(s, device, name, spec);
        s.check(&format!("{name} reacts to a key"), result);
    }
}

/// `tap [ms]`: one press of the test key (30 ms by default), for `scripts/measure-idle.ps1 -Tap` and for GUI shots
/// of a held key.
pub fn tap(ms: Option<&str>) {
    let ms = ms.and_then(|m| m.parse().ok()).unwrap_or(30);
    keys::press();
    thread::sleep(Duration::from_millis(ms));
    keys::release();
}
