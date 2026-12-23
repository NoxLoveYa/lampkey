//! Steps 3, 4 and 6: first light, speed, and the end.

use std::{
    io,
    thread::sleep,
    time::{Duration, Instant},
};

use led_core::Rgb;
use provider_redragon::{hid::Keyboard, report::SLOTS};

use crate::{console, log::Log};

/// The slot order is unknown; the sibling boards count down each column of six.
const ROWS: usize = 6;
const FRAME_TIME: Duration = Duration::from_micros(16_667);

fn yes_or_no(answer: bool) -> &'static str {
    if answer { "y" } else { "n" }
}

/// `false` when the tester did not see the colours.
pub fn first(keyboard: &Keyboard, log: &mut Log) -> io::Result<bool> {
    println!(
        "\nStep 3 of 6: first light.\n\
         All keys will glow dim red, then green, then blue, about 2 seconds each. Watch the keyboard.\n\
         Press Enter to start."
    );
    console::line();
    for (name, colour) in [
        ("Red", Rgb::new(60, 0, 0)),
        ("Green", Rgb::new(0, 60, 0)),
        ("Blue", Rgb::new(0, 0, 60)),
    ] {
        println!("  {name}");
        keyboard.send(&[colour; SLOTS])?;
        sleep(Duration::from_secs(2));
    }
    let seen =
        console::yes_no("Did you see the keys turn red, then green, then blue?").unwrap_or(false);
    log.line(format!("first_light_seen={}", yes_or_no(seen)));
    Ok(seen)
}

pub fn speed(keyboard: &Keyboard, log: &mut Log) -> io::Result<()> {
    println!(
        "\nStep 4 of 6: speed.\n\
         A blue wave will run over the keys for 5 seconds. Watch whether it moves smoothly.\n\
         Press Enter to start."
    );
    console::line();
    let start = Instant::now();
    let mut next = start;
    let (mut frames, mut total, mut worst) = (0u32, Duration::ZERO, Duration::ZERO);
    while start.elapsed() < Duration::from_secs(5) {
        let seconds = start.elapsed().as_secs_f32();
        let colours = std::array::from_fn(|slot| wave((slot / ROWS) as f32, seconds));
        let before = Instant::now();
        keyboard.send(&colours)?;
        let took = before.elapsed();
        frames += 1;
        total += took;
        worst = worst.max(took);
        next += FRAME_TIME;
        match next.checked_duration_since(Instant::now()) {
            Some(wait) => sleep(wait),
            // Too slow for 60 a second: no burst to catch up.
            None => next = Instant::now(),
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    let fps = f64::from(frames) / seconds;
    let average = total.as_secs_f64() * 1000.0 / f64::from(frames.max(1));
    let worst = worst.as_secs_f64() * 1000.0;
    println!(
        "Sent {frames} pictures: {fps:.0} a second, {average:.1} ms each on average, {worst:.1} ms at worst."
    );
    log.line(format!(
        "speed frames={frames} seconds={seconds:.2} fps={fps:.1} average_ms={average:.2} worst_ms={worst:.2}"
    ));
    let smooth = console::yes_no("Did the wave move smoothly?");
    log.line(format!(
        "wave_smooth={}",
        smooth.map_or("unanswered", yes_or_no)
    ));
    Ok(())
}

pub fn finish(keyboard: &Keyboard, log: &mut Log) -> io::Result<()> {
    println!(
        "\nStep 6 of 6: the end.\n\
         The keys go dark, then show a short rainbow."
    );
    keyboard.send(&[Rgb::BLACK; SLOTS])?;
    sleep(Duration::from_secs(1));
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let turn = start.elapsed().as_secs_f32() / 2.0;
        keyboard.send(&std::array::from_fn(|slot| {
            hue((slot / ROWS) as f32 / 16.0 + turn)
        }))?;
        sleep(FRAME_TIME);
    }
    println!(
        "\nNow unplug the keyboard's cable and plug it back in. That brings back its own lighting."
    );
    let back = console::yes_no("Did the keyboard's own lighting come back?");
    log.line(format!(
        "lighting_back={}",
        back.map_or("unanswered", yes_or_no)
    ));
    Ok(())
}

/// A crest every eight columns, moving eight columns a second.
fn wave(column: f32, seconds: f32) -> Rgb {
    let crest = ((column / 8.0 - seconds) * std::f32::consts::TAU)
        .cos()
        .max(0.0);
    let level = (crest * crest * 150.0) as u8;
    Rgb::new(0, level / 3, level)
}

/// The colour wheel, `turn` in whole turns from red.
fn hue(turn: f32) -> Rgb {
    let channel = |offset: f32| {
        let level = (((turn + offset).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        (level * 150.0) as u8
    };
    Rgb::new(channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0))
}
