//! The keyboard of the Lighting screen from before v3 (`ui/lighting.slint`): its caps, and the pointer, the keys and the
//! tools on it. The screens of v3 draw theirs with `stage`, and `paint` has the tools. The stubs of the areas `lighting`,
//! `layers` and `picker` still show this one; without them only [`caps`] and its colours are left, for the dialogs.

use led_core::{KeyId, Layout, Rgb};
use slint::{ComponentHandle, Model as _, SharedString};

use super::{
    App,
    area::on,
    stage::{hex, to_color},
    sync_model,
};
use crate::{
    KeyCap, MainWindow, Model, Tool,
    geometry::{self, Dir},
    legend, press, sample,
};

/// Cap and legend of the dimmed placeholder keys behind the empty state.
const PLACEHOLDER_CAP: Rgb = Rgb::new(30, 33, 40);

const PLACEHOLDER_INK: Rgb = Rgb::new(104, 108, 120);

/// Cap of a key in the layout-check drawing that isn't asked for.
pub const CHECK_CAP: Rgb = Rgb::new(38, 42, 50);

pub const LIT: Rgb = Rgb::new(255, 210, 63);

fn cap(key: &led_core::KeyDef, color: Rgb, ink: Rgb) -> KeyCap {
    let (join_left, join_right) = geometry::joins(key.id);
    KeyCap {
        x: key.rect[0],
        y: key.rect[1],
        w: key.rect[2],
        h: key.rect[3],
        label: SharedString::from(key.label.as_str()),
        color: to_color(color),
        ink: to_color(ink),
        selected: false,
        lit: false,
        focused: false,
        down: false,
        join_left,
        join_right,
    }
}

/// The keys of `layout` as Slint caps, one color per key from `frame`.
pub fn caps(layout: &Layout, color_of: impl Fn(usize) -> Rgb) -> Vec<KeyCap> {
    layout
        .keys
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let color = color_of(i);
            cap(key, color, legend::ink_for(color))
        })
        .collect()
}

/// Whether `model` holds the caps of `layout` (same keys in the same places, same legends), so only their colours
/// and states may differ.
fn shaped_like(model: &slint::VecModel<KeyCap>, layout: &Layout) -> bool {
    model.row_count() == layout.keys.len()
        && layout.keys.iter().enumerate().all(|(i, key)| {
            model.row_data(i).is_some_and(|row| {
                [row.x, row.y, row.w, row.h] == key.rect && row.label.as_str() == key.label
            })
        })
}

/// Answers the callbacks of the old keyboard.
pub(super) fn wire(app: &App, window: &MainWindow) {
    let model = window.global::<Model<'_>>();
    on!(app, model, on_canvas_down, |a, x, y, shift, ctrl| a
        .canvas_down((x, y), shift || ctrl));
    on!(app, model, on_canvas_move, |a, x, y, pressed| a
        .canvas_move((x, y), pressed));
    on!(app, model, on_canvas_up, |a, x, y| a.canvas_up((x, y)));
    on!(app, model, on_canvas_leave, |a| a.canvas_leave());
    on!(app, model, on_canvas_arrow, |a, dir| a.canvas_arrow(dir));
    on!(app, model, on_canvas_activate, |a| a.canvas_activate());
    on!(app, model, on_fill_all, |a| a.fill_all());
    on!(app, model, on_clear_paint, |a| a.clear_paint());
    on!(app, model, on_arm_pick, |a| a.arm_pick());
    on!(app, model, on_cancel_pick, |a| a.cancel_pick());
    on!(app, model, on_paint_keys, |a| a.show_paint_layer());
    on!(app, model, on_clear_selection, |a| a.clear_selection());
}

impl App {
    /// The empty state: a dimmed sample keyboard and no way to paint.
    pub(crate) fn show_placeholder_keys(&self) {
        let layout = sample::ansi_60(false);
        let rows = layout
            .keys
            .iter()
            .map(|k| cap(k, PLACEHOLDER_CAP, PLACEHOLDER_INK))
            .collect();
        sync_model(&self.keys, rows);
        let [w, h] = layout.size;
        self.with_model(|m| {
            m.set_layout_w(w);
            m.set_layout_h(h);
            m.set_has_keyboard(false);
            m.set_selection_count(0);
            m.set_boxing(false);
            m.set_hover_name(SharedString::new());
            m.set_pick_armed(false);
        });
    }

    /// Redraws the canvas from the layout, frame, selection and cursor. The rows are built once per layout; a
    /// frame only rewrites the colour and state of the rows that changed (no new legend strings).
    pub(crate) fn refresh_keys(&self) {
        let count = {
            let s = self.state.borrow();
            let (Some(layout), Some(frame)) = (&s.layout, &s.frame) else {
                return;
            };
            let colors: &[Rgb] = frame;
            let color_of = |i: usize| colors.get(i).copied().unwrap_or(Rgb::BLACK);
            if !shaped_like(&self.keys, layout) {
                self.keys.set_vec(caps(layout, color_of));
            }
            for (i, key) in layout.keys.iter().enumerate() {
                let Some(mut row) = self.keys.row_data(i) else {
                    continue;
                };
                let color = color_of(i);
                // `down` holds physical keys: a held Space sinks all its segments.
                let down = s.down.contains(&key.id.base());
                let (face, ink) = (
                    to_color(color),
                    // The legend is read against the darkened face of a held key.
                    to_color(legend::ink_for(press::face(color, down))),
                );
                let (selected, focused) = (s.selection.contains(key.id), s.cursor == Some(key.id));
                if row.color == face
                    && row.ink == ink
                    && row.down == down
                    && row.selected == selected
                    && row.focused == focused
                {
                    continue;
                }
                (row.color, row.ink, row.down) = (face, ink, down);
                (row.selected, row.focused) = (selected, focused);
                self.keys.set_row_data(i, row);
            }
            s.selection.keys().len()
        };
        self.with_model(|m| m.set_selection_count(count as i32));
    }

    /// The info line above the canvas: name, color and hex of `key`, and whether the paint layer holds it.
    fn describe_key(&self, key: Option<KeyId>) {
        let info = key.and_then(|key| {
            let s = self.state.borrow();
            let (layout, frame) = (s.layout.as_ref()?, s.frame.as_ref()?);
            let def = layout.key(key)?;
            let name = match key {
                // Only one segment carries the legend; the others still say which one the pointer is on.
                KeyId::SpaceLed(n) => format!("Space {n}"),
                _ if def.label.is_empty() => key.to_string(),
                _ => def.label.clone(),
            };
            let color = frame.get(layout, key)?;
            let painted = s.draft.as_ref().is_some_and(|d| d.paints(key));
            Some((name, color, painted))
        });
        self.with_model(|m| match info {
            Some((name, color, painted)) => {
                m.set_hover_name(SharedString::from(name));
                m.set_hover_hex(SharedString::from(hex(color)));
                m.set_hover_color(to_color(color));
                m.set_hover_painted(painted);
            }
            None => {
                m.set_hover_name(SharedString::new());
                m.set_hover_painted(false);
            }
        });
    }

    /// Where a click on the canvas does something: on a paint layer (the tools), or while the eyedropper waits.
    fn canvas_live(&self) -> bool {
        self.with_model(|m| m.get_insp_paint() || m.get_pick_armed())
            .unwrap_or(false)
    }

    pub(crate) fn canvas_down(&self, at: (f32, f32), additive: bool) {
        if self.state.borrow().layout.is_none() {
            return;
        }
        if !self.canvas_live() {
            return;
        }
        self.commit_recent();
        if self.with_model(|m| m.get_pick_armed()).unwrap_or(false) {
            let key = self
                .state
                .borrow()
                .layout
                .as_ref()
                .and_then(|l| geometry::key_at(l, at));
            if let Some(key) = key {
                self.pick_from(key);
            }
            return;
        }
        match self.tool() {
            Tool::Select => {
                self.state.borrow_mut().selection.press(at, additive);
            }
            Tool::Brush => {
                self.state.borrow_mut().paint.stroke = Some(at);
                self.brush_to(at, at);
            }
            Tool::Eyedropper => {
                let key = self
                    .state
                    .borrow()
                    .layout
                    .as_ref()
                    .and_then(|l| geometry::key_at(l, at));
                if let Some(key) = key {
                    self.pick_from(key);
                }
            }
        }
    }

    pub(crate) fn canvas_move(&self, at: (f32, f32), pressed: bool) {
        self.state.borrow_mut().pointer = at;
        let tools_live = self
            .with_model(|m| m.get_insp_paint() && !m.get_pick_armed())
            .unwrap_or(false);
        if pressed && tools_live {
            match self.tool() {
                Tool::Select => {
                    let changed = {
                        let mut s = self.state.borrow_mut();
                        let s = &mut *s;
                        match &s.layout {
                            Some(layout) => s.selection.drag_to(layout, at),
                            None => false,
                        }
                    };
                    if changed {
                        self.refresh_keys();
                    }
                    self.sync_box();
                }
                Tool::Brush => {
                    let from = self.state.borrow_mut().paint.stroke.replace(at);
                    if let Some(from) = from {
                        self.brush_to(from, at);
                    }
                }
                Tool::Eyedropper => {}
            }
        }
        let hover = self
            .state
            .borrow()
            .layout
            .as_ref()
            .and_then(|l| geometry::key_at(l, at));
        if hover != self.state.borrow().hover {
            self.state.borrow_mut().hover = hover;
            self.describe_key(hover);
        }
    }

    pub(super) fn sync_box(&self) {
        let (boxing, corners) = {
            let s = self.state.borrow();
            (s.selection.is_boxing(), s.selection.box_corners(s.pointer))
        };
        self.with_model(|m| {
            m.set_boxing(boxing);
            if let Some((x1, y1, x2, y2)) = corners {
                m.set_box_x1(x1);
                m.set_box_y1(y1);
                m.set_box_x2(x2);
                m.set_box_y2(y2);
            }
        });
    }

    pub(crate) fn canvas_up(&self, at: (f32, f32)) {
        self.state.borrow_mut().pointer = at;
        let changed = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            s.paint.stroke = None;
            match &s.layout {
                Some(layout) => s.selection.release(layout),
                None => false,
            }
        };
        if changed {
            self.refresh_keys();
        }
        self.sync_box();
        self.commit_recent();
    }

    pub(crate) fn canvas_leave(&self) {
        let mut s = self.state.borrow_mut();
        s.hover = None;
        drop(s);
        self.describe_key(None);
    }

    pub(crate) fn canvas_arrow(&self, dir: i32) {
        let dir = match dir {
            0 => Dir::Up,
            1 => Dir::Down,
            2 => Dir::Left,
            _ => Dir::Right,
        };
        let key = {
            let s = self.state.borrow();
            let Some(layout) = &s.layout else { return };
            geometry::neighbor(layout, s.cursor, dir)
        };
        if let Some(key) = key {
            self.state.borrow_mut().cursor = Some(key);
            self.refresh_keys();
            self.describe_key(Some(key));
        }
    }

    /// Space or Enter on the keyboard cursor does what a click on that key does.
    pub(crate) fn canvas_activate(&self) {
        let Some(key) = self.state.borrow().cursor else {
            return;
        };
        if !self.canvas_live() {
            return;
        }
        self.commit_recent();
        if self.with_model(|m| m.get_pick_armed()).unwrap_or(false) {
            self.pick_from(key);
            return;
        }
        match self.tool() {
            Tool::Select => {
                self.state.borrow_mut().selection.toggle(key);
                self.refresh_keys();
            }
            Tool::Brush => {
                let color = self.applied_color();
                self.paint_keys(&[key], color);
            }
            Tool::Eyedropper => self.pick_from(key),
        }
    }
}
