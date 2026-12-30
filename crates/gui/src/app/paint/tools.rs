//! The tools of a painted layer on the stage of Customise: Brush, Select, Pick, Fill and Erase, by pointer and by keys.

use std::collections::{BTreeMap, BTreeSet};

use led_core::{
    DeviceId, EffectSpec, Frame, KeyId, Layer, Layout, Rgb, color::lookup_color, ipc::Request,
};
use slint::ComponentHandle;

use crate::{
    CustomiseTool, CustomiseUi,
    app::{App, State, Tag, stage::StageInput},
    draft::Draft,
    geometry,
    picker::Hsv,
    thumbs,
};

/// More colours than these do not fit in one row; the ones most keys have are shown.
const SHOWN: usize = 8;

/// What the tool does, under the colour.
pub(in crate::app) fn hint(tool: CustomiseTool) -> &'static str {
    match tool {
        CustomiseTool::Brush => "Click or drag over keys to paint them.",
        CustomiseTool::Select => "Drag a box over keys, then choose a colour.",
        CustomiseTool::Pick => "Click a key to take its colour.",
        CustomiseTool::Fill => "Paints every key.",
        CustomiseTool::Erase => "Click a painted key to clear it.",
    }
}

fn painted(layer: &Layer) -> Option<&BTreeMap<KeyId, Rgb>> {
    match &layer.effect {
        EffectSpec::Paint { keys } => Some(keys),
        _ => None,
    }
}

/// The selected layer is a painted one that shows, and there is a keyboard to paint on.
pub(in crate::app) fn can_paint(s: &State) -> bool {
    let layer = s.draft.as_ref().and_then(Draft::selected_layer);
    s.layout.is_some() && layer.is_some_and(|l| l.enabled && painted(l).is_some())
}

/// The lights of `keys`: a space bar has several, and is one key.
pub(in crate::app) fn lights(layout: &Layout, keys: &BTreeSet<KeyId>) -> Vec<KeyId> {
    let bases: BTreeSet<KeyId> = keys.iter().map(|k| k.base()).collect();
    let ids = layout.keys.iter().map(|k| k.id);
    ids.filter(|id| bases.contains(&id.base())).collect()
}

/// The colours of painted keys, at most [`SHOWN`], in the order of the keys. `brush` is one of them, or the last.
pub(in crate::app) fn painted_colours(keys: &BTreeMap<KeyId, Rgb>, brush: Rgb) -> Vec<Rgb> {
    let mut found: Vec<(Rgb, usize)> = Vec::new();
    for &color in keys.values() {
        match found.iter_mut().find(|(c, _)| *c == color) {
            Some((_, count)) => *count += 1,
            None => found.push((color, 1)),
        }
    }
    let new = !found.iter().any(|(c, _)| *c == brush);
    while found.len() + usize::from(new) > SHOWN {
        let rare = (0..found.len())
            .filter(|&i| found[i].0 != brush)
            .min_by_key(|&i| (found[i].1, std::cmp::Reverse(i)));
        match rare {
            Some(i) => found.remove(i),
            None => break,
        };
    }
    let colours = found.into_iter().map(|(c, _)| c);
    colours.chain(new.then_some(brush)).collect()
}

/// A painted layer that comes on show gives the brush its first colour, unless the brush has one of them.
pub(in crate::app) fn brush_of_layer(s: &mut State) {
    let layer = s.draft.as_ref().and_then(Draft::selected_layer);
    let Some(keys) = layer.and_then(painted) else {
        return;
    };
    let brush = s.paint.hsv.to_rgb();
    if let Some(&first) = keys.values().next()
        && !keys.values().any(|&c| c == brush)
    {
        s.paint.hsv = Hsv::from_rgb(first, s.paint.hsv.h);
    }
}

/// "1 painted key": a space bar is one key.
fn painted_text(keys: &BTreeMap<KeyId, Rgb>) -> String {
    let keys: BTreeSet<KeyId> = keys.keys().map(|k| k.base()).collect();
    match keys.len() {
        0 => "No painted keys".to_owned(),
        1 => "1 painted key".to_owned(),
        n => format!("{n} painted keys"),
    }
}

/// Takes `key` out of `held`. A bar painted as one keeps the colour of its other lights, `parts`.
fn erase(held: &mut BTreeMap<KeyId, Rgb>, key: KeyId, parts: &[KeyId]) {
    if key.is_space_led()
        && let Some(whole) = held.remove(&KeyId::Space)
    {
        for &part in parts {
            held.entry(part).or_insert(whole);
        }
    }
    if key == KeyId::Space {
        held.retain(|k, _| !k.is_space_led());
    }
    held.remove(&key);
}

/// Writes what the tools of `layer` show.
pub(in crate::app) fn sync_tools(s: &State, layer: &Layer, ui: &CustomiseUi<'_>) {
    let Some(keys) = painted(layer) else { return };
    let selected = s.selection.keys().len();
    ui.set_can_paint(can_paint(s));
    ui.set_hint(
        if s.layout.is_none() {
            "Connect a keyboard to paint its keys."
        } else if !layer.enabled {
            "This layer is hidden. Show it in Layers to paint it."
        } else if selected > 0 {
            "Choose a colour for them."
        } else {
            hint(s.customise.tool)
        }
        .into(),
    );
    ui.set_selected_keys(selected as i32);
    ui.set_painted_text(
        match selected {
            0 => painted_text(keys),
            1 => "1 key selected".to_owned(),
            n => format!("{n} keys selected"),
        }
        .into(),
    );
    ui.set_can_clear(selected > 0 || !keys.is_empty());
}

impl App {
    pub(in crate::app) fn paints(&self) -> bool {
        let s = self.state.borrow();
        let layer = s.draft.as_ref().and_then(Draft::selected_layer);
        layer.and_then(painted).is_some()
    }

    /// Fill acts at once and the tool stays; the others wait for a key.
    pub(in crate::app) fn tool_picked(&self, tool: CustomiseTool) {
        if tool == CustomiseTool::Fill {
            self.edit_with_undo("Every key painted", App::fill_all);
            return;
        }
        {
            let mut s = self.state.borrow_mut();
            s.customise.tool = tool;
            // A colour picked now is for the selected keys.
            if !matches!(tool, CustomiseTool::Select | CustomiseTool::Pick) {
                s.selection.clear();
            }
        }
        self.selection_changed();
    }

    /// "Clear all", or "Select none" while keys are selected.
    pub(in crate::app) fn clear_or_select_none(&self) {
        if !self.state.borrow().selection.keys().is_empty() {
            self.select_none();
            return;
        }
        self.edit_with_undo("Paint cleared", |a| {
            a.edit_selected(true, |l| {
                if let EffectSpec::Paint { keys } = &mut l.effect {
                    keys.clear();
                }
            });
        });
    }

    pub(in crate::app) fn select_none(&self) {
        self.state.borrow_mut().selection.clear();
        self.selection_changed();
    }

    fn selection_changed(&self) {
        self.sync_select_box();
        self.sync_customise(false);
        self.refresh_stage();
    }

    /// The pointer or the keyboard on the keys.
    pub(in crate::app) fn tool_input(&self, input: StageInput) {
        if !can_paint(&self.state.borrow()) {
            return;
        }
        let tool = self.state.borrow().customise.tool;
        match input {
            StageInput::Down {
                at,
                key,
                shift,
                ctrl,
            } => match tool {
                CustomiseTool::Select => {
                    let mut s = self.state.borrow_mut();
                    s.pointer = at;
                    s.selection.press(at, shift || ctrl);
                }
                CustomiseTool::Pick => {
                    if let Some(key) = key {
                        self.take_colour(key);
                    }
                }
                _ => {
                    self.state.borrow_mut().paint.stroke = Some(at);
                    self.stroke(tool, at, at);
                }
            },
            StageInput::Move {
                at, pressed: true, ..
            } => {
                if tool == CustomiseTool::Select {
                    self.select_to(at);
                    return;
                }
                // A stroke that began on the keys, not a press that came from elsewhere.
                let from = {
                    let mut s = self.state.borrow_mut();
                    s.paint
                        .stroke
                        .as_mut()
                        .map(|last| std::mem::replace(last, at))
                };
                if let Some(from) = from {
                    self.stroke(tool, from, at);
                }
            }
            StageInput::Up { .. } => {
                let changed = {
                    let mut s = self.state.borrow_mut();
                    let s = &mut *s;
                    s.paint.stroke = None;
                    let whole = s.layout.as_ref().map(geometry::whole_keys);
                    let boxed = s.selection.is_boxing();
                    whole.is_some_and(|l| s.selection.release(&l)) || boxed
                };
                if changed {
                    self.selection_changed();
                }
            }
            // What a click on the key does.
            StageInput::Act(key) => match tool {
                CustomiseTool::Select => {
                    self.state.borrow_mut().selection.toggle(key.base());
                    self.selection_changed();
                }
                CustomiseTool::Pick => self.take_colour(key),
                CustomiseTool::Erase => self.erase_keys(&[key]),
                _ => {
                    let color = self.applied_color();
                    self.paint_keys(&[key], color);
                }
            },
            StageInput::Move { .. } | StageInput::Leave | StageInput::Cursor(_) => {}
        }
    }

    fn stroke(&self, tool: CustomiseTool, from: (f32, f32), to: (f32, f32)) {
        if tool == CustomiseTool::Brush {
            self.brush_to(from, to);
            return;
        }
        let keys = {
            let s = self.state.borrow();
            s.layout
                .as_ref()
                .map(|l| geometry::keys_on_segment(l, from, to))
        };
        self.erase_keys(&keys.unwrap_or_default());
    }

    fn select_to(&self, at: (f32, f32)) {
        let changed = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            s.pointer = at;
            // A box over a part of the space bar takes the whole key.
            let whole = s.layout.as_ref().map(geometry::whole_keys);
            whole.is_some_and(|l| s.selection.drag_to(&l, at))
        };
        if changed {
            self.selection_changed();
        } else {
            self.sync_select_box();
        }
    }

    /// The box of Select while it is dragged.
    pub(in crate::app) fn sync_select_box(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<CustomiseUi<'_>>();
        let corners = {
            let s = self.state.borrow();
            s.selection.box_corners(s.pointer)
        };
        ui.set_boxing(corners.is_some());
        if let Some((x1, y1, x2, y2)) = corners {
            ui.set_box_x(x1.min(x2));
            ui.set_box_y(y1.min(y2));
            ui.set_box_width((x2 - x1).abs());
            ui.set_box_height((y2 - y1).abs());
        }
    }

    fn erase_keys(&self, keys: &[KeyId]) {
        let (any, parts) = {
            let s = self.state.borrow();
            let layer = s.draft.as_ref().and_then(Draft::selected_layer);
            let held = layer.and_then(painted);
            let any = held.is_some_and(|h| keys.iter().any(|&k| lookup_color(h, k).is_some()));
            let all = s.layout.iter().flat_map(|l| &l.keys).map(|k| k.id);
            (any, all.filter(|k| k.is_space_led()).collect::<Vec<_>>())
        };
        if !any {
            return;
        }
        self.edit_selected(false, |l| {
            if let EffectSpec::Paint { keys: held } = &mut l.effect {
                for &key in keys {
                    erase(held, key, &parts);
                }
            }
        });
    }

    /// Pick: the brush, or the selected keys, take the colour of `key`. A painted key gives the one it was painted
    /// with, any other the one the look shows. Then the tool from before is back.
    ///
    /// On the Caps Lock key the stage may show the daemon's light instead of the look, so there the daemon is asked
    /// for the look's frame ([`Self::pick_arrived`]).
    fn take_colour(&self, key: KeyId) {
        let (color, ask) = {
            let s = self.state.borrow();
            let (Some(layout), Some(draft)) = (&s.layout, &s.draft) else {
                return;
            };
            let held = draft.selected_layer().and_then(painted);
            let painted = held.and_then(|h| lookup_color(h, key));
            let live = painted.is_none() && s.apply_live && key == KeyId::CapsLock;
            let shown = || match &s.frame {
                Some(frame) if s.apply_live => frame.get(layout, key),
                _ => {
                    let at = layout.keys.iter().position(|k| k.id == key)?;
                    thumbs::still(layout, &draft.profile().layers)
                        .get(at)
                        .copied()
                }
            };
            match &s.selected {
                Some(device) if live => (None, Some(device.clone())),
                _ => (painted.or_else(shown), None),
            }
        };
        if let Some(device) = ask {
            // An edit that waits for its tick goes first: the frame is to be of the look as it is now.
            self.flush_edit();
            let request = Request::GetFrame {
                device: device.clone(),
            };
            self.send(request, Tag::Pick(device, key));
        } else if let Some(color) = color {
            self.picked(color);
        }
    }

    /// The look's frame for a pick of `key`. It is of no use when another tool or keyboard was chosen since.
    pub(in crate::app) fn pick_arrived(&self, device: &DeviceId, key: KeyId, frame: &Frame) {
        let color = {
            let s = self.state.borrow();
            let layout = s.layout.as_ref().filter(|l| frame.fits(l));
            let wanted =
                s.selected.as_ref() == Some(device) && s.customise.tool == CustomiseTool::Pick;
            layout.filter(|_| wanted).and_then(|l| frame.get(l, key))
        };
        if let Some(color) = color {
            self.picked(color);
        }
    }

    fn picked(&self, color: Rgb) {
        {
            let mut s = self.state.borrow_mut();
            s.customise.tool = if s.selection.keys().is_empty() {
                CustomiseTool::Brush
            } else {
                CustomiseTool::Select
            };
        }
        self.pick_color(color);
        self.refresh_stage();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb::new(255, 0, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    #[test]
    fn the_colours_of_painted_keys() {
        let keys = BTreeMap::from([(KeyId::KeyA, RED), (KeyId::KeyS, BLUE), (KeyId::KeyD, RED)]);
        let mut both = painted_colours(&keys, BLUE);
        both.sort_by_key(|c| c.r);
        assert_eq!(both, [BLUE, RED]);
        assert_eq!(painted_colours(&keys, Rgb::WHITE)[2..], [Rgb::WHITE]);
        assert_eq!(painted_colours(&BTreeMap::new(), RED), [RED]);
        // Many colours: the brush is always one of them, and so are those of most keys.
        let mut many: BTreeMap<KeyId, Rgb> = (0..40u16)
            .map(|i| (KeyId::Grid(i), Rgb::new(i as u8, 0, 0)))
            .collect();
        many.extend((40..43).map(|i| (KeyId::Grid(i), BLUE)));
        for brush in [Rgb::WHITE, Rgb::new(39, 0, 0)] {
            let shown = painted_colours(&many, brush);
            assert_eq!(shown.len(), SHOWN);
            assert!(shown.contains(&brush) && shown.contains(&BLUE));
        }
    }

    #[test]
    fn a_part_of_the_bar_is_erased_alone() {
        let parts = [1, 2, 4, 5].map(KeyId::SpaceLed);
        let mut held = BTreeMap::from([(KeyId::Space, RED), (KeyId::KeyA, BLUE)]);
        erase(&mut held, KeyId::SpaceLed(2), &parts);
        assert_eq!(lookup_color(&held, KeyId::SpaceLed(2)), None);
        for n in [1, 4, 5] {
            assert_eq!(lookup_color(&held, KeyId::SpaceLed(n)), Some(RED));
        }
        assert_eq!(held.get(&KeyId::KeyA), Some(&BLUE));
        // On a board with one light the whole bar goes.
        erase(&mut held, KeyId::Space, &[]);
        assert_eq!(held.into_keys().collect::<Vec<_>>(), [KeyId::KeyA]);
    }

    #[test]
    fn a_bar_counts_as_one_painted_key() {
        let mut keys: BTreeMap<KeyId, Rgb> = [1, 2, 4, 5].map(|n| (KeyId::SpaceLed(n), RED)).into();
        assert_eq!(painted_text(&keys), "1 painted key");
        keys.insert(KeyId::KeyA, RED);
        assert_eq!(painted_text(&keys), "2 painted keys");
        assert_eq!(painted_text(&BTreeMap::new()), "No painted keys");
    }
}
