//! Hardware smoke checks of the profile requests, the effects and the key source against a running daemon.
//!
//! Start the daemon (`LAMPKEY_INSTANCE=<label> lampkey.exe --tray`) with a keyboard plugged in, then run this
//! with the same `LAMPKEY_INSTANCE`.
//!
//! The static checks (the default), `animate`, `react` and `watch` read frames, which the daemon gives to Lampkey's
//! own window only: for them build it with `cargo build -p lampkey --release --features smoke-clients`. That build
//! is never shipped: build again without the feature before `scripts\installer.ps1` packages `target\release`.
//!
//! ```text
//! cargo run -p daemon --example profile_smoke --release                  # static profiles, draft, preview
//! cargo run -p daemon --example profile_smoke --release -- animate       # breathing, spectrum, paint over wave
//! cargo run -p daemon --example profile_smoke --release -- react         # fade and ripple with injected keys
//! cargo run -p daemon --example profile_smoke --release -- set wave 30   # leave "smoke measure" active (for
//!                                                                         # scripts/measure-idle.ps1)
//! cargo run -p daemon --example profile_smoke --release -- tap [ms]      # one key press (30 ms by default)
//! cargo run -p daemon --example profile_smoke --release -- motion rate wave 15 60   # timing marks, see
//! cargo run -p daemon --example profile_smoke --release -- motion press fade 30     # scripts/measure-motion.ps1
//! cargo run -p daemon --example profile_smoke --release -- watch 2 moving  # the frame changes (or: still)
//! cargo run -p daemon --example profile_smoke --release -- exit <keep|restore>  # set the on_exit setting
//! cargo run -p daemon --example profile_smoke --release -- clean         # delete every "smoke *" profile
//! ```
//!
//! The checks make profiles named `smoke ...`, then delete them and activate the profile that was active before.
//! `react` presses Left Ctrl through `SendInput` (harmless alone): do not run it while a game has focus.
//! Exit code 0 when every check passes.

mod animate;
mod keys;
mod motion;
mod react;
mod session;

use std::{thread, time::Duration};

use led_core::{
    DeviceId, EffectSpec, Layer, Profile, Rgb,
    device::{DeviceStatus, Event, Topic},
    ipc::{Request, Response, read_frame},
};
use session::Session;

const RED: Rgb = Rgb::new(255, 0, 0);
const BLUE: Rgb = Rgb::new(0, 0, 255);
/// Long enough to see a change on the board.
const LOOK: Duration = Duration::from_millis(1500);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut s = Session::connect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["clean"] => animate::clean(&mut s),
        ["set", effect, fps] => animate::set(&mut s, effect, fps),
        ["exit", mode] => animate::on_exit(&mut s, mode),
        ["motion", "rate", ref rest @ ..] => motion::rate(&mut s, rest),
        ["motion", "press", ref rest @ ..] => motion::press(&mut s, rest),
        ["tap"] => react::tap(None),
        ["tap", ms] => react::tap(Some(ms)),
        ["watch", seconds, expect] => animate::watch(&mut s, seconds, expect),
        [] | ["static"] => with_device(&mut s, static_checks),
        ["animate"] => with_device(&mut s, animate::run),
        ["react"] => with_device(&mut s, react::run),
        _ => {
            eprintln!(
                "usage: profile_smoke [static|animate|react|clean|set <effect> <fps>|exit <keep|restore>]"
            );
            std::process::exit(2);
        }
    }
    s.finish();
}

/// Finds the ready keyboard, remembers the active profile, runs `checks`, and puts everything back.
fn with_device(s: &mut Session, checks: fn(&mut Session, &DeviceId)) {
    let device = match s.call(Request::ListDevices) {
        Ok(Response::Devices(list)) => list.into_iter().find(|d| d.status == DeviceStatus::Ready),
        _ => None,
    };
    let Some(device) = device.map(|d| d.id) else {
        println!("FAIL device: no keyboard is ready");
        std::process::exit(1);
    };
    println!("device {device}");
    let original = match s.active() {
        Ok(id) => id,
        Err(e) => {
            println!("FAIL list: {e}");
            std::process::exit(1);
        }
    };
    let settings = s.settings().ok();
    checks(s, &device);
    // Leave the daemon as it was.
    animate::delete_smoke_profiles(s);
    let restored = s
        .ok(Request::SetActiveProfile { id: original })
        .and_then(|()| settings.map_or(Ok(()), |st| s.ok(Request::SetSettings(st))));
    s.check("clean up", restored.map(|()| String::new()));
}

impl Session {
    /// The frame the daemon last sent to `device` must be `color` on every key.
    fn shows(&mut self, device: &DeviceId, color: Rgb) -> Result<String, String> {
        thread::sleep(LOOK);
        let frame = self.frame(device)?;
        if frame.iter().all(|c| *c == color) {
            Ok(format!("{} keys {color}", frame.len()))
        } else {
            Err(format!("frame starts {:?}", frame.first()))
        }
    }

    fn static_profile(&mut self, name: &str, color: Rgb) -> Result<Profile, String> {
        self.saved_profile(name, vec![Layer::new(EffectSpec::solid(color))], None)
    }
}

fn static_checks(s: &mut Session, device: &DeviceId) {
    let made = (s.static_profile("red", RED), s.static_profile("blue", BLUE));
    let (red, blue) = match made {
        (Ok(red), Ok(blue)) => (red, blue),
        (a, b) => {
            println!("FAIL create: {:?} {:?}", a.err(), b.err());
            return;
        }
    };

    for (name, profile, color) in [
        ("red", &red, RED),
        ("blue", &blue, BLUE),
        ("red again", &red, RED),
    ] {
        let shown = s.activate(profile).and_then(|()| s.shows(device, color));
        s.check(&format!("switch to {name}"), shown);
    }

    // A draft shows at once and is gone after a revert.
    let mut draft = red.clone();
    draft.layers = vec![Layer::new(EffectSpec::solid(BLUE))];
    let previewed = s
        .ok(Request::PreviewProfile(draft.clone()))
        .and_then(|()| s.shows(device, BLUE));
    s.check("preview a draft", previewed);
    let reverted = s
        .profile(Request::RevertProfile)
        .and_then(|_| s.shows(device, RED));
    s.check("revert it", reverted);

    // Saving a draft keeps it: it shows after the draft is gone.
    let saved = s
        .ok(Request::PreviewProfile(draft.clone()))
        .and_then(|()| s.ok(Request::SaveProfile(draft)))
        .and_then(|()| s.profile(Request::RevertProfile))
        .and_then(|_| s.shows(device, BLUE));
    s.check("save a draft", saved);

    // The preview stream starts with the current frame, before brightness.
    let streamed = s.ok(Request::Subscribe(Topic::Preview)).and_then(|()| {
        // The first frame may have come before the reply.
        loop {
            if let Some(Event::Preview { frame, .. }) = s.previews.pop() {
                break Ok(format!("{} keys, first {}", frame.len(), frame[0]));
            }
            let message: Response = read_frame(&mut s.pipe).map_err(|e| e.to_string())?;
            if let Response::Event(event @ Event::Preview { .. }) = message {
                s.previews.push(event);
            }
        }
    });
    s.check("preview stream", streamed);
    let left = s.ok(Request::Unsubscribe(Topic::Preview));
    s.check("unsubscribe", left.map(|()| String::new()));
}
