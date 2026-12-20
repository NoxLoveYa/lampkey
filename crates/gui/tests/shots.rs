//! Off-screen run of the whole GUI: a Slint platform with the software renderer and no OS window, so nothing
//! is shown, focused or clicked on the desktop. Input goes in through `Window::dispatch_event`, the daemon is
//! a recording fake, and every screen is written to `crates/gui/target-shots/*.png` for a look.
//!
//! One `#[test]` only: a process can set the Slint platform once.

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use gui::{
    CheckPhase, MainWindow, Model, Screen, Tool,
    app::{App, Tag},
    client::Incoming,
    sample,
};
use led_core::{
    DeviceId, Frame, KeyId, LayoutStatus, LayoutVariant, Rgb,
    device::{DeviceEntry, DeviceLayout, DeviceStatus, LayoutCheckState},
    ipc::{Request, Response},
    provider::{Capabilities, LayoutChoice, Lighting},
};
use slint::{
    ComponentHandle, LogicalPosition, PhysicalSize, Rgb8Pixel, SharedPixelBuffer, SharedString,
    platform::{
        Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};

const WIDTH: u32 = 1100;
const HEIGHT: u32 = 700;

static CLOCK_MS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static ADAPTER: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct OffScreen;

impl Platform for OffScreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        ADAPTER.with(|a| *a.borrow_mut() = Some(adapter.clone()));
        Ok(adapter)
    }

    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(CLOCK_MS.load(Ordering::Relaxed))
    }
}

fn adapter() -> Rc<MinimalSoftwareWindow> {
    ADAPTER.with(|a| a.borrow().clone().expect("a window was created"))
}

/// Lets timers and animations (all well under a second) run to their end.
fn settle() {
    for _ in 0..16 {
        CLOCK_MS.fetch_add(50, Ordering::Relaxed);
        slint::platform::update_timers_and_animations();
    }
}

fn shot(name: &str) {
    settle();
    let adapter = adapter();
    adapter.window().request_redraw();
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(WIDTH, HEIGHT);
    let drew = adapter.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), WIDTH as usize);
    });
    assert!(drew, "{name}: nothing was drawn");

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target-shots");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), WIDTH, HEIGHT);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(buffer.as_bytes()).unwrap();
}

type Sent = Rc<RefCell<Vec<(Request, Tag)>>>;

fn drain(sent: &Sent) -> Vec<(Request, Tag)> {
    std::mem::take(&mut *sent.borrow_mut())
}

fn drag(window: &MainWindow, from: (f32, f32), to: (f32, f32)) {
    let at = |(x, y): (f32, f32)| LogicalPosition::new(x, y);
    let w = window.window();
    w.dispatch_event(WindowEvent::PointerMoved { position: at(from) });
    w.dispatch_event(WindowEvent::PointerPressed {
        position: at(from),
        button: PointerEventButton::Left,
    });
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        let p = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        w.dispatch_event(WindowEvent::PointerMoved { position: at(p) });
    }
    w.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button: PointerEventButton::Left,
    });
}

fn press_text(window: &MainWindow, text: &str) {
    let text = SharedString::from(text);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

fn entry(
    id: &str,
    name: &str,
    status: DeviceStatus,
    layout: Option<(&str, LayoutStatus, bool)>,
) -> DeviceEntry {
    let choices = |_: ()| {
        vec![
            LayoutChoice {
                id: "sample-60-ansi".into(),
                name: "ANSI".into(),
                variant: LayoutVariant::Ansi,
                verified: true,
            },
            LayoutChoice {
                id: "sample-60-iso".into(),
                name: "ISO".into(),
                variant: LayoutVariant::Iso,
                verified: false,
            },
        ]
    };
    DeviceEntry {
        id: DeviceId(id.into()),
        provider: "wooting-rgb".into(),
        name: name.into(),
        usb: (0x31E3, 0x1400),
        status,
        layout: layout.map(|(layout_id, status, verified)| DeviceLayout {
            id: layout_id.into(),
            status,
            verified,
            choices: choices(()),
        }),
        caps: Some(Capabilities {
            lighting: Lighting::PerKey,
            max_fps: 60,
        }),
    }
}

fn devices() -> Vec<DeviceEntry> {
    vec![
        entry(
            "d1",
            "Wooting 60HE",
            DeviceStatus::Ready,
            Some(("sample-60-ansi", LayoutStatus::Exact, true)),
        ),
        entry(
            "d2",
            "Wooting 80HE",
            DeviceStatus::LayoutGuessed,
            Some(("sample-60-iso", LayoutStatus::Guessed, false)),
        ),
        entry(
            "d3",
            "Wooting Two HE",
            DeviceStatus::UnknownModel,
            Some(("sample-60-ansi", LayoutStatus::Unknown, false)),
        ),
        entry("d4", "Wooting UwU RGB", DeviceStatus::SdkMissing, None),
        entry(
            "d5",
            "Wooting One",
            DeviceStatus::Disconnected,
            Some(("sample-60-ansi", LayoutStatus::Exact, true)),
        ),
        entry(
            "d6",
            "Wooting Two LE",
            DeviceStatus::Error("The keyboard stopped answering".into()),
            None,
        ),
    ]
}

/// A rainbow along the keyboard, the colors a user might have painted.
fn rainbow(layout: &led_core::Layout) -> Frame {
    let colors = layout
        .keys
        .iter()
        .map(|k| {
            let h = k.rect[0] / layout.size[0] * 300.0;
            let v = if k.rect[1] < 1.0 { 0.55 } else { 1.0 };
            let hsv = (h, 0.85_f32, v);
            // Same arithmetic as picker::Hsv, kept local so the test checks the screen, not the helper.
            let c = hsv.2 * hsv.1;
            let x = c * (1.0 - ((hsv.0 / 60.0) % 2.0 - 1.0).abs());
            let m = hsv.2 - c;
            let (r, g, b) = match (hsv.0 / 60.0) as u32 {
                0 => (c, x, 0.0),
                1 => (x, c, 0.0),
                2 => (0.0, c, x),
                3 => (0.0, x, c),
                4 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            let byte = |f: f32| ((f + m) * 255.0).round() as u8;
            Rgb::new(byte(r), byte(g), byte(b))
        })
        .collect::<Vec<_>>();
    Frame::from(colors)
}

#[test]
fn every_screen_renders_and_talks_to_the_daemon() {
    slint::platform::set_platform(Box::new(OffScreen)).expect("first platform of the process");

    let window = MainWindow::new().unwrap();
    window.set_custom_frame(true);
    window.set_version("0.1.0".into());
    window.set_license("MIT OR Apache-2.0".into());
    window.set_repo_url("https://example.invalid/repo".into());
    window.show().unwrap();
    adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));

    let sent: Sent = Rc::default();
    let recorder = sent.clone();
    let app = App::new(
        &window,
        Rc::new(move |request, tag| recorder.borrow_mut().push((request, tag))),
    );
    let model = window.global::<Model>();

    // Startup: subscribe first, then ask for the list.
    let first = drain(&sent);
    assert_eq!(first.len(), 2);
    assert!(matches!(first[0].0, Request::Subscribe(_)), "{first:?}");
    assert!(matches!(first[1].0, Request::ListDevices), "{first:?}");

    // No keyboard: the empty state over the dimmed sample.
    app.handle(Incoming::Reply(Tag::Subscribe, Response::Ok));
    app.handle(Incoming::Reply(Tag::ListDevices, Response::Devices(vec![])));
    assert!(!model.get_has_keyboard());
    shot("lighting-empty-dark");

    // A Ready keyboard: Lighting asks for its layout, then its colors.
    let list = devices();
    app.handle(Incoming::Reply(
        Tag::ListDevices,
        Response::Devices(list.clone()),
    ));
    let d1 = DeviceId("d1".into());
    let asked = drain(&sent);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(
        asked[0].0,
        Request::GetLayout {
            device: d1.clone(),
            layout_id: None
        }
    );
    let ansi = sample::ansi_60(false);
    app.handle(Incoming::Reply(
        Tag::Layout(d1.clone()),
        Response::Layout(ansi.clone()),
    ));
    let asked = drain(&sent);
    assert_eq!(asked[0].0, Request::GetFrame { device: d1.clone() });
    let first_frame_tag = asked[0].1.clone();
    app.handle(Incoming::Reply(
        first_frame_tag.clone(),
        Response::Frame(rainbow(&ansi)),
    ));
    assert!(model.get_has_keyboard());
    assert_eq!(model.get_selected_name(), "Wooting 60HE");

    // The brush: press on a key and drag across a row; one request per tick, never one per move.
    model.set_tool(Tool::Brush);
    model.set_hue(210.0);
    model.set_sat(0.9);
    model.set_val(1.0);
    model.invoke_color_edited();
    settle();
    let before = app.frame_colors();
    drag(&window, (330.0, 300.0), (470.0, 300.0));
    app.flush_paint();
    let painted = drain(&sent);
    let paints: Vec<_> = painted
        .iter()
        .filter(|(r, _)| matches!(r, Request::SetKeyColors { .. }))
        .collect();
    assert_eq!(paints.len(), 1, "one batch per tick: {painted:?}");
    let Request::SetKeyColors { keys, .. } = &paints[0].0 else {
        unreachable!()
    };
    assert!(
        keys.len() >= 3,
        "a drag paints the keys it crosses: {keys:?}"
    );
    let after = app.frame_colors();
    for (key, color) in keys {
        assert_eq!(after[key], *color);
        assert_ne!(before[key], *color);
    }
    // An answer to a GetFrame sent before the paint is stale: it must not undo the painted keys.
    app.handle(Incoming::Reply(
        first_frame_tag,
        Response::Frame(rainbow(&ansi)),
    ));
    assert_eq!(
        app.frame_colors(),
        after,
        "a stale frame overwrote the paint"
    );
    // Put the rainbow back with a fresh answer, then select a few keys with the select tool.
    app.handle(Incoming::Reply(
        Tag::Frame(d1.clone(), app.paint_gen()),
        Response::Frame(rainbow(&ansi)),
    ));
    assert_ne!(app.frame_colors(), after);
    model.set_tool(Tool::Select);
    drag(&window, (330.0, 260.0), (440.0, 330.0));
    assert!(
        model.get_selection_count() >= 2,
        "box selection: {}",
        model.get_selection_count()
    );
    // A color edit with keys selected paints exactly those keys.
    model.set_hue(30.0);
    model.invoke_color_edited();
    app.flush_paint();
    let painted = drain(&sent);
    let Some((Request::SetKeyColors { keys, .. }, _)) = painted.last() else {
        panic!("{painted:?}")
    };
    assert_eq!(keys.len() as i32, model.get_selection_count());
    model.invoke_fill_all();
    let filled = drain(&sent);
    assert!(
        matches!(filled[0].0, Request::SetStaticColor { .. }),
        "{filled:?}"
    );
    // Back to the rainbow for the shot, keys still selected.
    app.handle(Incoming::Reply(
        Tag::Frame(d1.clone(), app.paint_gen()),
        Response::Frame(rainbow(&ansi)),
    ));
    shot("lighting-dark");

    model.set_dark(false);
    shot("lighting-light");
    model.set_dark(true);

    // The title bar menu lists every keyboard, a keyboard that can't be drawn can't be picked.
    model.set_device_menu_open(true);
    shot("device-menu-dark");
    model.set_device_menu_open(false);

    // Devices: one row per status.
    model.set_screen(Screen::Devices);
    shot("devices-dark");
    model.set_dark(false);
    shot("devices-light");
    model.set_dark(true);

    // The layout list of a device, "Auto" first.
    model.invoke_open_layout_picker("d2".into());
    shot("layout-list-dark");
    model.invoke_layout_picked("sample-60-ansi".into());
    let asked = drain(&sent);
    assert_eq!(
        asked[0].0,
        Request::SetLayoutOverride {
            device: DeviceId("d2".into()),
            layout_id: Some("sample-60-ansi".into())
        }
    );
    model.invoke_open_layout_picker("d2".into());
    model.invoke_layout_picked("".into());
    let asked = drain(&sent);
    assert_eq!(
        asked[0].0,
        Request::SetLayoutOverride {
            device: DeviceId("d2".into()),
            layout_id: None
        }
    );

    // The layout check on the guessed keyboard.
    let d2 = DeviceId("d2".into());
    model.invoke_start_check("d2".into());
    let asked = drain(&sent);
    assert_eq!(asked[0].0, Request::StartLayoutCheck { device: d2.clone() });
    assert_eq!(model.get_check_phase(), CheckPhase::Starting);
    let step = |n: u8, key: KeyId| LayoutCheckState::Step {
        step: n,
        of: 3,
        key,
        layout_id: "sample-60-iso".into(),
    };
    app.handle(Incoming::Reply(
        Tag::CheckStart(d2.clone()),
        Response::LayoutCheck(step(1, KeyId::IntlBackslash)),
    ));
    let asked = drain(&sent);
    assert_eq!(
        asked[0].0,
        Request::GetLayout {
            device: d2.clone(),
            layout_id: Some("sample-60-iso".into())
        }
    );
    app.handle(Incoming::Reply(
        Tag::CheckLayout(d2.clone(), "sample-60-iso".into()),
        Response::Layout(sample::ansi_60(true)),
    ));
    assert_eq!(app.check_lit(), Some(KeyId::IntlBackslash));
    assert_eq!(model.get_check_phase(), CheckPhase::Step);
    shot("layout-check-step");

    // The answer comes from the window's own key events (the text fallback here; winit reports the
    // physical key on a real window).
    press_text(&window, "<");
    let asked = drain(&sent);
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: Some(KeyId::IntlBackslash)
        }
    );
    // A second press before the reply is not a second answer.
    press_text(&window, "<");
    assert!(drain(&sent).is_empty());
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(step(2, KeyId::KeyZ)),
    ));
    assert_eq!(model.get_check_step(), 2);
    model.invoke_check_skip();
    let asked = drain(&sent);
    assert_eq!(
        asked[0].0,
        Request::LayoutCheckAnswer {
            device: d2.clone(),
            pressed: None
        }
    );

    let done = LayoutCheckState::Done {
        layout_id: "sample-60-iso".into(),
        name: "Sample 60% ISO".into(),
        variant: LayoutVariant::Iso,
    };
    app.handle(Incoming::Reply(
        Tag::CheckAnswer(d2.clone()),
        Response::LayoutCheck(done),
    ));
    assert_eq!(model.get_check_phase(), CheckPhase::Done);
    shot("layout-check-done");
    model.invoke_check_confirm();
    let asked = drain(&sent);
    assert!(
        matches!(asked[0].0, Request::CancelLayoutCheck { .. }),
        "{asked:?}"
    );
    assert_eq!(
        asked[1].0,
        Request::SetLayoutOverride {
            device: d2.clone(),
            layout_id: Some("sample-60-iso".into())
        }
    );
    assert!(!model.get_check_open());

    // Daemon without support yet: a calm inline error, nothing crashes.
    app.handle(Incoming::Reply(
        Tag::Paint(d1.clone()),
        Response::Error("not supported yet".into()),
    ));
    assert!(model.get_error().contains("not supported yet"));
    let asked = drain(&sent);
    assert!(
        matches!(asked[0].0, Request::GetFrame { .. }),
        "an error re-reads the colors: {asked:?}"
    );
    model.set_screen(Screen::Lighting);
    shot("lighting-error");
    model.invoke_dismiss_error();
    assert!(model.get_error().is_empty());

    // The selected keyboard goes away: the empty state returns and Lighting moves to a usable keyboard or none.
    let mut remaining = devices();
    remaining.retain(|d| d.id.0 == "d4");
    app.handle(Incoming::Reply(
        Tag::ListDevices,
        Response::Devices(remaining),
    ));
    assert!(!model.get_has_keyboard());
    assert_eq!(model.get_selected_name(), "Wooting UwU RGB");
}
