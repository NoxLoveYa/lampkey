//! Timing runs for `scripts/measure-motion.ps1`: they print `MARK <name> <unix microseconds>` at the moments that
//! matter (a settings change, a key press) and the script lines them up with the daemon's debug log, whose
//! lines carry the same wall clock.

use std::{
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use led_core::{Layer, ipc::Request};

use crate::{animate::effect, keys, session::Session};

fn mark(name: &str) {
    let us = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros());
    println!("MARK {name} {us}");
}

fn usage() -> ! {
    eprintln!(
        "usage: motion rate <effect> <from fps> <to fps> | motion press <effect> <fps> [hold ms]"
    );
    std::process::exit(2);
}

/// Activates a profile of `effect` that follows the settings' cap, with the cap at `fps`.
fn start(s: &mut Session, effect_name: &str, fps: u8) -> Result<(), String> {
    let spec = effect(effect_name).ok_or("unknown effect")?;
    let mut settings = s.settings()?;
    settings.fps_cap = fps;
    s.ok(Request::SetSettings(settings))?;
    let profile = s.saved_profile("motion", vec![Layer::new(spec)], None)?;
    s.activate(&profile)
}

/// `rate <effect> <from> <to>`: runs at `from`, then changes the cap to `to` through the same request the GUI sends.
pub fn rate(s: &mut Session, args: &[&str]) {
    let [name, from, to] = args else { usage() };
    let (Ok(from), Ok(to)) = (from.parse::<u8>(), to.parse::<u8>()) else {
        usage()
    };
    let result = start(s, name, from).and_then(|()| {
        thread::sleep(Duration::from_millis(2500));
        let mut settings = s.settings()?;
        settings.fps_cap = to;
        mark("set");
        let reply = s.ok(Request::SetSettings(settings));
        mark("reply");
        thread::sleep(Duration::from_millis(2500));
        mark("end");
        reply
    });
    s.check(
        &format!("rate {name} {from} -> {to}"),
        result.map(|()| String::new()),
    );
}

/// `press <effect> <fps> [hold ms]`: one key press and release on a dark board.
pub fn press(s: &mut Session, args: &[&str]) {
    let (name, fps, hold) = match args {
        [name, fps] => (name, fps, "30"),
        [name, fps, hold] => (name, fps, *hold),
        _ => usage(),
    };
    let (Ok(fps), Ok(hold)) = (fps.parse::<u8>(), hold.parse::<u64>()) else {
        usage()
    };
    let result = start(s, name, fps).map(|()| {
        thread::sleep(Duration::from_millis(1500));
        mark("press");
        keys::press();
        thread::sleep(Duration::from_millis(hold));
        mark("release");
        keys::release();
        thread::sleep(Duration::from_millis(4500));
        mark("end");
    });
    s.check(
        &format!("press {name} at {fps} fps"),
        result.map(|()| String::new()),
    );
}
