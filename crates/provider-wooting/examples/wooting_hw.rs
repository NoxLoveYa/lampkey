//! Hardware check for a plugged-in Wooting: `cargo run -p provider-wooting --example wooting_hw`.
//! Lists boards, writes solid red and a per-key gradient, times full-board writes, tests `rescan`,
//! then restores the board's own lighting. The DLL comes from `LAMPKEY_WOOTING_DLL` or the
//! per-user providers dir. Changes the board's LEDs only; sends no input.
//!
//! `-- space-order` writes the layout's `Space.n` (1 red, 2 orange, 3 yellow, 4 green, 5 blue) and everything else
//! black, and holds it for 5 s: the colours must show from left to right in that order. A 60HE has no `Space.3`.

use std::{
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};

use led_core::{Frame, KeyId, Layout, Provider, color::Rgb, provider::LibraryRef};

const TIMED_WRITES: u32 = 300;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("FAILED: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    static LOG: StdoutLog = StdoutLog;
    log::set_logger(&LOG).map_err(|e| e.to_string())?;
    log::set_max_level(log::LevelFilter::Debug);
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Parse before loading the SDK, so a typo never touches the board.
    let space_order_mode = match args.first().map(String::as_str) {
        None => false,
        Some("space-order") => true,
        Some(other) => return Err(format!("unknown mode {other:?}; use: space-order").into()),
    };
    let library = installed_library()?;
    println!("DLL: {}", library.path.display());
    let hid = platform::hid::bus();
    let mut provider = provider_wooting::factory().load(Some(&library), hid)?;
    if space_order_mode {
        let result = space_order(provider.as_mut());
        provider.release();
        println!("release: boards back on their own lighting");
        return result;
    }
    let result = exercise(provider.as_mut());
    provider.release();
    println!("release: boards back on their own lighting");
    result
}

/// `space-order`: each `Space.n` of the layout in its own colour and the rest black, held for 5 s; prints the cell
/// of each, then what the bar must show.
fn space_order(provider: &mut dyn Provider) -> Result<(), Box<dyn std::error::Error>> {
    const COLORS: [(&str, Rgb); 5] = [
        ("red", Rgb::new(255, 0, 0)),
        ("orange", Rgb::new(255, 128, 0)),
        ("yellow", Rgb::new(255, 255, 0)),
        ("green", Rgb::new(0, 255, 0)),
        ("blue", Rgb::new(0, 0, 255)),
    ];
    let devices = provider.devices()?;
    let info = devices.first().ok_or("no Wooting board found")?;
    let layout =
        brands::layout(&info.layout).ok_or_else(|| format!("no layout {}", info.layout))?;
    let lights: Vec<KeyId> = layout.space_lights().collect();
    if lights.is_empty() {
        return Err(format!(
            "layout {} has no space bar slots (only 60% and 80% boards do)",
            layout.id
        )
        .into());
    }
    let mut frame = Frame::for_layout(&layout, Rgb::BLACK);
    let mut shown = Vec::new();
    for key in lights {
        let KeyId::SpaceLed(n) = key else {
            continue;
        };
        let (name, color) = COLORS[usize::from(n - 1)];
        shown.push(name);
        let cell = layout
            .key(key)
            .ok_or_else(|| format!("layout has no {key}"))?
            .matrix;
        println!(
            "board {} layout {}: {key} = {name}, cell {cell:?}",
            info.name, layout.id
        );
        frame.set(&layout, key, color);
    }
    provider.write_frame(&info.id, &layout, &frame)?;
    println!(
        "wrote the frame; under the space bar, left to right: {}; holding 5 s",
        shown.join(", ")
    );
    sleep(Duration::from_secs(5));
    Ok(())
}
/// `LAMPKEY_WOOTING_DLL`, else the SDK `installed.json` lists, as the daemon resolves it.
fn installed_library() -> Result<LibraryRef, Box<dyn std::error::Error>> {
    let factory = provider_wooting::factory();
    let paths = platform::paths::Paths::discover().ok_or("no home directory")?;
    factory
        .library_override()
        .or_else(|| catalog::Installs::new(paths.providers_dir()).resolve(factory.id()))
        .ok_or_else(|| "the Wooting SDK is not installed".into())
}

fn exercise(provider: &mut dyn Provider) -> Result<(), Box<dyn std::error::Error>> {
    let devices = provider.devices()?;
    println!("{} device(s)", devices.len());
    let brand = brands::BRANDS.iter().find(|b| b.id == "wooting");
    for d in &devices {
        println!("{d:#?}");
        let choices = brand.map(|b| b.layout_choices(&d.layout));
        println!("layout choices: {choices:#?}");
    }
    let Some(info) = devices.first() else {
        return Err("no Wooting board found".into());
    };
    let layout =
        brands::layout(&info.layout).ok_or_else(|| format!("no layout {}", info.layout))?;
    println!("layout {}: {} keys", layout.id, layout.keys.len());

    let red = Frame::for_layout(&layout, Rgb::new(255, 0, 0));
    provider.write_frame(&info.id, &layout, &red)?;
    println!("solid red");
    sleep(Duration::from_millis(1500));

    provider.write_frame(&info.id, &layout, &gradient(&layout, 0.0))?;
    println!("gradient");
    sleep(Duration::from_millis(1500));

    // Identical frame: must be skipped without touching USB.
    let t = Instant::now();
    provider.write_frame(&info.id, &layout, &gradient(&layout, 0.0))?;
    println!("repeat of last frame: {:?} (skipped)", t.elapsed());

    let mut times = Vec::with_capacity(TIMED_WRITES as usize);
    let start = Instant::now();
    for i in 0..TIMED_WRITES {
        let frame = gradient(&layout, i as f32 / 60.0);
        let t = Instant::now();
        provider.write_frame(&info.id, &layout, &frame)?;
        times.push(t.elapsed());
    }
    let total = start.elapsed();
    times.sort();
    println!(
        "{TIMED_WRITES} distinct full writes in {total:?}: {:.1} fps; per write min {:?} median {:?} p99 {:?} max {:?}",
        f64::from(TIMED_WRITES) / total.as_secs_f64(),
        times[0],
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times[times.len() - 1],
    );

    let t = Instant::now();
    provider.rescan()?;
    let again = provider.devices()?;
    println!(
        "rescan + devices: {:?}, {} device(s)",
        t.elapsed(),
        again.len()
    );
    let info = again.first().ok_or("board gone after rescan")?;
    provider.write_frame(&info.id, &layout, &gradient(&layout, 0.25))?;
    println!("write after rescan ok");
    sleep(Duration::from_millis(1000));

    // Stand-in for an unplug: close every SDK handle behind the provider's back. The SDK ends up in
    // the state a failed write leaves it in (no handles, no devices).
    sdk_close_behind_the_provider()?;
    let t = Instant::now();
    let err = provider
        .write_frame(&info.id, &layout, &gradient(&layout, 0.5))
        .expect_err("write with closed handles must fail");
    println!("write after close: {err:?} in {:?}", t.elapsed());
    println!("devices while disconnected: {}", provider.devices()?.len());
    let t = Instant::now();
    provider.rescan()?;
    let back = provider.devices()?;
    println!(
        "recovery rescan + devices: {:?}, {} device(s)",
        t.elapsed(),
        back.len()
    );
    let info = back.first().ok_or("board gone after recovery")?;
    provider.write_frame(&info.id, &layout, &gradient(&layout, 0.75))?;
    println!("write after recovery ok");
    sleep(Duration::from_millis(1000));
    Ok(())
}

fn sdk_close_behind_the_provider() -> Result<(), Box<dyn std::error::Error>> {
    let path = installed_library()?.path;
    // Safety: the same DLL the provider loaded (Windows refcounts the module); the hash was verified.
    unsafe {
        let lib = libloading::Library::new(&path)?;
        let close: libloading::Symbol<unsafe extern "C" fn() -> bool> =
            lib.get(b"wooting_rgb_close")?;
        println!("wooting_rgb_close -> {}", close());
    }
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

/// Hue by key x position, shifted by `phase` (turns).
fn gradient(layout: &Layout, phase: f32) -> Frame {
    let mut frame = Frame::for_layout(layout, Rgb::BLACK);
    for (slot, key) in frame.as_mut_slice().iter_mut().zip(&layout.keys) {
        let h = (key.rect[0] / layout.size[0] + phase).rem_euclid(1.0);
        *slot = hue(h);
    }
    frame
}

fn hue(h: f32) -> Rgb {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        (255.0 * (1.0 - k.min(4.0 - k).clamp(0.0, 1.0))) as u8
    };
    Rgb::new(f(5.0), f(3.0), f(1.0))
}
