//! The key mapping window, off-screen (the pattern of `shots.rs`: a Slint platform with the software renderer and
//! no OS window, so nothing is shown, focused or clicked on the desktop). It opens the window through
//! `App::open_mapping` with the two fixtures of `mockup/presets.html`, drives it through its callbacks and keys, checks
//! the numbers and what Apply returns, and writes `crates/gui/target-shots/map-*.png` for a look.
//!
//! One `#[test]` only: a process can set the Slint platform once.

use std::{
    cell::{Cell, RefCell},
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use gui::{
    MainWindow, Mapping,
    app::{App, Fitted, MapRequest, MapTarget},
    host::Host,
};
use led_core::{EffectKind, EffectSpec, KeyDef, KeyId, Layer, Layout, Rgb};
use slint::{
    ComponentHandle, Model as _, PhysicalSize, Rgb8Pixel, SharedPixelBuffer, SharedString,
    platform::{
        Key, Platform, PlatformError, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel},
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

/// Lets timers and animations (all well under a second) run to their end, then draws once: layout and the change
/// handlers of the window (the first focus, the width of the list) run on a draw.
fn settle() {
    for _ in 0..16 {
        CLOCK_MS.fetch_add(50, Ordering::Relaxed);
        slint::platform::update_timers_and_animations();
    }
    let adapter = adapter();
    adapter.window().request_redraw();
    let size = adapter.size();
    let mut buffer = vec![Rgb565Pixel::default(); (size.width * size.height) as usize];
    adapter.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, size.width as usize);
    });
    // A change handler may have asked for the next step (focus, then a redraw): let it finish.
    slint::platform::update_timers_and_animations();
}

fn shot(name: &str) {
    settle();
    let adapter = adapter();
    adapter.window().request_redraw();
    let size = adapter.size();
    let (width, height) = (size.width, size.height);
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
    let drew = adapter.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), width as usize);
    });
    assert!(drew, "{name}: nothing was drawn");

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target-shots");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(buffer.as_bytes()).unwrap();
}

fn press_key(window: &MainWindow, key: Key) {
    let text = SharedString::from(key);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

/// A key held down: the first press, then the repeats the platform sends.
fn hold_key(window: &MainWindow, key: Key, repeats: usize) {
    let text = SharedString::from(key);
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    for _ in 0..repeats {
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressRepeated { text: text.clone() });
    }
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    settle();
}

#[derive(Default)]
struct StubHost {
    autostart: Cell<bool>,
}

impl Host for StubHost {
    fn pick_open(&self) -> Option<PathBuf> {
        None
    }
    fn pick_save(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn open_folder(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
    fn data_dir(&self) -> Option<PathBuf> {
        None
    }
    fn presets_dir(&self) -> Option<PathBuf> {
        None
    }
    fn open_url(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn autostart(&self) -> Option<bool> {
        Some(self.autostart.get())
    }
    fn set_autostart(&self, on: bool) -> io::Result<()> {
        self.autostart.set(on);
        Ok(())
    }
}

// ---- The fixtures of the mockup ----

fn two_he_iso() -> Layout {
    Layout::from_json(include_str!(
        "../../provider-wooting/layouts/wooting/two-he-iso.json"
    ))
    .unwrap()
}

fn sixty_ansi() -> Layout {
    Layout::from_json(include_str!(
        "../../provider-wooting/layouts/wooting/60he-ansi.json"
    ))
    .unwrap()
}

fn paint(keys: Vec<(KeyId, Rgb)>) -> Layer {
    Layer::new(EffectSpec::Paint {
        keys: keys.into_iter().collect(),
    })
}

fn painted(layer: &Layer) -> usize {
    match &layer.effect {
        EffectSpec::Paint { keys } => keys.len(),
        other => panic!("not a paint layer: {other:?}"),
    }
}

/// "Synthwave grid": made on the full-size ISO board, 48 painted keys, and a wave layer.
fn synthwave() -> Vec<Layer> {
    use KeyId::*;
    let on = |keys: &[KeyId], c: Rgb| keys.iter().map(|&k| (k, c)).collect::<Vec<_>>();
    let mut keys: Vec<(KeyId, Rgb)> = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12]
        .iter()
        .enumerate()
        .map(|(i, &k)| (k, Rgb::new(255 - 20 * i as u8, 0, 200)))
        .collect();
    keys.extend(on(
        &[
            PrintScreen,
            ScrollLock,
            Pause,
            Insert,
            Home,
            PageUp,
            Delete,
            End,
            PageDown,
        ],
        Rgb::new(255, 47, 208),
    ));
    keys.extend(on(
        &[ArrowUp, ArrowLeft, ArrowDown, ArrowRight],
        Rgb::new(0, 229, 255),
    ));
    keys.extend(on(
        &[
            NumLock,
            NumpadDivide,
            NumpadMultiply,
            NumpadSubtract,
            Numpad7,
            Numpad8,
            Numpad9,
            NumpadAdd,
            Numpad4,
            Numpad5,
            Numpad6,
            Numpad1,
            Numpad2,
            Numpad3,
            NumpadEnter,
            Numpad0,
            NumpadDecimal,
        ],
        Rgb::new(155, 92, 255),
    ));
    keys.extend(on(&[Backquote, IntlBackslash], Rgb::new(255, 210, 63)));
    keys.extend(on(&[KeyW, KeyA, KeyS, KeyD], Rgb::new(0, 229, 255)));
    vec![
        paint(keys),
        Layer::new(EffectSpec::default_for(EffectKind::Wave)),
    ]
}

/// "Tactical WASD": made on the 60 % board, 13 painted keys.
fn tactical_wasd() -> Vec<Layer> {
    use KeyId::*;
    let keys = [
        Escape,
        Digit1,
        Digit2,
        Digit3,
        Digit4,
        Digit5,
        KeyW,
        KeyA,
        KeyS,
        KeyD,
        ShiftLeft,
        ControlLeft,
        Space,
    ];
    vec![paint(
        keys.iter().map(|&k| (k, Rgb::new(255, 120, 40))).collect(),
    )]
}

// ---- Reading the window ----

fn stats(m: &Mapping) -> Vec<String> {
    m.get_stats()
        .iter()
        .map(|s| format!("{} {}", s.n, s.text))
        .collect()
}

fn labels(m: &Mapping) -> Vec<String> {
    m.get_labels().iter().map(|l| l.text.to_string()).collect()
}

/// The pairs onto new keys, as the list shows them: the target key and its note.
fn copies(m: &Mapping) -> Vec<String> {
    m.get_copies()
        .iter()
        .map(|c| format!("{} {}", c.key, c.note))
        .collect()
}

fn selected_keys(m: &Mapping) -> usize {
    m.get_src_keys().iter().filter(|k| k.down).count()
}

fn center(layout: &Layout, key: KeyId) -> (f32, f32) {
    let r = layout.key(key).expect("key on the layout").rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

type Outcome = Rc<RefCell<Option<Option<Fitted>>>>;

fn open(
    app: &App,
    layers: Vec<Layer>,
    source: Layout,
    (target, board): (Layout, &str),
    name: &str,
) -> Outcome {
    open_many(app, layers, source, vec![(target, board)], name)
}

fn open_many(
    app: &App,
    layers: Vec<Layer>,
    source: Layout,
    targets: Vec<(Layout, &str)>,
    name: &str,
) -> Outcome {
    let outcome: Outcome = Rc::default();
    let out = outcome.clone();
    app.open_mapping(
        MapRequest {
            name: name.into(),
            layers,
            source,
            targets: targets
                .into_iter()
                .map(|(layout, board)| MapTarget {
                    name: board.into(),
                    layout,
                })
                .collect(),
            current: 0,
            confirm: "Add profile".into(),
        },
        move |result| *out.borrow_mut() = Some(result),
    );
    settle();
    outcome
}

/// Where the chips of the list end: no chip may reach past the list, or it is clipped and cannot be reached.
fn assert_chips_fit(m: &Mapping, what: &str) {
    let list_w = m.get_list_w();
    assert!(list_w > 0.0, "{what}: the window reported no width");
    for chip in m.get_chips().iter().chain(m.get_copies().iter()) {
        assert!(
            chip.x + chip.w <= list_w,
            "{what}: chip {} ends at {} of {list_w}",
            chip.label,
            chip.x + chip.w
        );
        assert!(
            chip.w >= 40.0,
            "{what}: chip {} is {} wide",
            chip.label,
            chip.w
        );
    }
}

fn shot_both(name: &str, window: &MainWindow) {
    shot(&format!("{name}-dark"));
    window.global::<gui::Model>().set_dark(false);
    shot(&format!("{name}-light"));
    window.global::<gui::Model>().set_dark(true);
}

#[test]
fn the_mapping_window_fits_both_mockup_cases() {
    slint::platform::set_platform(Box::new(OffScreen)).expect("first platform of the process");
    let window = MainWindow::new().unwrap();
    window.show().unwrap();
    adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));
    let app = App::new(&window, Rc::new(|_, _| {}), Rc::new(StubHost::default()));
    let m = window.global::<Mapping>();
    settle();

    // ---- Keyboard path: Esc clears the selection, then cancels ----
    let done = open(
        &app,
        synthwave(),
        two_he_iso(),
        (sixty_ansi(), "Wooting 60HE (ANSI)"),
        "Synthwave grid",
    );
    assert!(m.get_open());
    m.invoke_chip_clicked("F1".into());
    assert_eq!(selected_keys(&m), 1, "a chip selects its key on the board");
    press_key(&window, Key::Escape);
    assert_eq!(selected_keys(&m), 0, "the first Esc clears the selection");
    assert!(done.borrow().is_none() && m.get_open());
    press_key(&window, Key::Escape);
    assert!(!m.get_open());
    assert_eq!(*done.borrow(), Some(None), "the second Esc cancels");

    // ---- Full size ISO -> 60 % ANSI: the counts of the mockup ----
    let (full, sixty) = (two_he_iso(), sixty_ansi());
    let layers = synthwave();
    let done = open(
        &app,
        layers.clone(),
        full.clone(),
        (sixty.clone(), "Wooting 60HE (ANSI)"),
        "Synthwave grid",
    );
    assert_eq!(
        m.get_title(),
        "Fit \u{201c}Synthwave grid\u{201d} to your keyboard"
    );
    assert_eq!(m.get_list_title(), "Not on your keyboard \u{b7} 44");
    assert!(m.get_can_apply() && m.get_error().is_empty());
    assert_eq!(m.get_chips().row_count(), 44);
    assert_eq!(
        labels(&m),
        [
            "Function row \u{b7} 12",
            "Navigation \u{b7} 9",
            "Arrows \u{b7} 4",
            "Numpad \u{b7} 17",
            "Other keys \u{b7} 2",
        ]
    );
    assert_eq!(
        stats(&m),
        [
            "4 same name",
            "2 same spot",
            "0 mapped by you",
            "0 dropped",
            "42 kept, unused here"
        ]
    );
    assert_eq!(m.get_src_status(), "42 not mapped");

    // The user drops the numpad, selects F1 and clicks the 1 key; Arrow Up stays selected for the shot.
    m.invoke_group_action(3);
    m.invoke_chip_clicked("F1".into());
    let (x, y) = center(&sixty, KeyId::Digit1);
    m.invoke_board_down(1, x, y);
    m.invoke_chip_clicked("ArrowUp".into());
    assert_eq!(
        stats(&m),
        [
            "4 same name",
            "2 same spot",
            "1 mapped by you",
            "17 dropped",
            "24 kept, unused here"
        ]
    );
    assert_eq!(m.get_hint_key(), "Arrow Up");
    shot_both("map-full-to-60", &window);

    m.invoke_apply();
    assert!(!m.get_open());
    let fitted = done
        .borrow()
        .clone()
        .flatten()
        .expect("Apply returns the map");
    assert_eq!(fitted.dropped.len(), 17);
    assert_eq!(fitted.map[&KeyId::Digit1], KeyId::F1);
    assert_eq!(fitted.map[&KeyId::Escape], KeyId::Backquote);
    assert_eq!(fitted.map[&KeyId::ShiftLeft], KeyId::IntlBackslash);
    let out = fitted.apply(&layers).unwrap();
    assert_eq!(
        painted(&out[0]),
        34,
        "48 - 17 dropped + Escape, ShiftLeft, 1"
    );

    // ---- 60 % ANSI -> full size ISO: nothing missing, the new keys ----
    let (sixty_src, full_dst) = (sixty_ansi(), two_he_iso());
    let layers = tactical_wasd();
    let done = open(
        &app,
        layers.clone(),
        sixty_src,
        (full_dst.clone(), "Wooting Two HE (ISO)"),
        "Tactical WASD",
    );
    assert_eq!(m.get_list_title(), "New keys on your keyboard \u{b7} 48");
    assert_eq!(m.get_src_status(), "none missing");
    assert_eq!(stats(&m), ["13 same name", "2 copied to new keys"]);
    assert_eq!(labels(&m), ["Copied \u{b7} 2", "Left empty \u{b7} 46"]);
    assert_eq!(
        m.get_ok_note(),
        "All 13 painted keys are on your keyboard. Nothing is lost."
    );
    assert_eq!(m.get_chips().row_count(), 0, "no key is missing");
    assert_eq!(
        copies(&m),
        [
            "Backquote \u{2190} Esc \u{b7} same spot",
            "IntlBackslash \u{2190} Shift \u{b7} same spot"
        ]
    );
    assert!(m.get_show_fill() && m.get_fill_new_keys());
    shot_both("map-60-to-full", &window);

    // The switch takes the copies away and brings them back.
    m.invoke_fill_toggled(false);
    assert_eq!(stats(&m), ["13 same name", "0 copied to new keys"]);
    assert_eq!(m.get_copies().row_count(), 0);
    m.invoke_fill_toggled(true);
    assert_eq!(stats(&m), ["13 same name", "2 copied to new keys"]);

    // A source key and a target key make a pair; the same target again removes it.
    m.invoke_board_down(0, 0.5, 0.5);
    assert_eq!(selected_keys(&m), 1);
    let (x, y) = center(&full_dst, KeyId::F5);
    m.invoke_board_down(1, x, y);
    assert_eq!(stats(&m)[1], "3 copied to new keys");
    m.invoke_board_down(1, x, y);
    assert_eq!(stats(&m)[1], "2 copied to new keys");

    m.invoke_apply();
    let fitted = done
        .borrow()
        .clone()
        .flatten()
        .expect("Apply returns the map");
    assert!(fitted.dropped.is_empty());
    assert_eq!(fitted.map[&KeyId::Backquote], KeyId::Escape);
    assert_eq!(fitted.map[&KeyId::IntlBackslash], KeyId::ShiftLeft);
    assert_eq!(painted(&fitted.apply(&layers).unwrap()[0]), 15);

    // ---- Apply is blocked while the map would paint too many keys ----
    let grid = |first: u16| {
        let mut layout = Layout::generic_grid(16, 16);
        layout.keys = (0..256_u16)
            .map(|i| KeyDef {
                id: KeyId::Grid(first + i),
                label: i.to_string(),
                rect: [f32::from(i % 16), f32::from(i / 16), 1.0, 1.0],
                matrix: (0, 0),
            })
            .collect();
        layout.size = [16.0, 16.0];
        layout
    };
    let layers = vec![paint(
        (0..256_u16).map(|i| (KeyId::Grid(i), Rgb::WHITE)).collect(),
    )];
    let done = open(
        &app,
        layers,
        grid(0),
        (grid(1000), "Test grid"),
        "Everything",
    );
    assert!(!m.get_can_apply());
    assert_eq!(m.get_error(), "Too many painted keys. Drop some.");
    m.invoke_apply();
    assert!(m.get_open() && done.borrow().is_none(), "Apply is refused");
    shot("map-blocked");
    // One press on the group's button clears the block, though every key is placed (none is "not mapped").
    assert_eq!(labels(&m), ["Other keys \u{b7} 256"]);
    assert_eq!(m.get_labels().row_data(0).unwrap().action, "Drop all");
    assert!(m.get_labels().row_data(0).unwrap().action_enabled);
    assert_eq!(m.get_drop_all_label(), "Drop all");
    m.invoke_group_action(0);
    assert!(m.get_can_apply() && m.get_error().is_empty());
    assert_eq!(m.get_labels().row_data(0).unwrap().action, "Undo drop");
    assert_eq!(m.get_drop_all_label(), "Drop all not mapped");
    // The button over the whole list does the same.
    m.invoke_reset();
    assert!(!m.get_can_apply() && m.get_can_drop_all());
    m.invoke_drop_all();
    assert!(m.get_can_apply() && m.get_error().is_empty());
    m.invoke_cancel();
    assert_eq!(*done.borrow(), Some(None));

    narrow_window_wraps_the_list(&window, &app);
    the_first_focus_takes_delete_and_a_held_escape_acts_once(&window, &app);
    a_second_window_cancels_the_first(&window, &app);
    new_keys_list_follows_the_footer(&window, &app);
    a_target_left_keeps_its_edits(&window, &app);
    a_missing_space_is_marked_and_clicked_on_a_segmented_picture(&window, &app);
    arrows_step_the_targets_and_the_select_keeps_the_focus(&window, &app);
}

/// 860 px is the narrowest window: the chips wrap by the width the list really has, whether or not it changed
/// since the last window.
fn narrow_window_wraps_the_list(window: &MainWindow, app: &App) {
    let m = window.global::<Mapping>();
    adapter().set_size(PhysicalSize::new(860, 600));
    settle();
    let card = 860.0 - 48.0;
    for stale in [false, true] {
        if stale {
            // The width the window reported is lost: the first draw has to say it again.
            m.set_list_w(0.0);
        }
        let done = open(
            app,
            synthwave(),
            two_he_iso(),
            (sixty_ansi(), "Wooting 60HE (ANSI)"),
            "Synthwave grid",
        );
        assert!(
            (m.get_list_w() - (card - 40.0)).abs() <= 1.0,
            "the list is the card less its padding: {}",
            m.get_list_w()
        );
        assert_eq!(m.get_chips().row_count(), 44);
        assert_chips_fit(&m, "860 px");
        // The group's button sits at the right edge: the chips stay left of it.
        let right = m.get_list_w() - 24.0 - 84.0 - 8.0 - 12.0;
        assert!(m.get_chips().iter().all(|c| c.x + c.w <= right));
        // It really wrapped: the Function row of 12 keys does not fit on one line.
        let function_lines = m
            .get_chips()
            .iter()
            .take(12)
            .map(|c| c.y as i32)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(function_lines.len() > 1, "{function_lines:?}");
        if stale {
            shot("map-narrow");
        }
        m.invoke_cancel();
        assert_eq!(*done.borrow(), Some(None));
    }

    // The list also rewraps when the window is resized while it is open.
    let done = open(
        app,
        synthwave(),
        two_he_iso(),
        (sixty_ansi(), "Wooting 60HE (ANSI)"),
        "Synthwave grid",
    );
    let narrow_lines = m.get_chips().iter().map(|c| c.y as i32).max();
    adapter().set_size(PhysicalSize::new(WIDTH, HEIGHT));
    settle();
    assert_chips_fit(&m, "resized to 1100 px");
    assert!(m.get_chips().iter().map(|c| c.y as i32).max() < narrow_lines);
    m.invoke_cancel();
    assert_eq!(*done.borrow(), Some(None));
}

/// The window puts the focus on the first key not mapped when it opens, so Delete drops it; a held Escape counts once.
fn the_first_focus_takes_delete_and_a_held_escape_acts_once(window: &MainWindow, app: &App) {
    let m = window.global::<Mapping>();
    let done = open(
        app,
        synthwave(),
        two_he_iso(),
        (sixty_ansi(), "Wooting 60HE (ANSI)"),
        "Synthwave grid",
    );
    assert_eq!(stats(&m)[3], "0 dropped");
    press_key(window, Key::Delete);
    assert_eq!(stats(&m)[3], "1 dropped", "the first chip had the focus");

    // Escape clears a selection; held down it must not go on to cancel.
    m.invoke_chip_clicked("F3".into());
    assert_eq!(selected_keys(&m), 1);
    hold_key(window, Key::Escape, 3);
    assert_eq!(selected_keys(&m), 0);
    assert!(
        m.get_open() && done.borrow().is_none(),
        "held Esc cancelled"
    );
    // A new press does cancel.
    press_key(window, Key::Escape);
    assert!(!m.get_open());
    assert_eq!(*done.borrow(), Some(None));
}

/// Opening a window while one is open cancels the first: its caller hears `None`, the second one is shown.
fn a_second_window_cancels_the_first(window: &MainWindow, app: &App) {
    let first = open(
        app,
        synthwave(),
        two_he_iso(),
        (sixty_ansi(), "Wooting 60HE (ANSI)"),
        "Synthwave grid",
    );
    let second = open(
        app,
        tactical_wasd(),
        sixty_ansi(),
        (two_he_iso(), "Wooting Two HE (ISO)"),
        "Tactical WASD",
    );
    assert_eq!(*first.borrow(), Some(None));
    assert!(second.borrow().is_none());
    let m = window.global::<Mapping>();
    assert!(m.get_open() && m.get_title().contains("Tactical WASD"));
    m.invoke_cancel();
    assert_eq!(*second.borrow(), Some(None));
    assert_eq!(first.borrow().as_ref().map(Option::is_none), Some(true));
}

/// The list of new keys and the footer say the same: only pairs onto new keys are "Copied", and the empty keys are
/// the new keys with no pair.
fn new_keys_list_follows_the_footer(window: &MainWindow, app: &App) {
    let m = window.global::<Mapping>();
    let (src, dst) = (sixty_ansi(), two_he_iso());
    let done = open(
        app,
        tactical_wasd(),
        src.clone(),
        (dst.clone(), "Wooting Two HE (ISO)"),
        "Tactical WASD",
    );
    assert_eq!(labels(&m), ["Copied \u{b7} 2", "Left empty \u{b7} 46"]);

    // W onto E: both boards have both keys, so it is a pair, not a copy.
    let (x, y) = center(&src, KeyId::KeyW);
    m.invoke_board_down(0, x, y);
    let (x, y) = center(&dst, KeyId::KeyE);
    m.invoke_board_down(1, x, y);
    assert_eq!(stats(&m), ["13 same name", "2 copied to new keys"]);
    assert_eq!(labels(&m), ["Copied \u{b7} 2", "Left empty \u{b7} 46"]);
    assert_eq!(m.get_copies().row_count(), 2);

    // W onto a new key: a copy of the user's, which is not "same spot".
    let (x, y) = center(&dst, KeyId::F5);
    m.invoke_board_down(1, x, y);
    assert_eq!(stats(&m), ["13 same name", "3 copied to new keys"]);
    assert_eq!(labels(&m), ["Copied \u{b7} 3", "Left empty \u{b7} 45"]);
    assert_eq!(
        copies(&m),
        [
            "F5 \u{2190} W",
            "Backquote \u{2190} Esc \u{b7} same spot",
            "IntlBackslash \u{2190} Shift \u{b7} same spot"
        ]
    );
    let states: Vec<_> = m.get_copies().iter().map(|c| c.state).collect();
    assert_eq!(
        states,
        [
            gui::MapChipState::Mapped,
            gui::MapChipState::Suggested,
            gui::MapChipState::Suggested
        ]
    );
    m.invoke_cancel();
    assert_eq!(*done.borrow(), Some(None));
}

/// `wasd-focus` (made on an 80HE, whose picture has only `Space.1..5`) onto a board with a split bar, which has no
/// `Space`: the missing `Space` is marked over the whole bar, and a click on any segment selects it.
fn a_missing_space_is_marked_and_clicked_on_a_segmented_picture(window: &MainWindow, app: &App) {
    let m = window.global::<Mapping>();
    let src = Layout::from_json(include_str!(
        "../../provider-wooting/layouts/wooting/80he-ansi.json"
    ))
    .unwrap();
    let dst = Layout::from_json(include_str!(
        "../../provider-wooting/layouts/wooting/60he-v2-ansi-split.json"
    ))
    .unwrap();
    let layers = vec![paint(
        [
            KeyId::Escape,
            KeyId::KeyW,
            KeyId::KeyA,
            KeyId::KeyS,
            KeyId::KeyD,
            KeyId::Space,
        ]
        .iter()
        .map(|&k| (k, Rgb::WHITE))
        .collect(),
    )];
    let done = open(
        app,
        layers,
        src.clone(),
        (dst, "Wooting 60HE V2 (split)"),
        "WASD focus",
    );
    let bar: Vec<_> = (1..=5)
        .map(|n| src.key(KeyId::SpaceLed(n)).expect("segment").rect)
        .collect();
    let (x0, x1) = (bar[0][0], bar[4][0] + bar[4][2]);
    let space_marks = |m: &Mapping| -> Vec<(f32, f32)> {
        m.get_src_marks()
            .iter()
            .filter(|k| k.y == bar[0][1])
            .map(|k| (k.x, k.x + k.w))
            .collect()
    };
    assert_eq!(space_marks(&m), [(x0, x1)], "one mark over the whole bar");

    let (x, y) = center(&src, KeyId::SpaceLed(2));
    m.invoke_board_down(0, x, y);
    assert_eq!(selected_keys(&m), 5, "the whole bar sinks");
    assert_eq!(m.get_hint_key(), "Space");
    m.invoke_cancel();
    assert_eq!(*done.borrow(), Some(None));
}

/// A target pick must leave the keyboard on the "Keyboard to fit" select, so ↓ ↓ steps two keyboards on.
fn arrows_step_the_targets_and_the_select_keeps_the_focus(window: &MainWindow, app: &App) {
    let m = window.global::<Mapping>();
    let done = open_many(
        app,
        synthwave(),
        two_he_iso(),
        vec![
            (sixty_ansi(), "60"),
            (sixty_ansi(), "60 again"),
            (sixty_ansi(), "60 third"),
        ],
        "Synthwave grid",
    );
    assert_eq!(m.get_target_index(), 0);
    // The window opens with the focus on the first chip. Back through the focus order until ↓ is taken by the
    // select: that is the first step to target 1.
    for _ in 0..30 {
        if m.get_target_index() != 0 {
            break;
        }
        press_key(window, Key::Backtab);
        press_key(window, Key::DownArrow);
    }
    assert_eq!(m.get_target_index(), 1, "the select was never reached");
    // With the focus kept, the second ↓ is the select's again; a chip that took it would leave the index at 1.
    press_key(window, Key::DownArrow);
    assert_eq!(m.get_target_index(), 2, "the focus left the select");
    press_key(window, Key::UpArrow);
    assert_eq!(m.get_target_index(), 1, "the focus left the select");
    m.invoke_cancel();
    assert_eq!(*done.borrow(), Some(None));
}

/// Another keyboard in the select starts from its own plan; coming back brings the edits of the first one back.
fn a_target_left_keeps_its_edits(window: &MainWindow, app: &App) {
    let m = window.global::<Mapping>();
    let done = open_many(
        app,
        synthwave(),
        two_he_iso(),
        vec![(sixty_ansi(), "60"), (sixty_ansi(), "60 again")],
        "Synthwave grid",
    );
    assert_eq!(m.get_targets().row_count(), 2);
    m.invoke_group_action(3);
    let dropped = stats(&m);
    assert_eq!(dropped[3], "17 dropped");

    m.invoke_target_picked(1);
    assert_eq!(m.get_target_index(), 1);
    assert_eq!(stats(&m)[3], "0 dropped", "the other keyboard starts over");
    m.invoke_target_picked(0);
    assert_eq!(m.get_target_index(), 0);
    assert_eq!(stats(&m), dropped, "the numpad is dropped again");
    m.invoke_apply();
    assert_eq!(
        done.borrow()
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .dropped
            .len(),
        17
    );
}
