//! Lighting: the canvas, the tools and the colour picker.

use std::collections::BTreeMap;

use led_core::{DeviceId, Frame, KeyId, Layout, Rgb, ipc::Request};
use slint::{Model as _, SharedString};

use super::{App, Tag, sync_model};
use crate::{
    KeyCap, Tool, color_list,
    geometry::{self, Dir},
    legend, picker, press, sample,
};

pub fn to_color(c: Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(c.r, c.g, c.b)
}

pub fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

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

impl App {
    /// The empty state: a dimmed sample keyboard and no way to paint.
    pub(crate) fn show_no_keyboard(&self) {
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
        {
            let mut s = self.state.borrow_mut();
            s.layout = None;
            s.frame = None;
            s.selection.clear();
            s.cursor = None;
            s.stroke = None;
        }
        self.layout_changed();
    }

    /// The pictures drawn on the keyboard (gallery tiles, profiles) follow its layout.
    fn layout_changed(&self) {
        self.state.borrow_mut().anim.reset();
        self.sync_add_options();
        self.sync_profiles_ui();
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
            s.stroke = None;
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
        self.refresh_keys();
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
        self.refresh_keys();
    }

    /// The color a paint applies: the one in the picker.
    fn applied_color(&self) -> Rgb {
        self.state.borrow().hsv.to_rgb()
    }

    /// Paints `keys` into the draft's paint layer (adding one when there is none) and shows them at once; the
    /// preview of the draft follows on the next tick.
    fn paint_keys(&self, keys: &[KeyId], color: Rgb) {
        if keys.is_empty() {
            return;
        }
        let painted: BTreeMap<KeyId, Rgb> = keys.iter().map(|&k| (k, color)).collect();
        match self.with_draft(|d| d.paint(&painted)) {
            None => return,
            Some(Err(e)) => {
                self.show_error(e.text());
                return;
            }
            Some(Ok(())) => {}
        }
        {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            if let (Some(layout), Some(frame)) = (&s.layout, &mut s.frame) {
                for &key in keys {
                    frame.set(layout, key, color);
                }
            }
        }
        self.refresh_keys();
        self.edited(false);
    }

    /// Every key of the layout gets the picker color, in the paint layer.
    pub(crate) fn fill_all(&self) {
        self.commit_recent();
        let color = self.applied_color();
        let keys: Vec<KeyId> = match &self.state.borrow().layout {
            Some(layout) => layout.keys.iter().map(|k| k.id).collect(),
            None => return,
        };
        self.paint_keys(&keys, color);
    }

    /// Empties the paint layer. The cleared keys go dark on the canvas at once (the GUI cannot render the layers
    /// below); the daemon's frame shows them as they are once Apply live sends the draft.
    pub(crate) fn clear_paint(&self) {
        let cleared = self.with_draft(|d| d.clear_paint()).unwrap_or_default();
        if cleared.is_empty() {
            return;
        }
        {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            s.paint_gen += 1;
            if let (Some(layout), Some(frame)) = (&s.layout, &mut s.frame) {
                for key in cleared {
                    frame.set(layout, key, Rgb::BLACK);
                }
            }
        }
        self.refresh_keys();
        self.edited(false);
    }

    /// Records the last picked color in the recents (once it was used).
    pub(crate) fn commit_recent(&self) {
        let recorded = {
            let mut s = self.state.borrow_mut();
            match s.unrecorded.take() {
                Some(c) => {
                    s.recents.push(c);
                    true
                }
                None => false,
            }
        };
        if recorded {
            self.sync_recents();
        }
    }

    /// Writes the picker state into the Slint model. The hex text is left alone while the user types in it.
    pub(crate) fn sync_picker_color(&self) {
        self.sync_picker(true);
    }

    fn sync_picker(&self, write_hex: bool) {
        let hsv = self.state.borrow().hsv;
        let color = hsv.to_rgb();
        self.with_model(|m| {
            m.set_hue(hsv.h);
            m.set_sat(hsv.s);
            m.set_val(hsv.v);
            m.set_picked(to_color(color));
            if write_hex {
                m.set_hex(SharedString::from(hex(color)));
            }
        });
        self.sync_recents();
    }

    /// The picker color changed: the selected layer takes it when the layer has a color of its own, else the
    /// selected keys are painted with it.
    fn picked_changed(&self, write_hex: bool) {
        self.sync_picker(write_hex);
        let color = {
            let mut s = self.state.borrow_mut();
            let color = s.hsv.to_rgb();
            s.unrecorded = Some(color);
            color
        };
        let layer_color = self
            .with_draft(|d| {
                d.selected_layer()
                    .is_some_and(|l| l.effect.colors().is_some())
            })
            .unwrap_or(false);
        if layer_color {
            let index = self.state.borrow().color_index;
            self.edit_selected(false, |l| {
                if let Some(colors) = l.effect.colors_mut() {
                    let at = color_list::clamp_selected(index, colors.len());
                    color_list::set(colors, at, color);
                }
            });
            return;
        }
        let keys = self
            .state
            .borrow()
            .selection
            .keys()
            .iter()
            .copied()
            .collect::<Vec<_>>();
        self.paint_keys(&keys, color);
    }
    pub(crate) fn color_edited(&self) {
        let Some((h, s, v)) = self.with_model(|m| (m.get_hue(), m.get_sat(), m.get_val())) else {
            return;
        };
        self.state.borrow_mut().hsv = picker::Hsv { h, s, v };
        self.picked_changed(true);
    }

    pub(crate) fn hex_edited(&self, text: &str) {
        let Some(color) = picker::parse_hex(text) else {
            return;
        };
        {
            let mut s = self.state.borrow_mut();
            s.hsv = picker::Hsv::from_rgb(color, s.hsv.h);
        }
        self.picked_changed(false);
    }

    pub(crate) fn swatch_clicked(&self, i: usize) {
        let Some(color) = self.state.borrow().recents.get(i) else {
            return;
        };
        {
            let mut s = self.state.borrow_mut();
            s.hsv = picker::Hsv::from_rgb(color, s.hsv.h);
        }
        self.picked_changed(true);
        self.commit_recent();
    }

    /// Eyedropper: the color of `key` becomes the picker color. The persistent tool then gives the brush back; the
    /// one-shot pick of the picker only stops waiting.
    fn pick_from(&self, key: KeyId) {
        let one_shot = self.with_model(|m| m.get_pick_armed()).unwrap_or(false);
        let color = {
            let s = self.state.borrow();
            let (Some(layout), Some(frame)) = (&s.layout, &s.frame) else {
                return;
            };
            frame.get(layout, key)
        };
        let Some(color) = color else { return };
        {
            let mut s = self.state.borrow_mut();
            s.hsv = picker::Hsv::from_rgb(color, s.hsv.h);
        }
        self.sync_picker(true);
        self.with_model(|m| {
            if one_shot {
                m.set_pick_armed(false);
            } else {
                m.set_tool(Tool::Brush);
            }
        });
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

    /// The picker's eyedropper waits for one click on a key; a second press of it, or Esc, stops waiting.
    pub(crate) fn arm_pick(&self) {
        self.with_model(|m| m.set_pick_armed(!m.get_pick_armed()));
    }

    pub(crate) fn cancel_pick(&self) {
        self.with_model(|m| m.set_pick_armed(false));
    }

    /// Esc with nothing else to close.
    pub(crate) fn clear_selection(&self) {
        let had = {
            let mut s = self.state.borrow_mut();
            let had = !s.selection.keys().is_empty();
            s.selection.clear();
            had
        };
        if had {
            self.refresh_keys();
            self.sync_box();
        }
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
                self.state.borrow_mut().stroke = Some(at);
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

    fn brush_to(&self, from: (f32, f32), to: (f32, f32)) {
        let keys = {
            let s = self.state.borrow();
            let Some(layout) = &s.layout else { return };
            geometry::keys_on_segment(layout, from, to)
        };
        let color = self.applied_color();
        self.paint_keys(&keys, color);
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
                    let from = self.state.borrow_mut().stroke.replace(at);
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

    fn sync_box(&self) {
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
            s.stroke = None;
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
