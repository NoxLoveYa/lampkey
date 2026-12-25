//! What the tests of the window share: a Slint platform with the software renderer and no OS window, so nothing is
//! shown, focused or clicked on the desktop, a clock of its own for every test, input, and pictures in
//! `crates/gui/target-shots`. Each test runs on a thread of its own and so has its own platform: open a window with
//! [`daemon::Ctx`], which has a stand-in for the daemon, with [`open_window`], or
//! with [`open_other`] when it is not the main one.

pub mod catalog;
pub mod daemon;
pub mod spoken;

use std::{
    cell::{Cell, RefCell},
    io,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use gui::{
    CardMenu, Frame, MainWindow, MenuRow, Nav, ReadYours, Screen, Shell, Tokens, Yours, app::Tag,
    host::Host,
};
use led_core::ipc::Request;
use slint::{
    ComponentHandle, LogicalPosition, Model as _, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    SharedString,
    platform::{
        Key, Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType},
    },
};

/// The size the design is drawn at. The smallest window is 900 x 600.
pub const WIDTH: u32 = 1100;
pub const HEIGHT: u32 = 700;

thread_local! {
    static ADAPTER: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
    static CLOCK_MS: Cell<u64> = const { Cell::new(0) };
    static HAS_PLATFORM: Cell<bool> = const { Cell::new(false) };
}

struct OffScreen;

impl Platform for OffScreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let adapter = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        ADAPTER.with(|a| *a.borrow_mut() = Some(adapter.clone()));
        Ok(adapter)
    }

    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(now_ms())
    }
}

/// The platform of this thread.
fn start_platform() {
    if !HAS_PLATFORM.replace(true) {
        slint::platform::set_platform(Box::new(OffScreen)).expect("first platform of the thread");
    }
}

/// A new main window of [`WIDTH`] x [`HEIGHT`] with our own frame.
pub fn open_window() -> MainWindow {
    start_platform();
    let window = MainWindow::new().unwrap();
    window.global::<Frame>().set_custom(true);
    window.show().unwrap();
    resize(WIDTH, HEIGHT);
    window
}

/// Another window than the main one, `width` x `height` large.
pub fn open_other<T: ComponentHandle>(
    new: impl FnOnce() -> Result<T, PlatformError>,
    width: u32,
    height: u32,
) -> T {
    start_platform();
    let window = new().unwrap();
    window.show().unwrap();
    resize(width, height);
    window
}

/// The size in physical pixels.
pub fn resize(width: u32, height: u32) {
    adapter().set_size(PhysicalSize::new(width, height));
}

/// 1.5 is 150 % in the settings of Windows. The size in logical pixels stays.
pub fn set_scale(scale: f32) {
    let adapter = adapter();
    let size = adapter.size().to_logical(adapter.window().scale_factor());
    adapter
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    adapter.set_size(size.to_physical(scale));
}

fn adapter() -> Rc<MinimalSoftwareWindow> {
    ADAPTER.with(|a| a.borrow().clone().expect("a window was created"))
}

// ---- Time ----

pub fn now_ms() -> u64 {
    CLOCK_MS.get()
}

/// Moves the clock; what was due runs at the next [`settle`].
pub fn advance(ms: u64) {
    CLOCK_MS.set(CLOCK_MS.get() + ms);
}

/// Runs timers and animations (all well under a second) to their end: 800 ms in steps of 50. Draws first, as the real
/// window does: layout and what hangs on it (sizes, the first focus) run on a draw.
pub fn settle() {
    render();
    for _ in 0..16 {
        advance(50);
        slint::platform::update_timers_and_animations();
    }
}

// ---- Pictures ----

/// Draws the window. Layout, and what depends on it, runs on a draw.
pub fn render() -> SharedPixelBuffer<Rgb8Pixel> {
    let adapter = adapter();
    adapter.window().request_redraw();
    let size = adapter.size();
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(size.width, size.height);
    let drew = adapter.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), size.width as usize);
    });
    assert!(drew, "nothing was drawn");
    buffer
}

/// Draws only what changed, into a buffer kept from frame to frame, as the real window does. False when nothing did.
/// The first call draws all of it.
pub fn redraw_into(pixels: &mut [PremultipliedRgbaColor]) -> bool {
    let width = adapter().size().width as usize;
    adapter().draw_if_needed(|renderer| {
        renderer.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer);
        renderer.render(pixels, width);
    })
}

/// Writes the window to `target-shots/<name>.png`.
pub fn shot(name: &str) {
    // The first draw lays the window out; the pictures of the right size come after it.
    settle();
    settle();
    let buffer = render();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target-shots");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(io::BufWriter::new(file), buffer.width(), buffer.height());
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(buffer.as_bytes()).unwrap();
}

pub fn set_dark(window: &MainWindow, dark: bool) {
    window.global::<Tokens<'_>>().set_dark(dark);
}

/// `<name>-dark.png` and `<name>-light.png`.
pub fn shot_both(name: &str, window: &MainWindow) {
    shot(&format!("{name}-dark"));
    set_dark(window, false);
    shot(&format!("{name}-light"));
    set_dark(window, true);
    settle();
}

// ---- Input, in logical pixels ----

pub fn move_to(window: &impl ComponentHandle, x: f32, y: f32) {
    window.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
    settle();
}

pub fn click(window: &impl ComponentHandle, at: (f32, f32)) {
    drag(window, at, at);
    settle();
}

/// Turns the wheel over the page: `y` below zero goes down it.
pub fn wheel(window: &impl ComponentHandle, y: f32) {
    window
        .window()
        .dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(500.0, 500.0),
            delta_x: 0.0,
            delta_y: y,
        });
    settle();
}

/// Presses at `from`, moves in eight steps to `to` and lets go.
pub fn drag(window: &impl ComponentHandle, from: (f32, f32), to: (f32, f32)) {
    let at = |(x, y): (f32, f32)| LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    let w = window.window();
    w.dispatch_event(WindowEvent::PointerMoved { position: at(from) });
    w.dispatch_event(WindowEvent::PointerPressed {
        position: at(from),
        button,
    });
    if from != to {
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let p = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            w.dispatch_event(WindowEvent::PointerMoved { position: at(p) });
        }
    }
    w.dispatch_event(WindowEvent::PointerReleased {
        position: at(to),
        button,
    });
}

pub fn key(k: Key) -> SharedString {
    SharedString::from(k)
}

pub fn press_text(window: &impl ComponentHandle, text: &str) {
    let w = window.window();
    w.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    w.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    settle();
}

pub fn press_key(window: &impl ComponentHandle, k: Key) {
    press_text(window, &key(k));
}

pub fn press_with(window: &MainWindow, modifier: Key, text: &str) {
    let w = window.window();
    let modifier = key(modifier);
    w.dispatch_event(WindowEvent::KeyPressed {
        text: modifier.clone(),
    });
    press_text(window, text);
    w.dispatch_event(WindowEvent::KeyReleased { text: modifier });
}

pub fn ctrl(window: &MainWindow, text: &str) {
    press_with(window, Key::Control, text);
}

pub fn press_alt(window: &MainWindow, text: &str) {
    press_with(window, Key::Alt, text);
}

// ---- The menu of a card ----

pub fn right_click(window: &MainWindow, (x, y): (f32, f32)) {
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Right;
    let w = window.window();
    w.dispatch_event(WindowEvent::PointerMoved { position });
    w.dispatch_event(WindowEvent::PointerPressed { position, button });
    settle();
    w.dispatch_event(WindowEvent::PointerReleased { position, button });
    settle();
}

/// The card whose menu is open, by its place.
pub fn menu_of(window: &MainWindow) -> Option<i32> {
    let menu = window.global::<CardMenu<'_>>();
    menu.get_showing().then(|| menu.get_index())
}

pub fn menu_rows(window: &MainWindow) -> Vec<MenuRow> {
    window.global::<CardMenu<'_>>().get_rows().iter().collect()
}

pub fn menu_texts(window: &MainWindow) -> Vec<String> {
    let rows = menu_rows(window).into_iter();
    rows.map(|row| row.text.to_string()).collect()
}

/// Goes to a row of the open menu with the arrow keys and takes it.
pub fn choose(window: &MainWindow, text: &str) {
    assert!(menu_of(window).is_some(), "no menu is open");
    let rows = menu_rows(window);
    let at = rows.iter().position(|row| row.text == text);
    let at = at.unwrap_or_else(|| panic!("no row {text}: {:?}", menu_texts(window)));
    assert!(!rows[at].disabled, "{text}: {}", rows[at].tip);
    for _ in rows[..at].iter().filter(|row| !row.disabled) {
        press_key(window, Key::DownArrow);
    }
    press_key(window, Key::Return);
    assert_eq!(menu_of(window), None, "it closes");
}

// ---- The shell ----

pub fn shell(window: &MainWindow) -> Shell<'_> {
    window.global()
}

pub fn nav(window: &MainWindow) -> Nav<'_> {
    window.global()
}

pub fn go(window: &MainWindow, screen: Screen) {
    nav(window).invoke_go(screen);
}

/// The error on screen, or nothing.
pub fn error(window: &MainWindow) -> SharedString {
    let shell = shell(window);
    if shell.get_toast_open() && shell.get_toast_error() {
        shell.get_toast_text()
    } else {
        SharedString::new()
    }
}

/// An error has no button to close it: it leaves by itself.
pub fn expire_error(window: &MainWindow) {
    assert!(!error(window).is_empty());
    // The test may have let up to 2 s pass since.
    advance(5_900);
    slint::platform::update_timers_and_animations();
    assert!(!error(window).is_empty(), "still there after 6 s");
    advance(3_100);
    slint::platform::update_timers_and_animations();
    assert!(error(window).is_empty(), "gone after 9 s");
}

// ---- The rest of the world ----

/// What the window asked the daemon.
pub type Sent = Rc<RefCell<Vec<(Request, Tag)>>>;

/// For `App::new`: writes the requests to `sent`.
pub fn recorder(sent: &Sent) -> Rc<dyn Fn(Request, Tag)> {
    let sent = sent.clone();
    Rc::new(move |request, tag| sent.borrow_mut().push((request, tag)))
}

/// The computer. File dialogs answer what the test set, once; nothing else opens.
pub struct StubHost {
    pub pick: RefCell<Option<PathBuf>>,
    pub picks: Cell<usize>,
    pub save_to: RefCell<Option<PathBuf>>,
    /// The file names the save dialog was asked to suggest.
    pub suggested: RefCell<Vec<String>>,
    pub reduced_motion: Cell<bool>,
    /// Set by the timing of `bench`: the clock then also counts the real time since then.
    pub tick_began: Cell<Option<Instant>>,
    pub autostart: Cell<bool>,
    pub opened: RefCell<Vec<PathBuf>>,
    pub links: RefCell<Vec<String>>,
    /// The clipboard; `None` until something was copied.
    pub copied: RefCell<Option<String>>,
    /// Another program holds the clipboard.
    pub clipboard_busy: Cell<bool>,
    /// The files shown in their folder.
    pub files_shown: RefCell<Vec<PathBuf>>,
    pub dir: tempfile::TempDir,
    /// `Some`: the presets folder is not read at once, the test runs the readings kept here.
    pub reads: RefCell<Option<Vec<(u64, ReadYours)>>>,
}

impl Default for StubHost {
    fn default() -> Self {
        Self {
            pick: RefCell::default(),
            picks: Cell::default(),
            save_to: RefCell::default(),
            suggested: RefCell::default(),
            reduced_motion: Cell::default(),
            tick_began: Cell::default(),
            autostart: Cell::default(),
            opened: RefCell::default(),
            links: RefCell::default(),
            copied: RefCell::default(),
            clipboard_busy: Cell::default(),
            files_shown: RefCell::default(),
            dir: tempfile::tempdir().unwrap(),
            reads: RefCell::default(),
        }
    }
}

impl StubHost {
    /// The folder of the user's own presets.
    pub fn presets(&self) -> PathBuf {
        self.dir.path().join("presets")
    }
}

impl Host for StubHost {
    fn pick_open(&self) -> Option<PathBuf> {
        self.picks.set(self.picks.get() + 1);
        self.pick.borrow_mut().take()
    }
    fn pick_save(&self, name: &str) -> Option<PathBuf> {
        self.suggested.borrow_mut().push(name.to_owned());
        self.save_to.borrow_mut().take()
    }
    fn open_folder(&self, dir: &Path) -> io::Result<()> {
        self.opened.borrow_mut().push(dir.to_path_buf());
        Ok(())
    }
    fn data_dir(&self) -> Option<PathBuf> {
        // The drafts and the preset in use are real files: each test has its own.
        Some(self.dir.path().join("data"))
    }
    fn presets_dir(&self) -> Option<PathBuf> {
        Some(self.presets())
    }
    fn read_presets(&self, reading: u64, read: ReadYours) -> Option<Yours> {
        match self.reads.borrow_mut().as_mut() {
            Some(reads) => {
                reads.push((reading, read));
                None
            }
            None => Some(read()),
        }
    }
    fn copy_text(&self, text: &str) -> io::Result<()> {
        if self.clipboard_busy.get() {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        self.copied.replace(Some(text.to_owned()));
        Ok(())
    }
    fn show_file(&self, file: &Path) -> io::Result<()> {
        self.files_shown.borrow_mut().push(file.to_path_buf());
        Ok(())
    }
    fn open_url(&self, url: &str) -> io::Result<()> {
        self.links.borrow_mut().push(url.to_owned());
        Ok(())
    }
    fn autostart(&self) -> Option<bool> {
        Some(self.autostart.get())
    }
    fn set_autostart(&self, on: bool) -> io::Result<()> {
        self.autostart.set(on);
        Ok(())
    }
    fn reduced_motion(&self) -> bool {
        self.reduced_motion.get()
    }
    fn monotonic_ms(&self) -> u64 {
        let spent = self
            .tick_began
            .get()
            .map(|t| t.elapsed().as_millis() as u64);
        now_ms() + spent.unwrap_or(0)
    }
}
