//! Hardware check of the key source: subscribes to the preview stream of a running daemon and prints the keys that
//! are down whenever they change, for 10 seconds (or the number of seconds given). Press keys while it runs.
//!
//! The daemon gives keys to Lampkey's own window only, so it has to be built to admit this tool. That build is never
//! shipped: build again without the feature before `scripts\installer.ps1` packages `target\release`.
//!
//! ```text
//! cargo build -p lampkey --release --features smoke-clients
//! LAMPKEY_INSTANCE=<label> target\release\lampkey.exe --tray
//! LAMPKEY_INSTANCE=<label> cargo run -p daemon --example key_smoke --release [-- <seconds>]
//! ```
//!
//! Exit code 0 when at least one key was seen down. The daemon reads keys only while someone watches the preview
//! (or the profile needs them), so this also shows the registration working.

use std::time::{Duration, Instant};

use led_core::{
    KeyId,
    device::{Event, Topic},
    ipc::{Request, Response, handshake, read_frame, write_frame},
};
use platform::ipc;

fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let mut pipe = match ipc::connect() {
        Ok(pipe) => pipe,
        Err(e) => {
            eprintln!(
                "cannot reach the daemon (is it running with the same LAMPKEY_INSTANCE?): {e}"
            );
            std::process::exit(2);
        }
    };
    if let Err(e) = handshake(&mut pipe, led_core::APP_VERSION) {
        eprintln!("hello failed: {e}");
        std::process::exit(2);
    }
    write_frame(&mut pipe, &Request::Subscribe(Topic::Preview)).expect("subscribe");

    // The read blocks until the daemon pushes something; a watchdog thread ends the process at the deadline.
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let seen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    std::thread::spawn({
        let seen = seen.clone();
        move || {
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            let ok = seen.load(std::sync::atomic::Ordering::SeqCst);
            println!(
                "{}",
                if ok {
                    "a key was seen"
                } else {
                    "no key was seen"
                }
            );
            std::process::exit(i32::from(!ok));
        }
    });
    println!("watching keys for {seconds} s...");
    let mut last: Vec<KeyId> = Vec::new();
    while let Ok(message) = read_frame::<_, Response>(&mut pipe) {
        if let Response::Event(Event::Preview { keys_down, .. }) = message
            && keys_down != last
        {
            println!("down: {keys_down:?}");
            if !keys_down.is_empty() {
                seen.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            last = keys_down;
        }
    }
}
