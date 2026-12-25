//! Hardware smoke check of a running daemon through its real pipe: no window, no input.
//!
//! Start the daemon first (`LAMPKEY_INSTANCE=<label> lampkey.exe --tray`, `LAMPKEY_LOG=debug` to see the
//! provider write times), then run this with the same `LAMPKEY_INSTANCE`.
//!
//! It reads frames, which the daemon gives to Lampkey's own window only, so build the daemon with
//! `cargo build -p lampkey --release --features smoke-clients`. That build is never shipped: build again without the
//! feature before `scripts\installer.ps1` packages `target\release`.
//!
//! ```text
//! cargo run -p daemon --example ipc_smoke --release            # a board is plugged in
//! cargo run -p daemon --example ipc_smoke --release -- no-sdk  # daemon started with a missing vendor DLL
//! ```
//!
//! It changes the board's LEDs and `devices.json` (the layout override it sets is cleared again). Exit code 0
//! when every check passes.

use std::{
    collections::BTreeMap,
    fs,
    time::{Duration, Instant},
};

use led_core::{
    DeviceId, KeyId, Layout, Rgb,
    device::{DeviceEntry, DeviceStatus, LayoutCheckState, Topic},
    ipc::{PROTOCOL, Request, Response, handshake, read_frame, write_frame},
};
use platform::{ipc, paths::Paths};

type Pipe = ipc::IpcStream;

struct Session {
    pipe: Pipe,
    failures: u32,
}

impl Session {
    /// One request, its reply (events that arrive first are skipped) and how long that took.
    fn call(&mut self, request: Request) -> Result<(Response, Duration), String> {
        let started = Instant::now();
        write_frame(&mut self.pipe, &request).map_err(|e| e.to_string())?;
        loop {
            let reply: Response = read_frame(&mut self.pipe).map_err(|e| e.to_string())?;
            if !reply.is_event() {
                return Ok((reply, started.elapsed()));
            }
        }
    }

    fn expect_ok(&mut self, request: Request) -> Result<Duration, String> {
        match self.call(request)? {
            (Response::Ok, took) => Ok(took),
            (other, _) => Err(format!("expected Ok, got {other:?}")),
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

    fn devices(&mut self) -> Result<Vec<DeviceEntry>, String> {
        match self.call(Request::ListDevices)? {
            (Response::Devices(list), _) => Ok(list),
            (other, _) => Err(format!("expected Devices, got {other:?}")),
        }
    }

    /// The first device, waiting up to 10 s for the provider to load and enumerate.
    fn first_device(
        &mut self,
        until: impl Fn(&DeviceEntry) -> bool,
    ) -> Result<DeviceEntry, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let list = self.devices()?;
            if let Some(dev) = list.into_iter().find(&until) {
                return Ok(dev);
            }
            if Instant::now() > deadline {
                return Err("no matching device within 10 s".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn layout(&mut self, device: &DeviceId) -> Result<Layout, String> {
        let request = Request::GetLayout {
            device: device.clone(),
            layout_id: None,
        };
        match self.call(request)? {
            (Response::Layout(layout), _) => Ok(layout),
            (other, _) => Err(format!("expected Layout, got {other:?}")),
        }
    }

    fn frame(&mut self, device: &DeviceId) -> Result<led_core::Frame, String> {
        match self.call(Request::GetFrame {
            device: device.clone(),
        })? {
            (Response::Frame(frame), _) => Ok(frame),
            (other, _) => Err(format!("expected Frame, got {other:?}")),
        }
    }

    fn check_state(&mut self, request: Request) -> Result<LayoutCheckState, String> {
        match self.call(request)? {
            (Response::LayoutCheck(state), _) => Ok(state),
            (other, _) => Err(format!("expected LayoutCheck, got {other:?}")),
        }
    }
}

fn ms(d: Duration) -> String {
    format!("{:.2} ms", d.as_secs_f64() * 1000.0)
}

fn main() {
    let missing_sdk = std::env::args().nth(1).as_deref() == Some("no-sdk");
    let pipe = match ipc::connect() {
        Ok(pipe) => pipe,
        Err(e) => {
            eprintln!(
                "cannot reach the daemon (is it running with the same LAMPKEY_INSTANCE?): {e}"
            );
            std::process::exit(2);
        }
    };
    let mut s = Session { pipe, failures: 0 };
    let hello = handshake(&mut s.pipe, led_core::APP_VERSION).map_err(|e| e.to_string());
    s.check(
        "hello",
        hello.and_then(|info| {
            if info.protocol == PROTOCOL {
                Ok(format!(
                    "protocol {}, app {}",
                    info.protocol, info.app_version
                ))
            } else {
                Err(format!("protocol {} != {PROTOCOL}", info.protocol))
            }
        }),
    );
    let subscribed = s.expect_ok(Request::Subscribe(Topic::Devices));
    s.check("subscribe", subscribed.map(ms));

    if missing_sdk {
        no_sdk(&mut s);
    } else if let Err(e) = board(&mut s) {
        s.failures += 1;
        println!("FAIL aborted: {e}");
    }
    println!(
        "{}",
        if s.failures == 0 {
            "ALL PASS"
        } else {
            "FAILURES"
        }
    );
    std::process::exit(i32::from(s.failures > 0));
}

fn no_sdk(s: &mut Session) {
    let device = s.first_device(|_| true);
    let Ok(device) = device else {
        s.check("device listed without SDK", device.map(|_| String::new()));
        return;
    };
    s.check(
        "status SdkMissing",
        if device.status == DeviceStatus::SdkMissing && device.layout.is_none() {
            Ok(format!("{} ({:?})", device.name, device.status))
        } else {
            Err(format!("{:?}", device.status))
        },
    );
    s.check(
        "sdk_offer from the catalog (what the consent dialog and the tray prompt show)",
        match &device.sdk_offer {
            Some(offer) => Ok(format!("{offer:?}")),
            None => Err("no sdk_offer on a SdkMissing board".into()),
        },
    );
    let reply = s.call(Request::SetStaticColor {
        device: device.id,
        color: Rgb::WHITE,
    });
    s.check(
        "writes refused with a clear error",
        match reply {
            Ok((Response::Error(message), _)) => Ok(message),
            other => Err(format!("{other:?}")),
        },
    );
}

fn board(s: &mut Session) -> Result<(), String> {
    let device = s.first_device(|d| d.status == DeviceStatus::Ready)?;
    let id = device.id.clone();
    let layout_info = device.layout.clone().ok_or("Ready device without layout")?;
    s.check(
        "ListDevices",
        Ok(format!(
            "{} {} usb {:04x}:{:04x} layout {} ({:?}, verified {}) caps {:?}",
            device.id,
            device.name,
            device.usb.0,
            device.usb.1,
            layout_info.id,
            layout_info.status,
            layout_info.verified,
            device.caps
        )),
    );
    let layout = s.layout(&id)?;

    // Untouched board: a layout check, cancelled, hands the board back to the vendor; painting still works after.
    let started = s.check_state(Request::StartLayoutCheck { device: id.clone() });
    s.check(
        "layout check starts on an untouched board",
        started.map(|state| format!("{state:?}")),
    );
    let cancelled = s.expect_ok(Request::CancelLayoutCheck { device: id.clone() });
    s.check("cancel hands the board back", cancelled.map(ms));

    let t = s.expect_ok(Request::SetStaticColor {
        device: id.clone(),
        color: Rgb::new(0, 0, 80),
    });
    let frame = s.frame(&id)?;
    s.check(
        "SetStaticColor blue after a cancelled check lights the board (look at it)",
        t.and_then(|t| {
            if frame.iter().all(|c| *c == Rgb::new(0, 0, 80)) && frame.len() == layout.keys.len() {
                Ok(format!("{} keys, request->reply {}", frame.len(), ms(t)))
            } else {
                Err("GetFrame differs".into())
            }
        }),
    );

    // Dark board, then six keys.
    s.expect_ok(Request::SetStaticColor {
        device: id.clone(),
        color: Rgb::BLACK,
    })?;
    let keys = [
        KeyId::Escape,
        KeyId::KeyW,
        KeyId::KeyA,
        KeyId::KeyS,
        KeyId::KeyD,
        KeyId::Space,
    ];
    let red = Rgb::new(255, 0, 0);
    let painted: BTreeMap<KeyId, Rgb> = keys.iter().map(|&k| (k, red)).collect();
    let t = s.expect_ok(Request::SetKeyColors {
        device: id.clone(),
        keys: painted,
    });
    let frame = s.frame(&id)?;
    let lit: Vec<usize> = (0..frame.len())
        .filter(|&i| frame[i] != Rgb::BLACK)
        .collect();
    // `Space` is one slot per light on a 60 / 80 % board.
    let mut want: Vec<usize> = keys.iter().flat_map(|&k| layout.slots(k)).collect();
    want.sort_unstable();
    let slots: usize = keys.iter().map(|&k| layout.slots(k).count()).sum();
    s.check(
        "SetKeyColors Esc W A S D Space",
        t.and_then(|t| {
            if lit == want && want.len() == slots && lit.iter().all(|&i| frame[i] == red) {
                Ok(format!("lit indices {lit:?}, request->reply {}", ms(t)))
            } else {
                Err(format!("lit {lit:?}, wanted {want:?}"))
            }
        }),
    );

    // Latency: alternating paints so every request changes the frame (an identical frame is not written).
    let mut times = Vec::new();
    for i in 0..40u8 {
        let color = Rgb::new(255 - i * 5, i * 5, 0);
        let keys = BTreeMap::from([(KeyId::KeyW, color), (KeyId::KeyS, color)]);
        times.push(s.expect_ok(Request::SetKeyColors {
            device: id.clone(),
            keys,
        })?);
    }
    times.sort();
    let median = times[times.len() / 2];
    let max = times[times.len() - 1];
    s.check(
        "paint latency (request->reply, 40 paints; the reply follows the board write)",
        if max <= Duration::from_millis(100) {
            Ok(format!(
                "min {} median {} max {}",
                ms(times[0]),
                ms(median),
                ms(max)
            ))
        } else {
            Err(format!("max {} > 100 ms (median {})", ms(max), ms(median)))
        },
    );

    // Layout check with simulated answers: the key shown decides ISO (pressed) or ANSI (not lit).
    let before = s.frame(&id)?;
    for (answer, expect) in [(true, "iso"), (false, "ansi")] {
        let state = s.check_state(Request::StartLayoutCheck { device: id.clone() })?;
        let LayoutCheckState::Step { key, step, of, .. } = state else {
            s.check("layout check start", Err(format!("{state:?}")));
            continue;
        };
        let state = s.check_state(Request::LayoutCheckAnswer {
            device: id.clone(),
            pressed: answer.then_some(key),
        })?;
        s.check(
            &format!("layout check (step {step}/{of}, key {key:?}, answer {answer}) -> {expect}"),
            match state {
                LayoutCheckState::Done { layout_id, .. } if layout_id.ends_with(expect) => {
                    Ok(layout_id)
                }
                other => Err(format!("{other:?}")),
            },
        );
        s.expect_ok(Request::CancelLayoutCheck { device: id.clone() })?;
    }
    let restored = s.frame(&id)? == before;
    s.check(
        "frame restored after the checks",
        if restored {
            Ok(String::new())
        } else {
            Err("frame changed".into())
        },
    );

    // Override: written to devices.json, then cleared.
    let file = Paths::discover().map(|p| p.devices_file());
    let read = || {
        file.as_ref()
            .and_then(|f| fs::read_to_string(f).ok())
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default()
    };
    let t = s.expect_ok(Request::SetLayoutOverride {
        device: id.clone(),
        layout_id: Some("wooting/60he-plus-iso".into()),
    });
    let saved = read();
    s.check(
        "SetLayoutOverride writes devices.json",
        t.and_then(|t| {
            if saved.contains("wooting/60he-plus-iso") {
                Ok(format!(
                    "{} in {}: {saved}",
                    ms(t),
                    file.as_deref()
                        .map_or(String::new(), |f| f.display().to_string())
                ))
            } else {
                Err(format!("file content: {saved:?}"))
            }
        }),
    );
    let after = s.devices()?;
    s.check(
        "device shows the override",
        match after
            .iter()
            .find(|d| d.id == id)
            .and_then(|d| d.layout.as_ref())
        {
            Some(l) if l.id == "wooting/60he-plus-iso" => Ok(format!("{:?}", l.status)),
            other => Err(format!("{other:?}")),
        },
    );
    s.expect_ok(Request::SetLayoutOverride {
        device: id.clone(),
        layout_id: None,
    })?;
    let cleared = read();
    s.check(
        "override cleared",
        if cleared.contains("60he-plus-iso") {
            Err(cleared)
        } else {
            Ok(cleared)
        },
    );

    // Leave a visible state for the owner to see, then the daemon's quit path resets it.
    s.expect_ok(Request::SetStaticColor {
        device: id,
        color: Rgb::new(0, 60, 0),
    })?;
    Ok(())
}
