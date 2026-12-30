//! What one tick of the animation costs on the screens that move (section 8 of the design), from the timer and the
//! daemon's frame to the changed pixels. Timing only, so it runs when asked, alone and in release:
//!
//! `cargo test -p gui --release --test ui bench -- --ignored --nocapture`
//!
//! The sizes are logical ones, as in `tests/draw_shots.rs`: x1.5 has half as many pixels again in each direction.

use std::time::{Duration, Instant};

use gui::{CoverGroup, PickerUi, PresetsUi, Screen, client::Incoming};
use led_core::{
    DeviceId, Frame, Layer, Layout,
    device::{Event, Topic},
    ipc::Request,
};
use slint::{
    ComponentHandle as _, LogicalPosition, Model as _,
    platform::{WindowEvent, software_renderer::PremultipliedRgbaColor},
};

use crate::presets::online::Online;
use crate::support::{
    HEIGHT, WIDTH, advance,
    daemon::{Ctx, devices},
    go, redraw_into, render, resize, set_scale, settle,
};

const TICK_MS: u64 = 33;
const WARM_UP: usize = 10;
const TICKS: usize = 300;

#[test]
#[ignore = "timing: run it in release, see the head of the file"]
fn ticks() {
    for (size, scale) in [((WIDTH, HEIGHT), 1.0), ((1920, 1080), 1.5)] {
        // Of the picker every page that moves, as (tab, chip): it opens on the one of the chosen layer, here the still
        // one of Painted. The Presets tab is timed on its largest page.
        for (name, screen, page) in [
            ("Lighting", Screen::Lighting, None),
            ("Customise", Screen::Customise, None),
            ("Layers", Screen::Layers, None),
            ("Picker, base", Screen::Picker, Some((0, 0))),
            ("Picker, animated", Screen::Picker, Some((0, 1))),
            ("Picker, reactive", Screen::Picker, Some((0, 2))),
            ("Picker, presets", Screen::Picker, Some((1, 2))),
            ("Presets", Screen::Presets, None),
        ] {
            report(
                &format!("{}x{} x{scale} {name}", size.0, size.1),
                (screen, page),
                size,
                scale,
            );
        }
    }
}

/// The colours the daemon sends at every tick, as its effects make them.
fn frames(layout: &Layout, layers: &[Layer]) -> Vec<Frame> {
    let grid = effects::KeyGrid::from_layout(layout);
    let mut compositor = effects::Compositor::new(layers);
    let step = Duration::from_millis(TICK_MS);
    (0..WARM_UP + TICKS)
        .map(|i| {
            let context = grid.ctx(step * i as u32, step, &[]);
            let mut frame = Frame::for_layout(layout, led_core::Rgb::BLACK);
            let rendered = compositor.render(&context);
            for (slot, color) in frame.as_mut_slice().iter_mut().zip(rendered.0.iter()) {
                *slot = *color;
            }
            frame
        })
        .collect()
}

fn report(
    name: &str,
    (screen, page): (Screen, Option<(i32, i32)>),
    (width, height): (u32, u32),
    scale: f32,
) {
    let c = Ctx::new();
    let layout = provider_wooting::models::load_layout("wooting/60he-plus-ansi").unwrap();
    {
        let mut fake = c.fake.borrow_mut();
        fake.layout = layout.clone();
        fake.devices = devices();
    }
    resize(width, height);
    set_scale(scale);
    let mut log = c.pump();
    go(&c.window, screen);
    if let Some((tab, chip)) = page {
        c.window.global::<PickerUi>().invoke_pick_tab(tab);
        c.window.global::<PickerUi>().invoke_pick_chip(chip);
    }
    log.extend(c.pump());
    // The daemon sends frames only while they are wanted.
    let live = log
        .iter()
        .rev()
        .find_map(|request| match request {
            Request::Subscribe(Topic::Preview) => Some(true),
            Request::Unsubscribe(Topic::Preview) => Some(false),
            _ => None,
        })
        .unwrap_or(false);
    let frames = frames(&layout, &c.fake.borrow().current().layers);

    settle();
    let first = render();
    let black = PremultipliedRgbaColor {
        red: 0,
        green: 0,
        blue: 0,
        alpha: 255,
    };
    let mut buffer = vec![black; (first.width() * first.height()) as usize];
    redraw_into(&mut buffer);
    let (mut ms, mut drawn) = (Vec::with_capacity(TICKS), 0);
    for (i, frame) in frames.into_iter().enumerate() {
        advance(TICK_MS);
        let begun = Instant::now();
        // The budget of the covers is spent in real time.
        c.host.tick_began.set(Some(begun));
        if live {
            c.app.handle(Incoming::Event(Event::Preview {
                device: DeviceId("d1".into()),
                frame,
                keys_down: Vec::new(),
            }));
        }
        slint::platform::update_timers_and_animations();
        let drew = redraw_into(&mut buffer);
        if i >= WARM_UP {
            ms.push(begun.elapsed().as_secs_f64() * 1000.0);
            drawn += usize::from(drew);
        }
    }
    assert!(drawn > TICKS / 4, "{name} did not move: {drawn} of {TICKS}");

    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    eprintln!(
        "BENCH {name:<34} median {:6.2} ms  p95 {:6.2} ms  max {:6.2} ms  drawn {drawn}/{TICKS}{}",
        at(0.5),
        at(0.95),
        at(1.0),
        if live { "  (live frames)" } else { "" }
    );
}

/// The wall with 1000 shared presets over the built-in ones: what a frame costs while the wheel turns from the top to
/// the bottom, a notch every frame, and the memory of the process.
#[test]
#[ignore = "timing: run it in release, see the head of the file"]
fn wall_of_a_thousand() {
    for (size, scale) in [((WIDTH, HEIGHT), 1.0), ((1920, 1080), 1.5)] {
        let on = Online::start();
        let ui = on.c.window.global::<PresetsUi>();
        resize(size.0, size.1);
        set_scale(scale);
        settle();
        let before = private_mb();
        on.list_a_thousand();
        settle();
        let listed = private_mb();
        assert!(ui.get_total() > 1200);

        let first = render();
        let black = PremultipliedRgbaColor {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 255,
        };
        let mut buffer = vec![black; (first.width() * first.height()) as usize];
        redraw_into(&mut buffer);
        let window = on.c.window.window();
        let mut frame = |scrolled: f32| {
            advance(16);
            let begun = Instant::now();
            on.c.host.tick_began.set(Some(begun));
            if scrolled != 0.0 {
                window.dispatch_event(WindowEvent::PointerScrolled {
                    position: LogicalPosition::new(500.0, 500.0),
                    delta_x: 0.0,
                    delta_y: scrolled,
                });
            }
            slint::platform::update_timers_and_animations();
            redraw_into(&mut buffer);
            begun.elapsed().as_secs_f64() * 1000.0
        };
        let name = format!("{}x{} x{scale}", size.0, size.1);
        let say = |what: &str, mut ms: Vec<f64>| {
            ms.sort_by(f64::total_cmp);
            let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
            eprintln!(
                "BENCH {name} {what:<22} median {:6.2} ms  p95 {:6.2} ms  p99 {:6.2} ms  max {:6.2} ms  ({} frames)",
                at(0.5),
                at(0.95),
                at(0.99),
                at(1.0),
                ms.len()
            );
        };
        let mut down = Vec::new();
        let mut place = 1.0;
        while ui.get_place() != place {
            place = ui.get_place();
            down.push(frame(-60.0));
        }
        say("scrolled down", down);
        // The scroll bar: far away at every frame.
        let jumps = (0..200).map(|i| {
            ui.set_place(place * ((i * 37 % 100) as f32 / 100.0));
            frame(0.0)
        });
        say("jumped by the bar", jumps.collect());
        ui.set_place(0.0);
        say("at rest", (0..300).map(|_| frame(0.0)).collect());
        let (_, pictures) = on.c.app.covers_held(CoverGroup::Presets);
        eprintln!(
            "BENCH {name} memory {before:.1} MB, with the list {listed:.1} MB, after scrolling {:.1} MB; {pictures} pictures, {} cards",
            private_mb(),
            ui.get_cards().row_count(),
        );
    }
}

/// The private bytes of this process, as Windows tells them.
fn private_mb() -> f64 {
    let ask = format!(
        "(Get-Process -Id {}).PrivateMemorySize64",
        std::process::id()
    );
    let told = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &ask])
        .output()
        .expect("powershell");
    let told = String::from_utf8_lossy(&told.stdout);
    told.trim().parse::<f64>().expect("a number") / 1e6
}
