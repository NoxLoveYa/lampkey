//! Tries a brand on the keyboard that is plugged in: `cargo run -p brands --example hw -- <provider id>`.
//!
//! Lists the boards, asks before it lights anything, lights each slowly (red, green, blue, then one key at a time by
//! its name, so that a key in the wrong place shows) and gives it its own light back. Quit Lampkey first: two programs
//! writing to one keyboard disturb each other. Let it finish: Ctrl+C leaves the light as it is.
//!
//! A brand with a vendor library needs that library named the way its `library_override` reads it.

use std::{
    error::Error,
    io::{self, Write},
    process::ExitCode,
    thread::sleep,
    time::Duration,
};

use led_core::{DeviceInfo, Frame, Layout, Provider, Rgb};

/// How long a colour stays, and one key.
const COLOR: Duration = Duration::from_secs(2);
const KEY: Duration = Duration::from_millis(400);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("FAILED: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    static LOG: StdoutLog = StdoutLog;
    log::set_logger(&LOG).map_err(|e| e.to_string())?;
    log::set_max_level(log::LevelFilter::Debug);

    let id = std::env::args().nth(1).unwrap_or_default();
    let factory = brands::BRANDS
        .iter()
        .map(|b| b.factory)
        .find(|f| f.id() == id);
    let Some(factory) = factory else {
        let known: Vec<_> = brands::BRANDS.iter().map(|b| b.factory.id()).collect();
        return Err(format!("name a provider: {}", known.join(", ")).into());
    };
    let library = factory.library_override();
    // Dropped at any way out of here, which gives the boards their own light back.
    let mut provider = factory.load(library.as_ref(), platform::hid::bus())?;

    let boards = provider.devices()?;
    for d in &boards {
        println!(
            "{}: {} ({:04x}:{:04x}), layout {} ({:?})",
            d.id, d.name, d.usb.0, d.usb.1, d.layout, d.layout_status
        );
    }
    for r in provider.refused() {
        println!(
            "{}: {} ({:04x}:{:04x}) is left alone: {}",
            r.id, r.name, r.usb.0, r.usb.1, r.why
        );
    }
    if boards.is_empty() {
        println!("no keyboard to light");
        return Ok(());
    }

    print!(
        "Light {} keyboard(s)? Each gets its own light back afterwards. [y/N] ",
        boards.len()
    );
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if !answer.trim().eq_ignore_ascii_case("y") {
        println!("nothing was lit");
        return Ok(());
    }
    for board in &boards {
        show(provider.as_mut(), board)?;
    }
    provider.release();
    Ok(())
}

fn show(provider: &mut dyn Provider, board: &DeviceInfo) -> Result<(), Box<dyn Error>> {
    let layout = match brands::layout(&board.layout) {
        Some(layout) => layout,
        None => {
            let (rows, cols) = provider
                .matrix(&board.id)
                .ok_or_else(|| format!("no layout {}", board.layout))?;
            println!("no layout file {}: a plain grid", board.layout);
            Layout::generic_grid(rows, cols)
        }
    };
    println!("{}: {} keys", board.id, layout.keys.len());
    for (name, color) in [
        ("red", Rgb::new(255, 0, 0)),
        ("green", Rgb::new(0, 255, 0)),
        ("blue", Rgb::new(0, 0, 255)),
    ] {
        println!("all {name}");
        let frame = Frame::for_layout(&layout, color);
        provider.write_frame(&board.id, &layout, &frame)?;
        sleep(COLOR);
    }
    for key in &layout.keys {
        println!("white: {} ({:?})", key.label, key.matrix);
        let mut frame = Frame::for_layout(&layout, Rgb::BLACK);
        frame.set(&layout, key.id, Rgb::WHITE);
        provider.write_frame(&board.id, &layout, &frame)?;
        sleep(KEY);
    }
    provider.restore(&board.id)?;
    println!("{}: its own light should be back", board.id);
    Ok(())
}

struct StdoutLog;

impl log::Log for StdoutLog {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        println!("[{}] {}", record.level(), record.args());
    }
    fn flush(&self) {}
}
