//! The stage: the keyboard in the middle of a screen. The daemon's layout and colours of the keyboard in use arrive
//! here, and what the area of the screen asks for ([`StageView`]) is drawn here and nowhere else. A screen without
//! a stage costs nothing.

use std::{borrow::Cow, collections::BTreeMap, rc::Rc, time::Duration};

use led_core::{DeviceId, Frame, KeyId, Layer, Layout, Rgb, device::Topic, ipc::Request};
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

/// A layout, layers and the colours of their still picture.
type Still = (Rc<Layout>, Vec<Layer>, Vec<Rgb>);

/// The still picture of `layers`, made once: a new player for every frame of the keyboard would be waste.
fn still_of<'a>(kept: &'a mut Option<Still>, layout: &Rc<Layout>, layers: &[Layer]) -> &'a [Rgb] {
    let fits = |k: &Still| Rc::ptr_eq(&k.0, layout) && k.1 == layers;
    if !kept.as_ref().is_some_and(fits) {
        *kept = None;
    }
    let make = || {
        let colors = thumbs::still(layout, layers);
        (layout.clone(), layers.to_vec(), colors)
    };
    &kept.get_or_insert_with(make).2
}

/// True when both are the same layout. The one kept becomes the one given, so that the next time costs no comparison.
fn same_layout(kept: &mut Rc<Layout>, now: &Rc<Layout>) -> bool {
    if !Rc::ptr_eq(kept, now) {
        if **kept != **now {
            return false;
        }
        kept.clone_from(now);
    }
    true
}

#[derive(Default)]
pub(crate) struct StageState {
    view: StageView,
    room: Option<Room>,
    drawn: Option<Drawn>,
    /// The layout of the keyboard in use, shared, so that a frame neither copies nor compares it.
    live: Option<Rc<Layout>>,
    /// The still picture made last, and what for.
    still: Option<Still>,
    /// The keyboard shown while there is none in use.
    sample: Option<Rc<Layout>>,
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
        {
            let mut s = self.state.borrow_mut();
            s.has_keyboard = false;
            s.layout = None;
            s.frame = None;
            s.selection.clear();
            s.paint.stroke = None;
        }
        self.layout_changed();
    }

    /// Everything drawn on the keyboard in use follows its layout.
    fn layout_changed(&self) {
        self.stage.borrow_mut().live = None;
        self.refresh_stage();
        self.redraw_covers();
        self.tell(|area| area.layout_changed(self));
    }

    /// Other colours on the keyboard in use, or another selection.
    pub(crate) fn frame_changed(&self) {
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
            s.paint.stroke = None;
            s.caps = layout.keys.iter().map(|k| k.label.clone()).collect();
            s.layout = Some(layout);
            s.has_keyboard = true;
        }
        self.relabel();
        self.layout_changed();
        self.frame_changed();
        self.request_frame(device);
    }

    /// The frame as authored. It takes the stage, so a watching window asks for the daemon's picture again after it:
    /// that one has what the daemon lays over the frame (the Caps Lock light).
    /// Labels the keyboard in use as the user has set its keys. Whether that is a change.
    fn relabel(&self) -> bool {
        let Some(entry) = self.selected_entry() else {
            return false;
        };
        let mut s = self.state.borrow_mut();
        let s = &mut *s;
        let Some(layout) = &mut s.layout else {
            return false;
        };
        let mut changed = false;
        for (key, cap) in layout.keys.iter_mut().zip(&s.caps) {
            let label = entry.legends.get(&key.id).unwrap_or(cap);
            if key.label != *label {
                key.label.clone_from(label);
                changed = true;
            }
        }
        changed
    }

    /// The keyboard may have told other labels for its keys.
    pub(crate) fn legends_changed(&self) {
        if self.relabel() {
            self.stage.borrow_mut().live = None;
            self.refresh_stage();
        }
    }

    pub(crate) fn request_frame(&self, device: &DeviceId) {
        self.send_get_frame(device);
        let watching = {
            let s = self.state.borrow();
            s.preview_on && !s.preview_paused
        };
        if watching {
            self.send(Request::Subscribe(Topic::Preview), Tag::Subscribe);
        }
    }

    pub(super) fn send_get_frame(&self, device: &DeviceId) {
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
        if let Some(window) = self.window.upgrade() {
            let global = window.global::<Stage<'_>>();
            let view = &self.stage.borrow().view;
            let name = match view.name.as_str() {
                "" => "Keyboard",
                name => name,
            };
            global.set_name(name.into());
            global.set_interactive(view.interactive);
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
        if !state.window_visible {
            return;
        }
        let Some(room) = stage
            .room
            .filter(|r| r.screen == state.screen && r.width > 0 && r.height > 0)
        else {
            return;
        };
        // Under a dialog the picture rests, unless the window changed its size or the theme its colours.
        let dark = window.global::<crate::Tokens<'_>>().get_dark();
        let stands = |d: &Drawn| d.style.dark == dark && d.room == room;
        if state.shell.veiled && stage.drawn.as_ref().is_none_or(stands) {
            return;
        }
        let elapsed = |start: Duration| self.clock.get().saturating_sub(start);
        // The layout and the colours.
        let (layout, colors): (Rc<Layout>, Cow<'_, [Rgb]>) = match &stage.view.source {
            Source::Off => return,
            Source::Live => match &state.layout {
                Some(layout) => {
                    let layout = stage.live.get_or_insert_with(|| Rc::new(layout.clone()));
                    let still = state.draft.as_ref().filter(|_| state.shell.reduced_motion);
                    let colors = match (still, &state.frame) {
                        // The keyboard moves, its picture must not.
                        (Some(draft), _) => {
                            let layers = &draft.profile().layers;
                            Cow::Borrowed(still_of(&mut stage.still, layout, layers))
                        }
                        (None, Some(frame)) => Cow::Borrowed(&frame[..]),
                        (None, None) => Cow::default(),
                    };
                    (layout.clone(), colors)
                }
                None => {
                    let sample = stage
                        .sample
                        .get_or_insert_with(|| Rc::new(sample::ansi_60(false)));
                    (sample.clone(), Cow::default())
                }
            },
            Source::Colors { layout, colors } => (layout.clone(), Cow::Borrowed(colors)),
            Source::Layers { layout, layers } => {
                let colors = match &mut stage.player {
                    Some((player, start)) if !state.shell.reduced_motion => {
                        Cow::Owned(player.colors_at(elapsed(*start)))
                    }
                    _ => Cow::Borrowed(still_of(&mut stage.still, layout, layers)),
                };
                (layout.clone(), colors)
            }
        };
        let colors = match &stage.view.bright {
            Some(bright) => Cow::Owned(dimmed(&layout, colors.into_owned(), bright)),
            None => colors,
        };

        let scale = window.window().scale_factor();
        let global = window.global::<Stage<'_>>();
        let style = Style::stage(dark, scale);
        let fits = |d: &mut Drawn| {
            d.room == room && d.style == style && same_layout(&mut d.layout, &layout)
        };
        if !stage.drawn.as_mut().is_some_and(fits) {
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
            stage.drawn = Some(Drawn {
                board: Board::new(&layout, place, style),
                layout: layout.clone(),
                room,
                style,
            });
        }
        let selected = &stage.view.selected;
        let told = stage
            .told
            .as_mut()
            .is_some_and(|(l, keys)| keys == selected && same_layout(l, &layout));
        if !told {
            let rows: Vec<BoardKey> = board_keys(&layout, selected);
            global.set_keys(ModelRc::new(VecModel::from(rows)));
            stage.told = Some((layout, selected.clone()));
        }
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
    fn a_still_picture_is_made_again_only_when_its_layers_or_layout_change() {
        let layout = Rc::new(sample::ansi_60(false));
        let solid = |r, b| [Layer::new(led_core::EffectSpec::solid(Rgb::new(r, 0, b)))];
        let (red, blue) = (solid(255, 0), solid(0, 255));
        let mut kept = None;
        let first = still_of(&mut kept, &layout, &red).to_vec();
        let mark = Rgb::new(1, 2, 3);
        kept.as_mut().unwrap().2[0] = mark;
        assert_eq!(still_of(&mut kept, &layout, &red)[0], mark, "kept");
        assert_ne!(still_of(&mut kept, &layout, &blue)[0], first[0]);

        // An equal layout from another source counts as the same, and is the one compared with from then on.
        let copy = Rc::new((*layout).clone());
        let mut known = layout.clone();
        assert!(same_layout(&mut known, &copy) && Rc::ptr_eq(&known, &copy));
        let other = Rc::new(sample::ansi_60(true));
        assert!(!same_layout(&mut known, &other) && Rc::ptr_eq(&known, &copy));
        assert!(still_of(&mut kept, &other, &blue).len() == other.keys.len());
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
