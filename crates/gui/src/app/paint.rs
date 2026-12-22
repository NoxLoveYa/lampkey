//! Painting keys and choosing colours: the brush, the colour editor and its recent colours. The tools that paint are in
//! `tools`.

mod tools;

use std::collections::BTreeMap;

use led_core::{EffectSpec, KeyId, Rgb};
use slint::{ComponentHandle, SharedString};

pub(super) use tools::{brush_of_layer, can_paint, hint, lights, painted_colours, sync_tools};

use super::{
    App,
    stage::{hex, to_color},
};
use crate::{
    CustomiseUi, Tool, color_list, geometry,
    picker::{self, Hsv, Recents},
};

/// The colour picker and the brush.
pub(crate) struct PaintState {
    pub recents: Recents,
    pub hsv: Hsv,
    /// The swatch of the selected layer's color list that the picker edits.
    pub color_index: usize,
    /// A color applied to the selection but not yet recorded in the recents.
    pub unrecorded: Option<Rgb>,
    /// Where the brush was last seen during a drag.
    pub stroke: Option<(f32, f32)>,
}

impl Default for PaintState {
    fn default() -> Self {
        Self {
            recents: Recents::default(),
            hsv: Hsv {
                h: 0.0,
                s: 0.0,
                v: 1.0,
            },
            color_index: 0,
            unrecorded: None,
            stroke: None,
        }
    }
}

impl App {
    /// The color a paint applies: the one in the picker.
    pub(super) fn applied_color(&self) -> Rgb {
        self.state.borrow().paint.hsv.to_rgb()
    }

    /// Paints `keys` into the draft's paint layer (adding one when there is none) and shows them at once; the
    /// preview of the draft follows on the next tick.
    pub(super) fn paint_keys(&self, keys: &[KeyId], color: Rgb) {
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
        self.frame_changed();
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
        self.frame_changed();
        self.edited(false);
    }

    /// Records the last picked color in the recents (once it was used).
    pub(crate) fn commit_recent(&self) {
        let recorded = {
            let mut s = self.state.borrow_mut();
            match s.paint.unrecorded.take() {
                Some(c) => {
                    s.paint.recents.push(c);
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
        let hsv = self.state.borrow().paint.hsv;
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
        if let Some(window) = self.window.upgrade() {
            let ui = window.global::<CustomiseUi<'_>>();
            ui.set_hue(hsv.h);
            ui.set_sat(hsv.s);
            ui.set_val(hsv.v);
            ui.set_picked(to_color(color));
            if write_hex {
                ui.set_code(hex(color).into());
                ui.set_code_wrong(false);
            }
        }
        self.sync_recents();
    }

    /// The picker color changed: the selected layer takes it when the layer has a color of its own, else the
    /// selected keys are painted with it.
    fn picked_changed(&self, write_hex: bool) {
        self.sync_picker(write_hex);
        let color = {
            let mut s = self.state.borrow_mut();
            let color = s.paint.hsv.to_rgb();
            s.paint.unrecorded = Some(color);
            color
        };
        let layer_color = self
            .with_draft(|d| {
                d.selected_layer()
                    .is_some_and(|l| l.effect.colors().is_some())
            })
            .unwrap_or(false);
        if layer_color {
            let index = self.state.borrow().paint.color_index;
            self.edit_selected(false, |l| {
                if let Some(colors) = l.effect.colors_mut() {
                    let at = color_list::clamp_selected(index, colors.len());
                    color_list::set(colors, at, color);
                }
            });
            return;
        }
        let keys = {
            let s = self.state.borrow();
            let layout = s.layout.as_ref();
            layout.map(|l| lights(l, s.selection.keys()))
        };
        match keys {
            Some(keys) if !keys.is_empty() => self.paint_keys(&keys, color),
            // Only the brush has another colour.
            _ => self.sync_customise(false),
        }
    }

    /// The colour editor has another colour.
    pub(super) fn colour_edited(&self, hsv: Hsv) {
        self.state.borrow_mut().paint.hsv = hsv;
        self.picked_changed(true);
    }

    /// The code is typed: a whole one is the colour at once. The text is left alone.
    pub(super) fn code_edited(&self, text: &str) {
        self.code_wrong(false);
        self.hex_edited(text);
    }

    /// Enter: the code is written as all codes are, or said to be none.
    pub(super) fn code_accepted(&self, text: &str) {
        if picker::parse_hex(text).is_some() {
            self.sync_picker_color();
        } else {
            self.code_wrong(true);
        }
    }

    /// The field lost the focus: it shows the colour as it is.
    pub(super) fn code_left(&self) {
        self.sync_picker_color();
    }

    fn code_wrong(&self, wrong: bool) {
        if let Some(window) = self.window.upgrade() {
            window.global::<CustomiseUi<'_>>().set_code_wrong(wrong);
        }
    }

    /// A colour of a painted layer: the brush has it from now on, and the selected keys take it.
    pub(super) fn painted_colour_clicked(&self, i: usize) {
        let color = {
            let s = self.state.borrow();
            let layer = s.draft.as_ref().and_then(|d| d.selected_layer());
            match layer.map(|l| &l.effect) {
                Some(EffectSpec::Paint { keys }) => {
                    painted_colours(keys, s.paint.hsv.to_rgb()).get(i).copied()
                }
                _ => None,
            }
        };
        if let Some(color) = color {
            self.pick_color(color);
        }
    }

    /// `color` is the one in the editor from now on.
    fn pick_color(&self, color: Rgb) {
        {
            let mut s = self.state.borrow_mut();
            s.paint.hsv = Hsv::from_rgb(color, s.paint.hsv.h);
        }
        self.picked_changed(true);
    }

    pub(crate) fn color_edited(&self) {
        let Some((h, s, v)) = self.with_model(|m| (m.get_hue(), m.get_sat(), m.get_val())) else {
            return;
        };
        self.state.borrow_mut().paint.hsv = picker::Hsv { h, s, v };
        self.picked_changed(true);
    }

    pub(crate) fn hex_edited(&self, text: &str) {
        let Some(color) = picker::parse_hex(text) else {
            return;
        };
        {
            let mut s = self.state.borrow_mut();
            s.paint.hsv = picker::Hsv::from_rgb(color, s.paint.hsv.h);
        }
        self.picked_changed(false);
    }

    pub(crate) fn swatch_clicked(&self, i: usize) {
        let Some(color) = self.state.borrow().paint.recents.get(i) else {
            return;
        };
        {
            let mut s = self.state.borrow_mut();
            s.paint.hsv = picker::Hsv::from_rgb(color, s.paint.hsv.h);
        }
        self.picked_changed(true);
        self.commit_recent();
    }

    /// Eyedropper: the color of `key` becomes the picker color. The persistent tool then gives the brush back; the
    /// one-shot pick of the picker only stops waiting.
    pub(super) fn pick_from(&self, key: KeyId) {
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
            s.paint.hsv = picker::Hsv::from_rgb(color, s.paint.hsv.h);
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

    pub(super) fn brush_to(&self, from: (f32, f32), to: (f32, f32)) {
        let keys = {
            let s = self.state.borrow();
            let Some(layout) = &s.layout else { return };
            geometry::keys_on_segment(layout, from, to)
        };
        let color = self.applied_color();
        self.paint_keys(&keys, color);
    }

    /// Rebuilds the recents row of the inspector.
    pub(crate) fn sync_recents(&self) {
        let colors: Vec<slint::Color> = self
            .state
            .borrow()
            .paint
            .recents
            .as_slice()
            .iter()
            .map(|&c| to_color(c))
            .collect();
        self.recents_model.set_vec(colors);
    }
}
