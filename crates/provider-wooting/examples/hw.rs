//! Hardware check for a plugged-in Wooting: `cargo run -p provider-wooting --example hw`.
//! Lists boards, writes solid red and a per-key gradient, times full-board writes, tests `rescan`,
//! then restores the board's own lighting. The DLL comes from `LED_SETTER_WOOTING_DLL` or the
//! per-user providers dir. Changes the board's LEDs only; sends no input.
//!
//! Space bar probe: `cargo run -p provider-wooting --example hw -- space [all|each] [SECONDS]`
//! lights matrix cells (5, 3)..(5, 9) in distinct colors (`all` at once, held SECONDS, default 10;
//! `each` one after the other, SECONDS per cell, default 3), prints the cell-to-color legend, then
//! resets the board. Use it to see which LEDs sit under the space bar.
//! `-- space-real` writes the board's resolved layout with only `Space` white and prints the cells it owns.

use std::{
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};

use led_core::{Frame, KeyDef, KeyId, Layout, LayoutVariant, Provider, color::Rgb};

const TIMED_WRITES: u32 = 300;

/// Matrix row and columns the probe lights, with the color name printed in the legend.
const PROBE_ROW: u8 = 5;
const PROBE_CELLS: [(u8, &str, Rgb); 7] = [
    (3, "red", Rgb::new(255, 0, 0)),
    (4, "orange", Rgb::new(255, 100, 0)),
    (5, "yellow", Rgb::new(255, 255, 0)),
    (6, "green", Rgb::new(0, 255, 0)),
    (7, "cyan", Rgb::new(0, 255, 255)),
    (8, "blue", Rgb::new(0, 0, 255)),
    (9, "magenta", Rgb::new(255, 0, 255)),
];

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
    let path = provider_wooting::default_dll_path().ok_or("no DLL path")?;
    println!("DLL: {}", path.display());
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Parse before loading the SDK, so a typo never touches the board.
    if args.first().map(String::as_str) == Some("space-real") {
        let mut provider = provider_wooting::factory().load(&path)?;
        let result = space_real(provider.as_mut());
        provider.release();
        println!("release: boards back on their own lighting");
        return result;
    }
    let probe = match args.first().map(String::as_str) {
        None => None,
        Some("space") => Some(parse_probe_args(&args[1..])?),
        Some(other) => {
            return Err(format!("unknown mode {other:?}; use: space [all|each] [SECONDS]").into());
        }
    };
    let mut provider = provider_wooting::factory().load(&path)?;
    let result = match probe {
        None => exercise(provider.as_mut()),
        Some((each, secs)) => space_probe(provider.as_mut(), each, secs),
    };
    provider.release();
    println!("release: boards back on their own lighting");
    result
}

/// `[all|each] [SECONDS]` to `(each, seconds)`.
fn parse_probe_args(args: &[String]) -> Result<(bool, u64), String> {
    let (each, rest) = match args.first().map(String::as_str) {
        Some("each") => (true, &args[1..]),
        Some("all") => (false, &args[1..]),
        _ => (false, args),
    };
    let secs = match rest {
        [] => {
            if each {
                3
            } else {
                10
            }
        }
        [s] => s.parse().map_err(|_| format!("bad SECONDS {s:?}"))?,
        _ => return Err("use: space [all|each] [SECONDS]".into()),
    };
    if !(1..=600).contains(&secs) {
        return Err("SECONDS must be 1..600".into());
    }
    Ok((each, secs))
}

/// Lights the cells in `PROBE_CELLS` of row `PROBE_ROW` and holds them; the caller resets the board.
fn space_probe(
    provider: &mut dyn Provider,
    each: bool,
    secs: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let devices = provider.devices()?;
    let info = devices.first().ok_or("no Wooting board found")?;
    println!("board: {} (layout {})", info.name, info.layout);
    println!("legend, matrix row {PROBE_ROW}:");
    for (col, name, _) in PROBE_CELLS {
        println!("  cell [{PROBE_ROW}, {col}] = {name}");
    }
    // One probe key per cell; cells outside this board's matrix are skipped by the provider.
    let layout = Layout {
        id: "probe".into(),
        name: "Space bar probe".into(),
        model: "probe".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys: PROBE_CELLS
            .iter()
            .enumerate()
            .map(|(i, &(col, name, _))| KeyDef {
                id: KeyId::Grid(i as u16),
                label: name.into(),
                rect: [i as f32, 0.0, 1.0, 1.0],
                matrix: (PROBE_ROW, col),
                extra_leds: Vec::new(),
            })
            .collect(),
        size: [PROBE_CELLS.len() as f32, 1.0],
    };
    let color_of = |lit: Option<usize>, i: usize| {
        if lit.is_none_or(|l| l == i) {
            PROBE_CELLS[i].2
        } else {
            Rgb::BLACK
        }
    };
    let steps: Vec<Option<usize>> = if each {
        (0..PROBE_CELLS.len()).map(Some).collect()
    } else {
        vec![None]
    };
    for lit in steps {
        let mut frame = Frame::for_layout(&layout, Rgb::BLACK);
        for (i, slot) in frame.as_mut_slice().iter_mut().enumerate() {
            *slot = color_of(lit, i);
        }
        provider.write_frame(&info.id, &layout, &frame)?;
        match lit {
            Some(i) => println!(
                "lit: cell [{PROBE_ROW}, {}] = {}",
                PROBE_CELLS[i].0, PROBE_CELLS[i].1
            ),
            None => println!("lit: all seven cells"),
        }
        sleep(Duration::from_secs(secs));
    }
    Ok(())
}

/// `space-real`: the board's own resolved layout with only `Space` white; prints the cells `Space` owns and holds
/// the frame for 3 s.
fn space_real(provider: &mut dyn Provider) -> Result<(), Box<dyn std::error::Error>> {
    let devices = provider.devices()?;
    let info = devices.first().ok_or("no Wooting board found")?;
    let layout = provider
        .layout(&info.layout)
        .ok_or_else(|| format!("no layout {}", info.layout))?;
    let space = layout.key(KeyId::Space).ok_or("layout has no Space")?;
    println!(
        "board {} layout {}: Space owns cells {:?}",
        info.name,
        layout.id,
        space.cells().collect::<Vec<_>>()
    );
    let mut frame = Frame::for_layout(&layout, Rgb::BLACK);
    for (key, slot) in layout.keys.iter().zip(frame.as_mut_slice()) {
        if key.id == KeyId::Space {
            *slot = Rgb::WHITE;
        }
    }
    provider.write_frame(&info.id, &layout, &frame)?;
    println!("wrote a frame with only Space white");
    sleep(Duration::from_secs(3));
    Ok(())
}

fn exercise(provider: &mut dyn Provider) -> Result<(), Box<dyn std::error::Error>> {
    let devices = provider.devices()?;
    println!("{} device(s)", devices.len());
    for d in &devices {
        println!("{d:#?}");
        println!("layout choices: {:#?}", provider.layout_choices(&d.id));
    }
    let Some(info) = devices.first() else {
        return Err("no Wooting board found".into());
    };
    let layout = provider
        .layout(&info.layout)
        .ok_or_else(|| format!("no layout {}", info.layout))?;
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
    let path = provider_wooting::default_dll_path().ok_or("no DLL path")?;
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
