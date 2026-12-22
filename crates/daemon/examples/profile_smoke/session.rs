//! The pipe to the daemon and the requests the smoke checks repeat.

use led_core::{
    DeviceId, Frame, Layer, Layout, Profile, ProfileId, Settings,
    device::Event,
    ipc::{Request, Response, handshake, read_frame, write_frame},
    profile_file::ProfileFile,
};
use platform::ipc;

/// Name prefix of every profile these checks make, so `clean` can find them.
pub const PREFIX: &str = "smoke ";

pub struct Session {
    pub pipe: ipc::IpcStream,
    pub failures: u32,
    /// Preview events that arrived while a reply was awaited.
    pub previews: Vec<Event>,
}

impl Session {
    /// Connects and says hello; exits with code 2 when the daemon is not there.
    pub fn connect() -> Self {
        let pipe = match ipc::connect() {
            Ok(pipe) => pipe,
            Err(e) => {
                eprintln!(
                    "cannot reach the daemon (is it running with the same LED_SETTER_INSTANCE?): {e}"
                );
                std::process::exit(2);
            }
        };
        let mut s = Self {
            pipe,
            failures: 0,
            previews: Vec::new(),
        };
        let hello = handshake(&mut s.pipe, led_core::APP_VERSION).map_err(|e| e.to_string());
        s.check(
            "hello",
            hello.and_then(|info| {
                (info.protocol == led_core::ipc::PROTOCOL)
                    .then(|| format!("protocol {}", info.protocol))
                    .ok_or_else(|| {
                        format!("protocol {} != {}", info.protocol, led_core::ipc::PROTOCOL)
                    })
            }),
        );
        s
    }

    pub fn call(&mut self, request: Request) -> Result<Response, String> {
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

    pub fn ok(&mut self, request: Request) -> Result<(), String> {
        match self.call(request)? {
            Response::Ok => Ok(()),
            other => Err(format!("expected Ok, got {other:?}")),
        }
    }

    pub fn profile(&mut self, request: Request) -> Result<Profile, String> {
        match self.call(request)? {
            Response::Profile(p) => Ok(p),
            other => Err(format!("expected a profile, got {other:?}")),
        }
    }

    pub fn active(&mut self) -> Result<ProfileId, String> {
        match self.call(Request::ListProfiles)? {
            Response::Profiles(list) => Ok(list.active.id),
            other => Err(format!("expected profiles, got {other:?}")),
        }
    }

    pub fn settings(&mut self) -> Result<Settings, String> {
        match self.call(Request::GetSettings)? {
            Response::Settings(s) => Ok(s),
            other => Err(format!("expected settings, got {other:?}")),
        }
    }

    pub fn layout(&mut self, device: &DeviceId) -> Result<Layout, String> {
        match self.call(Request::GetLayout {
            device: device.clone(),
            layout_id: None,
        })? {
            Response::Layout(l) => Ok(l),
            other => Err(format!("expected a layout, got {other:?}")),
        }
    }

    /// The frame the daemon last sent to `device` (after brightness).
    pub fn frame(&mut self, device: &DeviceId) -> Result<Frame, String> {
        match self.call(Request::GetFrame {
            device: device.clone(),
        })? {
            Response::Frame(frame) => Ok(frame),
            other => Err(format!("expected a frame, got {other:?}")),
        }
    }

    pub fn check(&mut self, name: &str, result: Result<String, String>) {
        match result {
            Ok(detail) => println!("PASS {name}: {detail}"),
            Err(e) => {
                self.failures += 1;
                println!("FAIL {name}: {e}");
            }
        }
    }

    /// Creates a saved profile named `smoke <name>` with `layers` and `fps` (`None`: the settings' cap).
    pub fn saved_profile(
        &mut self,
        name: &str,
        layers: Vec<Layer>,
        fps: Option<u8>,
    ) -> Result<Profile, String> {
        let id = ProfileId::new("new").map_err(|e| e.to_string())?;
        let mut profile = Profile::new(id, format!("{PREFIX}{name}"));
        profile.layers = layers;
        profile.fps = fps;
        let json = ProfileFile::from_profile(&profile)
            .to_json()
            .map_err(|e| e.to_string())?;
        self.profile(Request::ImportProfile { json })
    }

    pub fn activate(&mut self, profile: &Profile) -> Result<(), String> {
        self.ok(Request::SetActiveProfile {
            id: profile.id.clone(),
        })
    }

    /// Ends the run: exit code 1 when a check failed.
    pub fn finish(self) -> ! {
        if self.failures > 0 {
            println!("{} check(s) failed", self.failures);
            std::process::exit(1);
        }
        println!("all checks passed");
        std::process::exit(0);
    }
}
