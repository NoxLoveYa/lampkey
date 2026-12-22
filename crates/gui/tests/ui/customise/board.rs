//! Where things are in the window: the keys of the keyboard and the parts of the colours in the dock.

use gui::{MainWindow, Stage};
use led_core::KeyId;
use slint::ComponentHandle;

use crate::support::daemon::Ctx;

const BAR: f32 = 52.0;

struct Sizes {
    width: f32,
    height: f32,
    narrow: bool,
    low: bool,
}

/// The window, with the limits of `ui/tokens.slint`.
fn sizes(window: &MainWindow) -> Sizes {
    let size = window.window().size();
    let (width, height) = (size.width as f32, size.height as f32);
    Sizes {
        width,
        height,
        narrow: width <= 1000.0,
        low: height <= 640.0,
    }
}

/// The place of the keyboard in the window and the size of a key unit, in pixels.
pub fn board_place(c: &Ctx) -> (i32, i32, i32) {
    let stage = c.window.global::<Stage>();
    let s = sizes(&c.window);
    let (over, head, dock) = if s.low {
        (36.0, 64.0, 172.0)
    } else {
        (90.0, 80.0, 196.0)
    };
    let view = s.height - BAR - head - dock + over + 8.0;
    let picture = stage.get_picture().size();
    let left = ((s.width - picture.width as f32) / 2.0).floor();
    let top = ((view - picture.height as f32) / 2.0).floor() + stage.get_lower() as f32;
    (
        left as i32 + stage.get_board_x(),
        (BAR + head - over + top) as i32 + stage.get_board_y(),
        stage.get_board_unit(),
    )
}

/// The middle of a key in the window.
pub fn key_at(c: &Ctx, key: KeyId) -> (f32, f32) {
    let (left, top, unit) = board_place(c);
    let fake = c.fake.borrow();
    let mut keys = fake.layout.keys.iter();
    let [x, y, w, h] = keys.find(|k| k.id == key).expect("a key of the board").rect;
    (
        left as f32 + (x + w / 2.0) * unit as f32,
        top as f32 + (y + h / 2.0) * unit as f32,
    )
}

/// A part of the middle column of Customise.
pub enum ColourPart {
    Swatch {
        i: usize,
        of: usize,
    },
    Plus {
        of: usize,
    },
    /// A ready-made blend.
    Blend(usize),
    /// A place in the field of shades, 0 to 1 from its top left corner.
    Shade {
        x: f32,
        y: f32,
    },
    /// A place on the hue slider.
    Hue(f32),
    Code,
    /// The bin beside the code.
    Remove,
    /// The tools of a painted layer.
    Tool(usize),
}

impl ColourPart {
    /// The middle of the part; `open` tells whether the colour editor is there.
    pub fn at(&self, window: &MainWindow, open: bool) -> (f32, f32) {
        let s = sizes(window);
        let (gutter, first, third, gap) = if s.narrow {
            (32.0, 136.0, 268.0, 20.0)
        } else {
            (40.0, 164.0, 316.0, 36.0)
        };
        let (dock, pad) = if s.low { (172.0, 14.0) } else { (196.0, 20.0) };
        let left = gutter + first + gap;
        let top = s.height - dock + pad;
        let width = s.width - 2.0 * gutter - first - third - 2.0 * gap;
        let (side, between) = if s.narrow {
            (148.0, 12.0)
        } else {
            (176.0, 16.0)
        };
        let editor = top + if s.low { 46.0 } else { 48.0 };
        let field = (width - side - between, if s.low { 94.0 } else { 104.0 });
        match *self {
            Self::Swatch { i, of } => swatch(i, of, of < 16, open, s.low, (left, top, width)),
            Self::Plus { of } => {
                let (x, y) = swatch(of - 1, of, true, open, s.low, (left, top, width));
                let _ = x;
                (left + width - 10.0, y)
            }
            Self::Blend(i) => (left + 30.0 + i as f32 * 60.0, s.height - pad - 16.0),
            Self::Shade { x, y } => (left + x * field.0, editor + y * field.1),
            Self::Hue(x) => (left + width - side + x * side, editor + 11.0),
            Self::Code => (left + width - side + 40.0, editor + 40.0),
            Self::Remove => (left + width - 16.0, editor + 40.0),
            Self::Tool(i) => {
                let each = (third - 16.0) / 5.0;
                (
                    s.width - gutter - third + i as f32 * (each + 4.0) + each / 2.0,
                    top + 24.0,
                )
            }
        }
    }
}

/// The middle of colour `i` of `of`.
fn swatch(
    i: usize,
    of: usize,
    plus: bool,
    open: bool,
    low: bool,
    (left, top, width): (f32, f32, f32),
) -> (f32, f32) {
    if !open && of > 8 {
        let step = (width + 6.0) / 8.0;
        let tall = if low { 25.0 } else { 27.0 };
        let x = left + (i % 8) as f32 * step + (step - 6.0) / 2.0;
        return (x, top + 26.0 + (i / 8) as f32 * (tall + 6.0) + tall / 2.0);
    }
    let (gap, tall, top) = match (open, low) {
        (true, _) => (4.0, 32.0, top),
        (false, true) => (6.0, 46.0, top + 26.0),
        (false, false) => (6.0, 52.0, top + 26.0),
    };
    let side = if open { 40.0 } else { tall };
    let shared = width - if plus { side + gap } else { 0.0 } - (of - 1) as f32 * gap;
    let each = if of == 1 {
        shared.min(180.0)
    } else {
        shared / of as f32
    };
    (
        left + i as f32 * (each + gap) + each / 2.0,
        top + tall / 2.0,
    )
}
