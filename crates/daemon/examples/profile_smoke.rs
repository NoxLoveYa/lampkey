//! Hardware smoke check of the profile requests against a running daemon: no window, no input.
//!
//! Start the daemon (`LED_SETTER_INSTANCE=<label> led-setter.exe --tray`) with a keyboard plugged in, then run this
//! with the same `LED_SETTER_INSTANCE`:
//!
//! ```text
//! cargo run -p daemon --example profile_smoke --release
//! ```
//!
//! It makes two static profiles (red and blue), switches between them (the board changes color each time; GetFrame
//! must say so), previews a draft and reverts it, reads the preview stream once, and then deletes its two profiles
//! and activates the profile that was active before. Exit code 0 when every check passes.

use std::{thread, time::Duration};

use led_core::{
    DeviceId, EffectSpec, Layer, Profile, ProfileId, Rgb,
    device::{DeviceStatus, Event, Topic},
    ipc::{PROTOCOL, Request, Response, handshake, read_frame, write_frame},
};
use platform::ipc;

const RED: Rgb = Rgb::new(255, 0, 0);
const BLUE: Rgb = Rgb::new(0, 0, 255);
/// Long enough to see a change on the board.
const LOOK: Duration = Duration::from_millis(1500);

struct Session {
    pipe: ipc::IpcStream,
    failures: u32,
    /// Preview events that arrived while a reply was awaited.
    previews: Vec<Event>,
}

impl Session {
    fn call(&mut self, request: Request) -> Result<Response, String> {
        write_frame(&mut self.pipe, &request).map_err(|e| e.to_string())?;
        loop {
            let reply: Response = read_frame(&mut self.pipe).map_err(|e| e.to_string())?;
            match reply {
                Response::Event(event @ Event::Preview { .. }) => self.previews.push(event),
                Response::Event(_) => {}
                reply => return Ok(reply),
            }
        }
    }

    fn ok(&mut self, request: Request) -> Result<(), String> {
        match self.call(request)? {
            Response::Ok => Ok(()),
            other => Err(format!("expected Ok, got {other:?}")),
        }
    }

    fn profile(&mut self, request: Request) -> Result<Profile, String> {
        match self.call(request)? {
            Response::Profile(p) => Ok(p),
            other => Err(format!("expected a profile, got {other:?}")),
        }
    }

    fn active(&mut self) -> Result<ProfileId, String> {
        match self.call(Request::ListProfiles)? {
            Response::Profiles(list) => Ok(list.active.id),
            other => Err(format!("expected profiles, got {other:?}")),
        }
    }

    fn check(&mut self, name: &str, result: Result<String, String>) {
        match result {
            Ok(detail) => println!("PASS {name}: {detail}"),
            Err(e) => {
                self.failures += 1;
                println!("FAIL {name}: {e}");
            }
        }
    }

    /// The frame the daemon last sent to `device` must be `color` on every key.
    fn shows(&mut self, device: &DeviceId, color: Rgb) -> Result<String, String> {
        thread::sleep(LOOK);
        match self.call(Request::GetFrame {
            device: device.clone(),
        })? {
            Response::Frame(frame) if frame.iter().all(|c| *c == color) => {
                Ok(format!("{} keys {color}", frame.len()))
            }
            Response::Frame(frame) => Err(format!("frame starts {:?}", frame.first())),
            other => Err(format!("expected a frame, got {other:?}")),
        }
    }

    fn static_profile(&mut self, name: &str, color: Rgb) -> Result<Profile, String> {
        let mut profile = self.profile(Request::CreateProfile { name: name.into() })?;
        profile.layers = vec![Layer::new(EffectSpec::Static { color })];
        self.ok(Request::SaveProfile(profile.clone()))?;
        Ok(profile)
    }
}

fn main() {
    let pipe = match ipc::connect() {
        Ok(pipe) => pipe,
        Err(e) => {
            eprintln!(
                "cannot reach the daemon (is it running with the same LED_SETTER_INSTANCE?): {e}"
            );
            std::process::exit(2);
        }
    };
    let mut s = Session {
        pipe,
        failures: 0,
        previews: Vec::new(),
    };
    let hello = handshake(&mut s.pipe, led_core::APP_VERSION).map_err(|e| e.to_string());
    s.check(
        "hello",
        hello.and_then(|info| {
            (info.protocol == PROTOCOL)
                .then(|| format!("protocol {}", info.protocol))
                .ok_or_else(|| format!("protocol {} != {PROTOCOL}", info.protocol))
        }),
    );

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
    let made = (
        s.static_profile("smoke red", RED),
        s.static_profile("smoke blue", BLUE),
    );
    let (red, blue) = match made {
        (Ok(red), Ok(blue)) => (red, blue),
        (a, b) => {
            println!("FAIL create: {:?} {:?}", a.err(), b.err());
            std::process::exit(1);
        }
    };

    for (name, profile, color) in [
        ("red", &red, RED),
        ("blue", &blue, BLUE),
        ("red again", &red, RED),
    ] {
        let switched = s.ok(Request::SetActiveProfile {
            id: profile.id.clone(),
        });
        let shown = switched.and_then(|()| s.shows(&device, color));
        s.check(&format!("switch to {name}"), shown);
    }

    // A draft shows at once and is gone after a revert.
    let mut draft = red.clone();
    draft.layers = vec![Layer::new(EffectSpec::Static { color: BLUE })];
    let previewed = s
        .ok(Request::PreviewProfile(draft))
        .and_then(|()| s.shows(&device, BLUE));
    s.check("preview a draft", previewed);
    let reverted = s
        .profile(Request::RevertProfile)
        .and_then(|_| s.shows(&device, RED));
    s.check("revert it", reverted);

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

    // Leave the daemon as it was.
    let restored = s
        .ok(Request::SetActiveProfile { id: original })
        .and_then(|()| s.ok(Request::DeleteProfile { id: red.id }))
        .and_then(|()| s.ok(Request::DeleteProfile { id: blue.id }));
    s.check("clean up", restored.map(|()| String::new()));

    if s.failures > 0 {
        println!("{} check(s) failed", s.failures);
        std::process::exit(1);
    }
    println!("all checks passed");
}
