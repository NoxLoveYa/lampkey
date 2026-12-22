//! The stage: the keyboard in the middle of a screen. The daemon's layout and colours of the keyboard in use arrive
//! here, and what the area of the screen asks for ([`StageView`]) is drawn here and nowhere else. A screen without
//! a stage costs nothing.

use std::{collections::BTreeMap, rc::Rc, time::Duration};

use led_core::{DeviceId, Frame, KeyId, Layer, Layout, Rgb, ipc::Request};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{App, Tag, area, area::on};
use crate::{
    BoardKey, MainWindow, Screen, Stage,
    draw::{Board, Marks, Place, Style, board_keys},
    geometry::{self, Dir},
    sample, thumbs,
};

/// What the keyboard of the stage shows.
#[derive(Debug, Clone, Default, PartialEq)]
#[allow(dead_code, reason = "the screen parts use what F1 does not yet")]
pub(crate) enum Source {
    /// Nothing: the screen has no stage.
    #[default]
    Off,
    /// The keyboard in use as it is lit now (the daemon's frames). The sample keyboard, dark, when there is none.
    Live,
    /// A lighting played in this window, on any layout: a preset. The keyboard itself is not touched.
    Layers {
        layout: Rc<Layout>,
        layers: Vec<Layer>,
    },
    /// Colours that stay, one per key of the layout; none: a dark keyboard.
    Colors {
        layout: Rc<Layout>,
        colors: Vec<Rgb>,
    },
}

/// What a screen wants on its stage. The area's [`area::Area::stage`] answers it whenever [`App::refresh_stage`]
/// asks.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct StageView {
    pub source: Source,
    /// Keys with the ring of the selection.
    pub selected: Vec<KeyId>,
    /// These keys keep their light, the others are dimmed.
    pub bright: Option<Vec<KeyId>>,
    /// The keys take the pointer and the keyboard cursor: [`area::Area::stage_input`].
    pub interactive: bool,
    /// The picture stands still.
    pub paused: bool,
    /// The pointer and the cursor ring one light of a space bar: what they do there is to that light alone.
    pub one_light: bool,
    /// For assistive technology; "Keyboard" when empty.
    pub name: String,
}

impl StageView {
    /// The keyboard in use, to look at.
    pub(crate) fn live() -> Self {
        Self {
            source: Source::Live,
            ..Self::default()
        }
    }
}

/// What the pointer or the keyboard does on an interactive stage. `at` is in key units.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code, reason = "read by the screen parts")]
pub(crate) enum StageInput {
    Down {
        at: (f32, f32),
        key: Option<KeyId>,
        shift: bool,
        ctrl: bool,
    },
    Move {
        at: (f32, f32),
        key: Option<KeyId>,
        pressed: bool,
    },
    Up {
        at: (f32, f32),
    },
    Leave,
    /// The keyboard cursor came to a key.
    Cursor(KeyId),
    /// Space or Enter on the cursor, or assistive technology presses a key: what a click on it does.
    Act(KeyId),
}

/// The view of a screen in physical pixels: `over` of its height lie above the free area, `under` below it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Room {
    screen: Screen,
    width: u32,
    height: u32,
    over: u32,
    under: u32,
}

/// The board drawn now and what it was made for.
struct Drawn {
    layout: Rc<Layout>,
    room: Room,
    style: Style,
    board: Board,
}

#[derive(Default)]
pub(crate) struct StageState {
    view: StageView,
    room: Option<Room>,
    drawn: Option<Drawn>,
    /// Plays `Source::Layers`, from this time of the clock on.
    player: Option<(thumbs::Player, Duration)>,
    hovered: Option<KeyId>,
    cursor: Option<KeyId>,
    /// The focus is on the stage and came from the keyboard.
    ring: bool,
    /// The keys told to assistive technology belong to this layout and selection.
    told: Option<(Rc<Layout>, Vec<KeyId>)>,
    /// What the area would answer.
    #[cfg(test)]
    pub(super) instead: Option<StageView>,
}

impl StageState {
    pub(super) fn shows_live(&self) -> bool {
        self.view.source == Source::Live
    }

    #[cfg(test)]
    pub(super) fn cursor(&self) -> Option<KeyId> {
        self.cursor
    }
}

/// A dimmed key keeps this much of its light.
const DIM: f32 = 0.16;
/// Pixels from the keyboard to the sides of the window, and above and below it together.
const SIDE: f32 = 28.0;
const SIDE_NARROW: f32 = 24.0;
const ABOVE_AND_BELOW: f32 = 20.0;
/// The case is this much larger than the keys, in key units.
const CASE: [f32; 2] = [0.68, 0.86];

/// The size of a key unit in physical pixels (DESIGN.md, section 3). `free` is the area between head and dock,
/// `window` the logical size of the window.
pub(crate) fn key_unit(
    [columns, rows]: [f32; 2],
    free: (f32, f32),
    window: (f32, f32),
    scale: f32,
) -> f32 {
    let cap = if window.1 > 760.0 { 84.0 } else { 60.0 };
    let side = if window.0 <= 1000.0 {
        SIDE_NARROW
    } else {
        SIDE
    };
    ((free.0 - 2.0 * side * scale) / (columns + CASE[0]))
        .min((free.1 - ABOVE_AND_BELOW * scale) / (rows + CASE[1]))
        .min(cap * scale)
        .floor()
        .max(1.0)
}

pub fn to_color(c: Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(c.r, c.g, c.b)
}

pub fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// `colors` with all but the `bright` keys dimmed.
fn dimmed(layout: &Layout, mut colors: Vec<Rgb>, bright: &[KeyId]) -> Vec<Rgb> {
    let less = |v: u8| (f32::from(v) * DIM).round() as u8;
    for (key, c) in layout.keys.iter().zip(&mut colors) {
        if !bright.contains(&key.id) {
            *c = Rgb::new(less(c.r), less(c.g), less(c.b));
        }
    }
    colors
}

/// Answers the callbacks of the `Stage` global.
pub(super) fn wire(app: &App, window: &MainWindow) {
    let stage = window.global::<Stage<'_>>();
    on!(app, stage, on_resized, |a, screen, w, h, over, under| {
        let px = |v: i32| v.max(0) as u32;
        a.stage_resized(Room {
            screen,
            width: px(w),
            height: px(h),
            over: px(over),
            under: px(under),
        });
    });
    on!(app, stage, on_ring_changed, |a, on| {
        a.stage_ringed(on);
    });
    on!(app, stage, on_pointer_down, |a, x, y, shift, ctrl| {
        let key = a.stage_key((x, y));
        a.stage_input(StageInput::Down {
            at: (x, y),
            key,
            shift,
            ctrl,
        });
    });
    on!(app, stage, on_pointer_move, |a, x, y, pressed| {
        let key = a.stage_key((x, y));
        a.stage_hovered(key);
        a.stage_input(StageInput::Move {
            at: (x, y),
            key,
            pressed,
        });
    });
    on!(app, stage, on_pointer_up, |a, x, y| a
        .stage_input(StageInput::Up { at: (x, y) }));
    on!(app, stage, on_pointer_leave, |a| {
        a.stage_hovered(None);
        a.stage_input(StageInput::Leave);
    });
    on!(app, stage, on_arrow, |a, dir| a.stage_arrow(dir));
    on!(app, stage, on_activate, |a| {
        let cursor = a.stage.borrow().cursor;
        if let Some(key) = cursor {
            a.stage_input(StageInput::Act(key));
        }
    });
    on!(app, stage, on_key_activated, |a, i| {
        let key = a
            .stage
            .borrow()
            .told
            .as_ref()
            .and_then(|(layout, _)| layout.keys.get(usize::try_from(i).ok()?).map(|k| k.id));
        if let Some(key) = key {
            a.stage_input(StageInput::Act(key));
        }
    });
}

impl App {
    // ---- The keyboard in use ----

    /// No keyboard to show: the layout and its colours go.
    pub(crate) fn show_no_keyboard(&self) {
        self.show_placeholder_keys();
        {
            let mut s = self.state.borrow_mut();
            s.layout = None;
            s.frame = None;
            s.selection.clear();
            s.cursor = None;
            s.paint.stroke = None;
        }
        self.layout_changed();
    }

    /// Everything drawn on the keyboard in use follows its layout.
    fn layout_changed(&self) {
        self.state.borrow_mut().anim.reset();
        self.refresh_stage();
        self.redraw_covers();
        self.tell(|area| area.layout_changed(self));
    }

    /// Other colours on the keyboard in use, or another selection.
    pub(crate) fn frame_changed(&self) {
        self.refresh_keys();
        self.draw_stage();
    }

    pub(crate) fn layout_arrived(&self, device: &DeviceId, layout: Layout) {
        {
            let mut s = self.state.borrow_mut();
            if s.selected.as_ref() != Some(device) {
                return;
            }
            // New layout, new key order: the old colors mean nothing.
            s.frame = Some(Frame::for_layout(&layout, Rgb::BLACK));
            s.selection.retain_in(&layout);
            s.cursor = None;
            s.paint.stroke = None;
            let [w, h] = layout.size;
            s.layout = Some(layout);
            drop(s);
            self.with_model(|m| {
                m.set_layout_w(w);
                m.set_layout_h(h);
                m.set_has_keyboard(true);
            });
        }
        self.layout_changed();
        self.frame_changed();
        self.request_frame(device);
    }

    pub(crate) fn request_frame(&self, device: &DeviceId) {
        let paint_gen = self.state.borrow().paint_gen;
        self.send(
            Request::GetFrame {
                device: device.clone(),
            },
            Tag::Frame(device.clone(), paint_gen),
        );
    }

    /// Counts local paints: a `GetFrame` answer older than the last paint would draw over it.
    #[doc(hidden)]
    pub fn paint_gen(&self) -> u64 {
        self.state.borrow().paint_gen
    }

    /// `paint_gen` is the paint count when the frame was asked for; a later paint makes the answer stale.
    pub(crate) fn frame_arrived(&self, device: &DeviceId, paint_gen: u64, frame: Frame) {
        {
            let mut s = self.state.borrow_mut();
            let fits = s.layout.as_ref().is_some_and(|l| frame.fits(l));
            if s.selected.as_ref() != Some(device) || !fits || s.paint_gen != paint_gen {
                return;
            }
            s.frame = Some(frame);
        }
        self.frame_changed();
    }

    // ---- The stage of the screen ----

    /// Asks the area of the screen what its stage shows and draws it. Call it when the answer changes.
    pub(crate) fn refresh_stage(&self) {
        let screen = self.state.borrow().screen;
        let view = area::of(screen).stage(self, screen);
        #[cfg(test)]
        let view = self.stage.borrow().instead.clone().unwrap_or(view);
        {
            let mut stage = self.stage.borrow_mut();
            if stage.view.source != view.source {
                stage.player = match &view.source {
                    Source::Layers { layout, layers } if thumbs::moves(layers) => {
                        // It begins with its still picture.
                        let start = self.clock.get().saturating_sub(thumbs::STILL);
                        Some((thumbs::Player::new(layout, layers), start))
                    }
                    _ => None,
                };
            }
            if !view.interactive {
                stage.hovered = None;
                stage.cursor = None;
            }
            stage.view = view;
        }
        self.update_preview_subscription();
        self.draw_stage();
        self.update_motion();
    }

    /// The stage plays something of its own, so it needs the timer.
    pub(super) fn stage_moves(&self) -> bool {
        let stage = self.stage.borrow();
        let on_screen = stage
            .room
            .is_some_and(|r| r.screen == self.state.borrow().screen);
        on_screen && stage.player.is_some() && !stage.view.paused
    }

    /// One tick of the timer, `passed` after the last one.
    pub(super) fn tick_stage(&self, passed: Duration) {
        if self.stage_moves() {
            self.draw_stage();
        } else if let Some((_, start)) = &mut self.stage.borrow_mut().player {
            // It goes on where it was.
            *start += passed;
        }
    }

    fn stage_resized(&self, room: Room) {
        {
            let mut stage = self.stage.borrow_mut();
            // The stage of another screen begins without the focus; the one that is gone could not tell.
            if stage.room.is_some_and(|r| r.screen != room.screen) {
                stage.ring = false;
                stage.cursor = None;
            }
            stage.room = Some(room);
        }
        self.refresh_stage();
    }

    /// Draws the stage as it is now. Nothing happens without one on screen.
    pub(crate) fn draw_stage(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let mut guard = self.stage.borrow_mut();
        let stage = &mut *guard;
        // Under a dialog the picture rests, except to take the colours of another theme.
        let dark = window.global::<crate::Tokens<'_>>().get_dark();
        let rests = state.shell.veiled && stage.drawn.as_ref().is_none_or(|d| d.style.dark == dark);
        if !state.window_visible || rests {
            return;
        }
        let Some(room) = stage
            .room
            .filter(|r| r.screen == state.screen && r.width > 0 && r.height > 0)
        else {
            return;
        };
        let elapsed = |start: Duration| self.clock.get().saturating_sub(start);
        // The layout, unless it is the one drawn already, and the colours.
        let same = |layout: &Layout| {
            let drawn = stage.drawn.as_ref().map(|d| &d.layout);
            drawn.filter(|d| ***d == *layout).cloned()
        };
        let (layout, colors) = match &stage.view.source {
            Source::Off => return,
            Source::Live => match &state.layout {
                Some(layout) => {
                    let still = state.draft.as_ref().filter(|_| state.shell.reduced_motion);
                    let colors = match (still, &state.frame) {
                        // The keyboard moves, its picture must not.
                        (Some(draft), _) => thumbs::still(layout, &draft.profile().layers),
                        (None, Some(frame)) => frame.to_vec(),
                        (None, None) => Vec::new(),
                    };
                    let layout = same(layout).unwrap_or_else(|| Rc::new(layout.clone()));
                    (layout, colors)
                }
                None => {
                    let sample = sample::ansi_60(false);
                    (same(&sample).unwrap_or_else(|| Rc::new(sample)), Vec::new())
                }
            },
            Source::Colors { layout, colors } => (layout.clone(), colors.clone()),
            Source::Layers { layout, layers } => {
                let colors = match &mut stage.player {
                    Some((player, start)) if !state.shell.reduced_motion => {
                        player.colors_at(elapsed(*start))
                    }
                    _ => thumbs::still(layout, layers),
                };
                (layout.clone(), colors)
            }
        };
        let colors = match &stage.view.bright {
            Some(bright) => dimmed(&layout, colors, bright),
            None => colors,
        };

        let scale = window.window().scale_factor();
        let global = window.global::<Stage<'_>>();
        let style = Style::stage(dark, scale);
        let fits = |d: &Drawn| d.room == room && d.style == style && d.layout == layout;
        if !stage.drawn.as_ref().is_some_and(fits) {
            let size = window.window().size().to_logical(scale);
            let free = (
                room.width as f32,
                room.height.saturating_sub(room.over + room.under) as f32,
            );
            let unit = key_unit(layout.size, free, (size.width, size.height), scale);
            let middle = room.over as f32 + free.1 / 2.0;
            let (place, lower) = Place::stage(layout.size, (room.width, room.height), middle, unit);
            global.set_board_x(place.x);
            global.set_board_y(place.y);
            global.set_board_unit(place.unit);
            global.set_lower(lower);
            global.set_columns(layout.size[0]);
            global.set_rows(layout.size[1]);
            stage.drawn = Some(Drawn {
                board: Board::new(&layout, place, style),
                layout: layout.clone(),
                room,
                style,
            });
        }
        let told = stage.told.as_ref();
        if !told.is_some_and(|(l, keys)| *l == layout && *keys == stage.view.selected) {
            let rows: Vec<BoardKey> = board_keys(&layout, &stage.view.selected);
            global.set_keys(ModelRc::new(VecModel::from(rows)));
            stage.told = Some((layout, stage.view.selected.clone()));
        }
        let name = match stage.view.name.as_str() {
            "" => "Keyboard",
            name => name,
        };
        global.set_name(name.into());
        global.set_interactive(stage.view.interactive);
        if let Some(drawn) = &mut stage.drawn {
            drawn.board.set_marks(Marks {
                selected: stage.view.selected.clone(),
                hovered: stage.hovered,
                focused: stage.cursor.filter(|_| stage.ring),
                // Only a picture of the keyboard itself shows what is held on it.
                down: match stage.view.source {
                    Source::Live => state.down.iter().copied().collect(),
                    _ => Vec::new(),
                },
                one_light: stage.view.one_light,
            });
            global.set_picture(drawn.board.draw(&colors));
        }
    }

    pub(super) fn stage_key(&self, at: (f32, f32)) -> Option<KeyId> {
        let stage = self.stage.borrow();
        stage.drawn.as_ref()?.board.key_at(at.0, at.1)
    }

    fn stage_hovered(&self, key: Option<KeyId>) {
        let before = std::mem::replace(&mut self.stage.borrow_mut().hovered, key);
        if before != key {
            self.draw_stage();
        }
    }

    fn stage_input(&self, input: StageInput) {
        let screen = self.state.borrow().screen;
        area::of(screen).stage_input(self, input);
    }

    /// The keys brought the focus to the stage, or it is gone. The cursor shows at once: on a chosen key, else on the
    /// first one.
    fn stage_ringed(&self, on: bool) {
        {
            let mut stage = self.stage.borrow_mut();
            let stage = &mut *stage;
            stage.ring = on;
            if let (true, None, Some(drawn)) = (on, stage.cursor, &stage.drawn) {
                let has = |k: &&KeyId| drawn.layout.key(**k).is_some();
                let chosen = stage.view.selected.iter().find(has).copied();
                stage.cursor =
                    chosen.or_else(|| geometry::neighbor(&drawn.layout, None, Dir::Right));
            }
        }
        self.draw_stage();
    }

    fn stage_arrow(&self, dir: i32) {
        let dir = match dir {
            0 => Dir::Up,
            1 => Dir::Down,
            2 => Dir::Left,
            _ => Dir::Right,
        };
        let key = {
            let mut stage = self.stage.borrow_mut();
            let from = stage.cursor;
            let next = stage
                .drawn
                .as_ref()
                .and_then(|d| geometry::neighbor(&d.layout, from, dir));
            stage.cursor = next.or(from);
            // The arrow is a key, so the cursor shows from now on.
            stage.ring = true;
            next
        };
        self.draw_stage();
        if let Some(key) = key {
            self.stage_input(StageInput::Cursor(key));
        }
    }

    /// For tests: the size of a key unit on the stage in physical pixels.
    #[doc(hidden)]
    pub fn stage_unit(&self) -> Option<i32> {
        let stage = self.stage.borrow();
        Some(stage.drawn.as_ref()?.board.place().unit)
    }

    /// For tests: the colors the GUI believes the selected keyboard shows.
    #[doc(hidden)]
    pub fn frame_colors(&self) -> BTreeMap<KeyId, Rgb> {
        let s = self.state.borrow();
        match (&s.layout, &s.frame) {
            (Some(l), Some(f)) => l
                .keys
                .iter()
                .zip(f.iter())
                .map(|(k, &c)| (k.id, c))
                .collect(),
            _ => BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_has_the_size_of_the_design() {
        let board = |json: &str| Layout::from_json(json).unwrap().size;
        // The table of section 3: pixels per key at 1100x700 and 900x600, which leave 372 and 312 for the stage.
        let table = [
            (
                board(include_str!(
                    "../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
                )),
                60.0,
                49.0,
            ),
            (
                board(include_str!(
                    "../../../provider-wooting/layouts/wooting/80he-ansi.json"
                )),
                47.0,
                39.0,
            ),
            (
                board(include_str!(
                    "../../../provider-wooting/layouts/wooting/two-he-ansi.json"
                )),
                45.0,
                36.0,
            ),
        ];
        for (size, large, small) in table {
            let at = |w: f32, h: f32, scale: f32| {
                let free = if h > 640.0 { h - 328.0 } else { h - 288.0 };
                key_unit(size, (w * scale, free * scale), (w, h), scale)
            };
            assert_eq!(at(1100.0, 700.0, 1.0), large, "{size:?}");
            assert_eq!(at(900.0, 600.0, 1.0), small, "{size:?}");
            // Nearly the same size, only sharper: the unit is a whole number of physical pixels.
            let sharp = at(1100.0, 700.0, 1.5) / 1.5;
            assert!((sharp - large).abs() < 1.0, "{size:?}: {sharp}");
            assert!(at(1920.0, 1080.0, 1.0) <= 84.0);
        }
    }

    #[test]
    fn only_the_bright_keys_keep_their_light() {
        let layout = sample::ansi_60(false);
        let colors = vec![Rgb::new(200, 100, 0); layout.keys.len()];
        let bright = [layout.keys[3].id];
        let out = dimmed(&layout, colors, &bright);
        assert_eq!(out[3], Rgb::new(200, 100, 0));
        assert_eq!(out[4], Rgb::new(32, 16, 0));
    }
}
