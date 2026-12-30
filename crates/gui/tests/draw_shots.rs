//! The drawn keyboard (`gui::draw`, `ui/board.slint`) off screen: pictures of it in `crates/gui/target-shots/draw/`,
//! its pointer and keys through the real window code, and its text contrast measured on the drawn pixels. No window
//! is shown.
//!
//! `cargo test -p gui --release --test draw_shots -- --ignored --nocapture` times it instead.
//!
//! The Slint platform is set once per thread, so the tests run side by side.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gui::draw::{Board, Cover, Crop, Framing, Marks, Place, SOFT_TEXT_FROM, Style, board_keys};
use led_core::{EffectKind, EffectSpec, KeyId, Layer, Layout, Rgb};
use slint::{
    ComponentHandle, Image, LogicalPosition, Model as _, ModelRc, PhysicalSize, SharedString,
    VecModel,
    platform::{
        Key, Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType},
    },
};

include!(concat!(env!("OUT_DIR"), "/nuk_slint.rs"));

nuk_slint! {
    import { BoardView, BoardKey } from "../ui/board.slint";
    import { Tokens } from "../ui/tokens.slint";

    export { Tokens, BoardKey }

    component Words inherits Text {
        color: Tokens.ink;
        font-family: Tokens.font;
        font-size: Tokens.text-body;
    }

    // The arrangement of the studio mockup's Lighting screen: the light runs under the title and the facts.
    export component Stage inherits Window {
        in property <image> picture;
        in property <int> board-x;
        in property <int> board-y;
        in property <int> board-unit;
        in property <[BoardKey]> keys;
        out property <int> px-width <=> board.px-width;
        out property <int> px-height <=> board.px-height;
        callback event(string, float, float);
        background: Tokens.page;

        forward-focus: board;
        board := BoardView {
            x: 0px;
            y: 62px;
            width: parent.width;
            height: parent.height - 62px;
            picture: root.picture;
            board-x: root.board-x;
            board-y: root.board-y;
            board-unit: root.board-unit;
            keys: root.keys;
            pointer-down(x, y, shift, control) => { root.event("down", x, y); }
            pointer-move(x, y, pressed) => { root.event(pressed ? "drag" : "move", x, y); }
            pointer-up(x, y) => { root.event("up", x, y); }
            arrow(direction) => { root.event("arrow", direction, 0); }
            activate() => { root.event("activate", 0, 0); }
            ring-changed(on) => { root.event("ring", on ? 1 : 0, 0); }
        }
        Words { x: 40px; y: 20px; text: "Lampkey"; font-weight: 600; }
        Words { x: 40px; y: 70px; text: "Candy"; font-size: Tokens.text-h1; font-weight: 600; letter-spacing: -1px; }
        Words { x: 40px; y: 138px; text: "Pink, cream and sky blue."; font-size: Tokens.text-sub; color: Tokens.soft; }
        for fact[i] in [["Effect", "Wave"], ["Speed", "0.8×"], ["Direction", "Right"], ["Layers", "3"]]: VerticalLayout {
            x: 40px + i * 260px;
            y: root.height - 90px;
            alignment: start;
            spacing: 4px;
            Words { text: fact[0]; font-size: Tokens.text-small; color: Tokens.soft; }
            Words { text: fact[1]; font-size: Tokens.text-sub; font-weight: 600; }
        }
    }

    export component Cards inherits Window {
        in property <[image]> covers;
        in property <[image]> strip;
        background: Tokens.page;
        for cover[i] in root.covers: Image {
            x: 40px + mod(i, 3) * 347px;
            y: 24px + floor(i / 3) * 198px;
            width: cover.width * 1phx;
            height: cover.height * 1phx;
            source: cover;
        }
        for cover[i] in root.strip: Image {
            x: 40px + i * 129px;
            y: 828px;
            width: cover.width * 1phx;
            height: cover.height * 1phx;
            source: cover;
        }
    }

    // The embedded font in its weights, and what it lacks.
    export component Letters inherits Window {
        background: Tokens.page;
        for weight[i] in [400, 500, 600, 700]: Words {
            x: 40px; y: 20px + i * 40px; font-size: Tokens.text-h2; font-weight: weight;
            text: "Weight " + weight + ": Größe, łódź, čeština, İstanbul 0123";
        }
        Words { x: 40px; y: 190px; font-size: Tokens.text-h2; text: "Привет, клавиатура"; }
        Words { x: 40px; y: 230px; font-size: Tokens.text-h2; text: "キーボードの光 半角"; }
    }
}

thread_local! {
    static ADAPTER: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
    static CLOCK_MS: Cell<u64> = const { Cell::new(0) };
    static HAS_PLATFORM: Cell<bool> = const { Cell::new(false) };
}

/// Every test begins here.
fn off_screen() {
    if !HAS_PLATFORM.replace(true) {
        slint::platform::set_platform(Box::new(OffScreen)).expect("first platform of the thread");
    }
}

struct OffScreen;

impl Platform for OffScreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        // The real window reuses its buffer, so only what changed is drawn.
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        ADAPTER.with(|a| *a.borrow_mut() = Some(adapter.clone()));
        Ok(adapter)
    }

    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(CLOCK_MS.get())
    }
}

/// The window of the component shown last, and its pixels.
struct Screen {
    adapter: Rc<MinimalSoftwareWindow>,
    pixels: Vec<PremultipliedRgbaColor>,
    size: (u32, u32),
}

impl Screen {
    fn show(component: &impl ComponentHandle, (w, h): (u32, u32), scale: f32) -> Self {
        component.show().unwrap();
        let adapter = ADAPTER.with(|a| a.borrow().clone().expect("a window was created"));
        adapter
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        let size = ((w as f32 * scale) as u32, (h as f32 * scale) as u32);
        adapter.set_size(PhysicalSize::new(size.0, size.1));
        let black = PremultipliedRgbaColor {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 255,
        };
        let mut screen = Self {
            adapter,
            pixels: vec![black; (size.0 * size.1) as usize],
            size,
        };
        screen.draw();
        screen
    }

    /// Draws what changed. False when nothing did.
    fn draw(&mut self) -> bool {
        CLOCK_MS.set(CLOCK_MS.get() + 400);
        slint::platform::update_timers_and_animations();
        let (pixels, width) = (&mut self.pixels, self.size.0 as usize);
        self.adapter.draw_if_needed(|r| {
            r.render(pixels, width);
        })
    }

    fn save(&mut self, name: &str) {
        self.draw();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target-shots/draw");
        std::fs::create_dir_all(&dir).unwrap();
        let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
        let mut encoder =
            png::Encoder::new(std::io::BufWriter::new(file), self.size.0, self.size.1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|p| [p.red, p.green, p.blue])
            .collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&rgb).unwrap();
    }
}

fn layout(name: &str) -> Layout {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../provider-wooting/layouts/wooting"
    );
    let json = std::fs::read_to_string(format!("{folder}/{name}.json")).unwrap();
    Layout::from_json(&json).unwrap()
}

fn rgb(hex: u32) -> Rgb {
    Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn wave(colors: &[u32]) -> Vec<Layer> {
    let mut spec = EffectSpec::default_for(EffectKind::Wave);
    if let EffectSpec::Wave { colors: c, .. } = &mut spec {
        *c = colors.iter().map(|c| rgb(*c)).collect();
    }
    vec![Layer::new(spec)]
}

fn gradient(colors: &[u32]) -> Vec<Layer> {
    let mut spec = EffectSpec::solid(Rgb::WHITE);
    if let EffectSpec::Static { colors: c, .. } = &mut spec {
        *c = colors.iter().map(|c| rgb(*c)).collect();
    }
    vec![Layer::new(spec)]
}

/// Looks like the mockup's presets.
fn looks() -> Vec<Vec<Layer>> {
    vec![
        wave(&[0xff6fb5, 0xffd1f0, 0x8fd3ff]),
        gradient(&[0xff3b00, 0xff8a00]),
        wave(&[0x00d5a0, 0x2a6bff, 0x9b5cff]),
        gradient(&[0xe5005a, 0xff6a3d, 0xffc53d]),
        wave(&[0x1f5bff, 0x8fe3ff, 0xffffff]),
        wave(&[0x0b6b2f, 0x35d13a, 0xc8ff5a]),
        vec![Layer::new(EffectSpec::default_for(EffectKind::Spectrum))],
        wave(&[0x301014, 0xff3b3b]),
        gradient(&[0xffffff]),
        gradient(&[0x000000]),
        wave(&[0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff]),
        gradient(&[0x3a0ca3, 0x4cc9f0]),
    ]
}

/// The colours of `layers` on `layout` at `ms`.
fn colors(layout: &Layout, layers: &[Layer], ms: u64) -> Vec<Rgb> {
    let grid = effects::KeyGrid::from_layout(layout);
    let mut comp = effects::Compositor::new(layers);
    let ctx = grid.ctx(Duration::from_millis(ms), Duration::from_millis(33), &[]);
    comp.render(&ctx).0.iter().copied().collect()
}

/// A stage with a board made the way a screen does it.
struct Hero {
    stage: Stage,
    screen: Screen,
    board: Board,
    layout: Layout,
    dark: bool,
}

impl Hero {
    fn new(layout: Layout, dark: bool, size: (u32, u32), scale: f32) -> Self {
        let stage = Stage::new().unwrap();
        stage.global::<Tokens>().set_dark(dark);
        let screen = Screen::show(&stage, size, scale);
        let view = (stage.get_px_width() as u32, stage.get_px_height() as u32);
        // Room for the title and the facts, and no key unit over 58 px.
        let [columns, rows] = layout.size;
        let unit = (58.0 * scale)
            .min((view.0 as f32 - 80.0 * scale) / (columns + 0.68))
            .min((view.1 as f32 - 240.0 * scale) / (rows + 0.83));
        let (place, _) = Place::stage(layout.size, view, view.1 as f32 / 2.0, unit);
        let board = Board::new(&layout, place, Style::stage(dark, scale));
        stage.set_board_x(place.x);
        stage.set_board_y(place.y);
        stage.set_board_unit(place.unit);
        let mut hero = Self {
            stage,
            screen,
            board,
            layout,
            dark,
        };
        hero.set_keys(&[]);
        hero
    }

    fn set_keys(&mut self, selected: &[KeyId]) {
        let keys = board_keys(&self.layout, selected, &BTreeMap::new()).into_iter();
        let keys: Vec<BoardKey> = keys
            .map(|k| BoardKey {
                x: k.x,
                y: k.y,
                w: k.w,
                h: k.h,
                name: k.name,
                selected: k.selected,
            })
            .collect();
        self.stage.set_keys(ModelRc::new(VecModel::from(keys)));
    }

    fn show(&mut self, colors: &[Rgb]) {
        self.stage.set_picture(self.board.draw(colors));
    }

    /// The worst contrast of the ink over all of the page, and of the soft text from its distance on.
    fn contrast(&self, colors: &[Rgb], board: &mut Board) -> [f32; 2] {
        let place = board.place();
        let picture = board.draw(colors).to_rgb8().unwrap();
        let tokens = self.stage.global::<Tokens>();
        let luminance = |[r, g, b]: [u8; 3]| {
            let lin = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.039_28 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
        };
        let table: std::collections::HashMap<[u8; 3], f32> = std::collections::HashMap::new();
        let table = RefCell::new(table);
        let of = |c: [u8; 3]| *table.borrow_mut().entry(c).or_insert_with(|| luminance(c));
        let text = [tokens.get_ink(), tokens.get_soft()]
            .map(|c| luminance([c.red(), c.green(), c.blue()]) + 0.05);
        let [w, h] = self.layout.size;
        let mut worst = [f32::MAX; 2];
        for (i, p) in picture.as_slice().iter().enumerate() {
            let (x, y) = (i as u32 % place.width, i as u32 / place.width);
            let (x, y) = place.to_units(x as f32 + 0.5, y as f32 + 0.5);
            // How far from the case with the strip under it.
            let (dx, dy) = (
                (-0.36 - x).max(x - w - 0.36).max(0.0),
                (-0.36 - y).max(y - h - 0.53).max(0.0),
            );
            let away = dx.hypot(dy);
            if away <= 0.0 {
                continue;
            }
            let page = of([p.r, p.g, p.b]) + 0.05;
            let ratio = text.map(|t| t.max(page) / t.min(page));
            worst[0] = worst[0].min(ratio[0]);
            if away >= SOFT_TEXT_FROM {
                worst[1] = worst[1].min(ratio[1]);
            }
        }
        worst
    }
}

#[test]
fn stage_shots() {
    off_screen();
    let small = (1100, 700);
    let boards = [
        ("60he", "60he-plus-ansi"),
        ("80he", "80he-iso"),
        ("full", "two-he-ansi"),
    ];
    // The colours the mockup's Candy has in its screenshots.
    let candy = &gradient(&[0xff9fd0, 0xf9d0f0, 0x90d4ff, 0xc8b0e8, 0xff70b5]);
    let rainbow = &looks()[10];
    for dark in [true, false] {
        let theme = if dark { "dark" } else { "light" };
        for (name, file) in boards {
            for (scale, percent) in [(1.0, 100), (1.5, 150)] {
                let mut hero = Hero::new(layout(file), dark, small, scale);
                let look = colors(&hero.layout, candy, 2000);
                hero.show(&look);
                hero.screen.save(&format!("board-{name}-{theme}-{percent}"));
            }
        }
        let mut hero = Hero::new(layout("60he-plus-ansi"), dark, small, 1.0);
        hero.show(&[]);
        hero.screen.save(&format!("look-off-{theme}"));
        let bright = colors(&hero.layout, rainbow, 0);
        hero.show(&bright);
        hero.screen.save(&format!("look-rainbow-{theme}"));
        let deep: Vec<Rgb> = bright
            .iter()
            .map(|c| Rgb::new(c.r / 6, c.g / 6, c.b / 6))
            .collect();
        hero.show(&deep);
        hero.screen.save(&format!("look-deep-{theme}"));

        hero.board.set_marks(Marks {
            selected: vec![
                KeyId::KeyW,
                KeyId::KeyA,
                KeyId::KeyS,
                KeyId::KeyD,
                KeyId::Enter,
                KeyId::SpaceLed(2),
                KeyId::SpaceLed(3),
            ],
            hovered: Some(KeyId::KeyG),
            focused: Some(KeyId::KeyK),
            ..Marks::default()
        });
        hero.show(&bright);
        hero.screen.save(&format!("marks-{theme}"));
        hero.show(&[]);
        hero.screen.save(&format!("marks-off-{theme}"));
        assert_eq!(hero.dark, dark);
    }
}

/// The keys of a board as they are labelled when the user has set them to something else.
#[test]
fn label_shots() {
    off_screen();
    let labels = |keys: &[(KeyId, &str)]| -> BTreeMap<KeyId, String> {
        keys.iter()
            .map(|&(id, text)| (id, text.to_owned()))
            .collect()
    };
    let common = [
        (KeyId::Escape, "`"),
        (KeyId::Digit1, "F1"),
        (KeyId::Digit2, "F12"),
        (KeyId::KeyQ, "Prev"),
        (KeyId::KeyW, "\u{2191}"),
        (KeyId::KeyE, "Next"),
        (KeyId::KeyR, "Vol+"),
        (KeyId::KeyT, "Media"),
        (KeyId::KeyY, "Mouse"),
        (KeyId::KeyU, "Combo"),
        (KeyId::KeyI, "PgUp"),
        (KeyId::KeyO, "Text"),
        (KeyId::KeyP, "Cycle"),
        (KeyId::CapsLock, "Ctrl"),
        (KeyId::KeyA, "\u{2190}"),
        (KeyId::KeyS, "\u{2193}"),
        (KeyId::KeyD, "\u{2192}"),
        (KeyId::KeyF, "Mode"),
        (KeyId::KeyG, "?"),
        (KeyId::KeyH, "Off"),
        (KeyId::KeyJ, "Shift"),
        (KeyId::KeyK, "Home"),
        (KeyId::KeyL, "Bri-"),
        (KeyId::Enter, "Space"),
    ];
    let lit = [1, 2, 4, 5].map(|n| (KeyId::SpaceLed(n), "Enter"));
    let split = [
        (KeyId::SpaceLeft, "Bksp"),
        (KeyId::Vendor1, "Lock"),
        (KeyId::SpaceRight, "Fn"),
    ];
    let boards = [
        ("60he", "60he-plus-ansi", lit.to_vec()),
        ("split", "60he-v2-ansi-split", split.to_vec()),
    ];
    for (name, file, bar) in &boards {
        for (dark, scale, percent) in [(true, 1.0, 100), (false, 1.5, 150)] {
            let theme = if dark { "dark" } else { "light" };
            let mut hero = Hero::new(layout(file), dark, (1100, 700), scale);
            let look = colors(
                &hero.layout,
                &gradient(&[0xff9fd0, 0x90d4ff, 0xff70b5]),
                2000,
            );
            hero.board.set_labels(&labels(&[&common[..], bar].concat()));
            hero.show(&look);
            hero.screen
                .save(&format!("labels-{name}-{theme}-{percent}"));
        }
    }
}

fn cards(dark: bool, scale: f32, framed: impl Fn(usize) -> Framing) -> (Vec<Cover>, Vec<Cover>) {
    let layout = layout("60he-plus-ansi");
    let size = |w: f32, h: f32| ((w * scale) as u32, (h * scale) as u32);
    let style = Style::card(dark, scale, 12.0);
    let looks = looks();
    let covers = looks.iter().enumerate();
    let covers = covers.map(|(i, l)| Cover::new(&layout, l, size(326.0, 178.0), framed(i), style));
    let strip = Style {
        radius: 8.0 * scale,
        ..style
    };
    let strip = looks
        .iter()
        .take(8)
        .map(|l| Cover::new(&layout, l, size(117.0, 60.0), Framing::Full, strip));
    (covers.collect(), strip.collect())
}

fn images(covers: &mut [Cover]) -> ModelRc<Image> {
    let images: Vec<Image> = covers.iter_mut().map(Cover::still).collect();
    ModelRc::new(VecModel::from(images))
}

#[test]
fn card_shots() {
    off_screen();
    for dark in [true, false] {
        for (scale, percent) in [(1.0, 100), (1.5, 150)] {
            let ui = Cards::new().unwrap();
            ui.global::<Tokens>().set_dark(dark);
            let mut screen = Screen::show(&ui, (1100, 900), scale);
            let (mut covers, mut strip) = cards(dark, scale, |i| match i % 4 {
                0 => Framing::CloseUp(Crop::TopLeft),
                1 => Framing::CloseUp(Crop::Letters),
                2 => Framing::CloseUp(Crop::BottomRight),
                _ => Framing::Full,
            });
            ui.set_covers(images(&mut covers));
            ui.set_strip(images(&mut strip));
            let theme = if dark { "dark" } else { "light" };
            screen.save(&format!("covers-{theme}-{percent}"));
            // Still covers asked again are the same images: nothing is drawn.
            for (i, c) in covers.iter_mut().enumerate() {
                ui.get_covers().set_row_data(i, c.still());
            }
            assert!(!screen.draw(), "a still cover costs nothing");
        }
    }
}

#[test]
fn letter_shots() {
    off_screen();
    let ui = Letters::new().unwrap();
    let mut screen = Screen::show(&ui, (700, 290), 1.0);
    screen.save("letters");
    // Both lines of characters the font lacks are drawn, by a font of the system.
    if cfg!(windows) {
        for y in [190usize, 230] {
            let lit = screen.pixels[y * 700..(y + 34) * 700]
                .iter()
                .filter(|p| p.red > 150)
                .count();
            assert!(lit > 400, "line at {y}: {lit}");
        }
    }
}

/// Text over the light keeps WCAG AA for looks chosen to break it, on the pixels as they are drawn.
#[test]
fn contrast() {
    off_screen();
    for dark in [true, false] {
        let mut worst = [f32::MAX; 2];
        for scale in [1.0, 1.5] {
            let hero = Hero::new(layout("60he-plus-ansi"), dark, (1100, 700), scale);
            let mut board = Board::new(&hero.layout, hero.board.place(), Style::stage(dark, scale));
            let n = hero.layout.keys.len();
            let mut tries: Vec<Vec<Rgb>> = [
                0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0x808080,
                0x400000, 0x000040, 0x202020, 0x000000,
            ]
            .iter()
            .map(|c| vec![rgb(*c); n])
            .collect();
            tries.extend(looks().iter().map(|l| colors(&hero.layout, l, 700)));
            for (i, look) in tries.iter().enumerate() {
                let got = hero.contrast(look, &mut board);
                assert!(
                    got[0] >= 4.5 && got[1] >= 4.5,
                    "dark {dark}, look {i}, x{scale}: ink {} soft {}",
                    got[0],
                    got[1]
                );
                worst = [worst[0].min(got[0]), worst[1].min(got[1])];
            }
        }
        eprintln!(
            "CONTRAST dark {dark}: ink {:.2}:1 anywhere, soft {:.2}:1 from {SOFT_TEXT_FROM} key away",
            worst[0], worst[1]
        );
    }
}

/// The pointer and the keys arrive in key units at a scale that is not 1.
#[test]
fn input() {
    off_screen();
    let mut hero = Hero::new(layout("60he-plus-ansi"), true, (1500, 1000), 1.5);
    hero.show(&[]);
    let seen: Rc<RefCell<Vec<(SharedString, f32, f32)>>> = Rc::default();
    let log = seen.clone();
    hero.stage
        .on_event(move |what, x, y| log.borrow_mut().push((what, x, y)));
    let place = hero.board.place();
    let at = |x: f32, y: f32| {
        let u = place.unit as f32;
        let left = (hero.stage.get_px_width() - place.width as i32) / 2;
        let top = (hero.stage.get_px_height() - place.height as i32) / 2;
        LogicalPosition::new(
            ((left + place.x) as f32 + x * u) / 1.5,
            62.0 + ((top + place.y) as f32 + y * u) / 1.5,
        )
    };
    let window = hero.stage.window();
    let button = PointerEventButton::Left;
    let (from, to) = (at(2.0, 1.5), at(4.0, 1.5));
    window.dispatch_event(WindowEvent::PointerMoved { position: from });
    window.dispatch_event(WindowEvent::PointerPressed {
        position: from,
        button,
    });
    window.dispatch_event(WindowEvent::PointerMoved { position: to });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: to,
        button,
    });
    let keys = |what: &str| -> Vec<Option<KeyId>> {
        let seen = seen.borrow();
        let of = seen.iter().filter(|e| e.0 == what);
        of.map(|e| hero.board.key_at(e.1, e.2)).collect()
    };
    assert_eq!(keys("down"), [Some(KeyId::KeyQ)]);
    assert_eq!(keys("drag").last(), Some(&Some(KeyId::KeyE)));
    assert_eq!(keys("up"), [Some(KeyId::KeyE)]);

    for key in [Key::RightArrow, Key::Return] {
        let text = SharedString::from(key);
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }
    let seen = seen.borrow();
    assert!(seen.iter().any(|e| e.0 == "arrow" && e.1 == 3.0));
    assert!(seen.iter().any(|e| e.0 == "activate"));
}

fn report(name: &str, mut ms: Vec<f64>, target: Option<f64>) {
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    let target = target.map_or(String::new(), |t| format!("  (target {t})"));
    eprintln!(
        "BENCH {name:<44} median {:6.2} ms  p95 {:6.2} ms{target}",
        at(0.5),
        at(0.95)
    );
}

fn time(mut step: impl FnMut(u64)) -> Vec<f64> {
    (0..170)
        .map(|i| {
            let t = Instant::now();
            step(i);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .skip(10)
        .collect()
}

#[test]
#[ignore = "timing: run alone, in release"]
fn bench() {
    off_screen();
    let rainbow = &looks()[10];
    for (size, scale) in [((1100, 700), 1.0), ((1920, 1080), 1.5)] {
        for file in ["60he-plus-ansi", "two-he-ansi"] {
            let t = Instant::now();
            let mut hero = Hero::new(layout(file), true, size, scale);
            let made = t.elapsed().as_secs_f64() * 1000.0;
            let place = hero.board.place();
            let frames: Vec<Vec<Rgb>> = (0..170)
                .map(|i| colors(&hero.layout, rainbow, i * 33))
                .collect();
            let name = format!("{}x{} x{scale} {file}", size.0, size.1);
            eprintln!(
                "      picture {}x{} px, unit {}, window and board made in {made:.1} ms",
                place.width, place.height, place.unit
            );
            let paint = time(|i| {
                hero.board.draw(&frames[i as usize]);
            });
            report(&format!("{name}: picture"), paint, None);
            let all = time(|i| {
                hero.show(&frames[i as usize]);
                assert!(hero.screen.draw());
            });
            report(&format!("{name}: whole"), all, (scale > 1.0).then_some(3.5));
        }
    }
    for scale in [1.0, 1.5] {
        let ui = Cards::new().unwrap();
        let mut screen = Screen::show(&ui, (1100, 900), scale);
        for (name, framing) in [
            ("close up", Framing::CloseUp(Crop::Letters)),
            ("full", Framing::Full),
        ] {
            let (mut covers, mut strip) = cards(true, scale, |_| framing);
            ui.set_strip(ModelRc::default());
            ui.set_covers(images(&mut covers));
            screen.draw();
            let model = ui.get_covers();
            let all = time(|i| {
                for (n, c) in covers.iter_mut().enumerate() {
                    model.set_row_data(n, c.frame(Duration::from_millis(i * 66)));
                }
                screen.draw();
            });
            report(&format!("12 covers x{scale}, {name}"), all, Some(9.0));
            ui.set_covers(ModelRc::default());
            ui.set_strip(images(&mut strip));
            screen.draw();
            let model = ui.get_strip();
            let all = time(|i| {
                for (n, c) in strip.iter_mut().enumerate() {
                    model.set_row_data(n, c.frame(Duration::from_millis(i * 66)));
                }
                screen.draw();
            });
            report(&format!("8 strip cards x{scale}"), all, None);
        }
    }
}
