//! Choose keys (`docs/DESIGN.md` 5.8, rules in `docs/PRESETS.md` 5): gives the painted keys that the keyboard lacks
//! a place on it.
//!
//! `state` holds the plan and the edits without Slint, `view` turns them into what `ui/match` shows. The stage shows
//! the result. The keyboard itself changes only with "Use".

mod state;
mod view;

use std::{cell::RefCell, rc::Rc};

use led_core::{KeyId, Layer, Layout, preset::LayoutRef};
use slint::{ComponentHandle, ModelRc, VecModel};

use state::Fit;
pub use state::{Fitted, Target};

use super::{
    App,
    area::{Area, on},
    covers::{Art, CoverSpec},
    online::Intent,
    presets::use_key,
    stage::{Source, StageInput, StageView},
};
use crate::{
    ChipSpot, CoverGroup, KeyChip, MainWindow, MatchUi, Screen, Stage, draw::Framing, presets,
    sample::with_layout,
};

/// The area `match`, Choose keys: `ui/match`.
pub(crate) struct Match;

impl Area for Match {
    fn wire(&self, app: &App, window: &MainWindow) {
        app.wire_match(window);
    }

    fn opened(&self, app: &App, from: Screen) {
        app.presets_opened(from);
        app.start_match();
    }

    fn closed(&self, app: &App, to: Screen) {
        app.state.borrow_mut().mapping = None;
        app.presets_closed(to);
    }

    /// The chosen key first, then the screen.
    fn escape(&self, app: &App) -> bool {
        app.edit_match(|s| s.fit.clear_selection()) == Some(true)
    }

    /// A key is chosen most of the time: the button leaves at the first click.
    fn back(&self, _: &App) -> bool {
        false
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Preset)
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        app.match_stage()
    }

    fn stage_input(&self, app: &App, input: StageInput) {
        match input {
            StageInput::Down { key: Some(key), .. } | StageInput::Act(key) => {
                app.edit_match(|s| s.key_pressed(key));
            }
            StageInput::Cursor(_) => {
                if let Some(s) = app.state.borrow_mut().mapping.as_mut() {
                    s.cursor = true;
                }
            }
            _ => {}
        }
    }

    fn layout_changed(&self, app: &App) {
        let layout = app.state.borrow().layout.clone();
        // Without a keyboard the last one stays, with what was chosen on it.
        if let Some(layout) = layout {
            app.edit_match(|s| {
                let target = Target {
                    name: super::presets::board_name(&layout).to_owned(),
                    layout,
                };
                if s.fit.fit_to(target) {
                    s.cursor = false;
                    s.good = s.fit.layers().to_vec();
                    s.fit.select_next();
                }
            });
        }
    }
}

/// What there is to fit.
pub struct MapRequest {
    /// The preset's name, for the title.
    pub name: String,
    pub layers: Vec<Layer>,
    /// The keyboard the preset was made on, and how a person calls it.
    pub source: Layout,
    pub made_on: Option<String>,
    pub target: Target,
}

/// The arrow to the right, as the stage tells it.
const RIGHT: i32 = 3;

/// What the screen reads; rows are rewritten in place so a chip keeps its focus.
#[derive(Default)]
pub(crate) struct Models {
    chips: Rc<VecModel<KeyChip>>,
    spots: Rc<VecModel<ChipSpot>>,
    room: RefCell<Room>,
}

pub(crate) struct Session {
    name: String,
    made_on: Option<String>,
    fit: Fit,
    /// The last result `apply_map` accepted: the stage keeps showing it while Use is blocked.
    good: Vec<Layer>,
    /// The keys of the chips, in their order.
    keys: Vec<KeyId>,
    /// A key of the stage has the keyboard cursor.
    cursor: bool,
}

impl Session {
    fn new(request: MapRequest) -> Self {
        let mut fit = Fit::new(request.layers, request.source, vec![request.target], 0);
        fit.select_next();
        Self {
            name: request.name,
            made_on: request.made_on,
            good: fit.layers().to_vec(),
            keys: Vec::new(),
            cursor: false,
            fit,
        }
    }

    /// A key of the keyboard: the place of the chosen one. Without a chosen one it chooses the one that is there.
    fn key_pressed(&mut self, key: KeyId) {
        if self.fit.selected().is_none() {
            if let Some(&source) = self.fit.effective_map().get(&key) {
                self.fit.choose(source);
            }
            return;
        }
        let source = self.fit.selected();
        if self.fit.put(key) && source.is_some_and(|k| self.fit.lacks(k)) {
            self.fit.select_next();
        }
    }
}

/// The widths of the chips as the screen told them, and of their room.
#[derive(Default)]
struct Room {
    widths: Vec<f32>,
    width: f32,
    /// How high a line of chips is.
    line: f32,
}

const GAP: f32 = 6.0;

/// The places of chips `widths` wide in lines `room` wide, and the height they take.
fn lines(widths: &[f32], room: f32, height: f32) -> (Vec<ChipSpot>, f32) {
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let mut spots = Vec::with_capacity(widths.len());
    for &w in widths {
        if x > 0.0 && x + w > room {
            x = 0.0;
            y += height + GAP;
        }
        spots.push(ChipSpot { x, y });
        x += w + GAP;
    }
    let taken = if widths.is_empty() { 0.0 } else { y + height };
    (spots, taken)
}

impl App {
    /// "Choose keys" of the opened preset.
    pub(super) fn choose_keys(&self) {
        if self.online_gate(Intent::ChooseKeys) {
            return;
        }
        let can = self
            .selected_preset()
            .is_some_and(|(_, preset)| preset.needs_mapping());
        if can && self.state.borrow().layout.is_some() {
            self.go(Screen::Match);
        }
    }

    /// The opened preset on the keyboard in use, as the plan places it.
    fn start_match(&self) {
        let Some((_, preset)) = self.selected_preset() else {
            return;
        };
        let request = {
            let s = self.state.borrow();
            let layout = with_layout(s.layout.as_ref(), Layout::clone);
            let made = preset.layout.as_ref();
            MapRequest {
                name: preset.name.clone(),
                source: presets::source_layout(&preset, &layout),
                made_on: made.and_then(|l| {
                    let known = crate::reference_layout::load(&l.id);
                    known.map(|k| k.model).or_else(|| l.name.clone())
                }),
                target: Target {
                    name: super::presets::board_name(&layout).to_owned(),
                    layout,
                },
                layers: preset.layers,
            }
        };
        let session = Session::new(request);
        self.set_covers(
            CoverGroup::Original,
            vec![CoverSpec {
                layout: Some(Rc::new(session.fit.source().clone())),
                art: Art::Layers(session.fit.layers().to_vec()),
                framing: Framing::Full,
            }],
        );
        self.state.borrow_mut().mapping = Some(session);
        self.draw_match();
    }

    /// Runs `edit` on what is open and shows the result.
    fn edit_match<R>(&self, edit: impl FnOnce(&mut Session) -> R) -> Option<R> {
        let out = edit(self.state.borrow_mut().mapping.as_mut()?);
        self.draw_match();
        self.refresh_stage();
        Some(out)
    }

    fn match_stage(&self) -> StageView {
        let s = self.state.borrow();
        let Some(session) = s.mapping.as_ref() else {
            return StageView::default();
        };
        let target = session.fit.target();
        StageView {
            source: Source::Layers {
                layout: Rc::new(target.layout.clone()),
                layers: session.good.clone(),
            },
            selected: session.fit.places_of_selected(),
            interactive: true,
            name: format!("{} on your {}", session.name, target.name),
            ..StageView::default()
        }
    }

    /// "Use": the preset as it is placed now. Keys without a place are left out.
    fn use_match(&self) {
        let fitted = {
            let s = self.state.borrow();
            let session = s.mapping.as_ref();
            session.map(|m| (m.fit.outcome(), m.fit.target().layout.clone()))
        };
        let (Some((fitted, layout)), Some((entry, mut preset))) = (fitted, self.selected_preset())
        else {
            return;
        };
        // Too many keys: the button is off, and so is the key that reaches it.
        let Ok(layers) = fitted.apply(&preset.layers) else {
            return;
        };
        preset.layers = layers;
        // It is made for this keyboard now, so nothing places its keys a second time.
        preset.layout = Some(LayoutRef {
            id: layout.id,
            name: Some(layout.name),
        });
        self.use_preset(use_key(&entry.key), &preset);
        self.toast(&format!("{} is on your keyboard", preset.name));
        self.go(Screen::Lighting);
    }

    fn wire_match(&self, window: &MainWindow) {
        let ui = window.global::<MatchUi<'_>>();
        ui.set_pictures(self.cover_pictures(CoverGroup::Original));
        let models = &self.preset_models.matching;
        ui.set_chips(ModelRc::from(models.chips.clone()));
        ui.set_spots(ModelRc::from(models.spots.clone()));
        on!(self, ui, on_chip_picked, |a, i| {
            a.edit_match(|s| {
                let key = usize::try_from(i).ok().and_then(|i| s.keys.get(i).copied());
                key.is_some_and(|k| s.fit.choose(k))
            });
        });
        on!(self, ui, on_on_stage, |a| {
            // The first time the stage has no cursor yet: show one, so that it is seen where the focus went.
            let shown = a.state.borrow().mapping.as_ref().is_none_or(|s| s.cursor);
            if let (false, Some(window)) = (shown, a.window.upgrade()) {
                window.global::<Stage<'_>>().invoke_arrow(RIGHT);
            }
        });
        on!(self, ui, on_measured, |a, i, width| {
            {
                let mut room = a.preset_models.matching.room.borrow_mut();
                let i = usize::try_from(i).unwrap_or(0);
                if room.widths.len() <= i {
                    room.widths.resize(i + 1, 0.0);
                }
                room.widths[i] = width;
            }
            a.place_chips();
        });
        on!(self, ui, on_room, |a, width, line| {
            {
                let mut room = a.preset_models.matching.room.borrow_mut();
                (room.width, room.line) = (width, line);
            }
            a.place_chips();
        });
        on!(self, ui, on_leave_chosen, |a| {
            a.edit_match(|s| {
                let back = s.fit.selected().is_some_and(|k| s.fit.is_dropped(k));
                if s.fit.toggle_drop_selected() && !back {
                    s.fit.select_next();
                }
            });
        });
        on!(self, ui, on_leave_rest, |a| {
            a.edit_match(|s| s.fit.drop_open());
        });
        on!(self, ui, on_place_all, |a| {
            a.edit_match(|s| {
                s.fit.place_rest();
                s.fit.select_next();
            });
        });
        on!(self, ui, on_start_over, |a| {
            a.edit_match(|s| {
                s.fit.reset();
                s.fit.select_next();
            });
        });
        on!(self, ui, on_use, |a| a.use_match());
        on!(self, ui, on_fill_toggled, |a, on| {
            a.edit_match(|s| s.fit.set_fill_new_keys(on));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_wrap_where_the_room_ends() {
        let (spots, height) = lines(&[100.0, 100.0, 88.0, 300.0, 20.0], 300.0, 32.0);
        let at: Vec<(f32, f32)> = spots.iter().map(|s| (s.x, s.y)).collect();
        // 100 + 6 + 100 + 6 + 88 is 300: it just fits. One as wide as the room has a line of its own.
        assert_eq!(
            at,
            [
                (0.0, 0.0),
                (106.0, 0.0),
                (212.0, 0.0),
                (0.0, 38.0),
                (0.0, 76.0)
            ]
        );
        assert_eq!(height, 108.0);
        assert_eq!(lines(&[], 300.0, 32.0).1, 0.0);
    }
}
