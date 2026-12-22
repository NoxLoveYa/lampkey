//! The key mapping window (`docs/PRESETS.md` §5): fits a preset that paints keys the keyboard lacks.
//!
//! `state` holds the plan and the user's edits without Slint, `view` turns it into what `ui/mapping.slint` shows (two
//! boards, a list of chips, the footer). This file answers the window's callbacks.
//!
//! Entry: [`App::open_mapping`] with a [`MapRequest`]. `on_done` gets `Some(Fitted)` on Apply (the caller runs
//! `Fitted::apply` or `apply_map`) and `None` on Cancel.

mod state;
mod view;

use std::rc::Rc;

use led_core::{KeyId, Layer, Layout};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use state::{Fit, Region, Status};
pub use state::{Fitted, Target};

use super::{App, area::Area, presets::Presets};
use crate::{
    KeyCap, MainWindow, MapChip, MapLabel, MapMark, MapStat, Mapping, Screen,
    geometry::{self, Dir},
};

/// The area `match`, Choose keys: `ui/match`.
pub(crate) struct Match;

impl Area for Match {
    fn wire(&self, app: &App, _: &MainWindow) {
        app.wire_mapping();
    }

    fn opened(&self, app: &App, from: Screen) {
        Presets.opened(app, from);
    }

    fn closed(&self, app: &App, to: Screen) {
        Presets.closed(app, to);
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Preset)
    }
}

/// What the window needs to open.
pub struct MapRequest {
    /// The preset's name, for the title.
    pub name: String,
    pub layers: Vec<Layer>,
    /// The keyboard the preset was made on.
    pub source: Layout,
    /// The keyboards it can be fitted to; `current` is the one shown first. More than one shows the select.
    pub targets: Vec<Target>,
    pub current: usize,
    /// The primary button: "Add profile" or "Add layer".
    pub confirm: String,
}

type Done = Box<dyn FnOnce(Option<Fitted>)>;

/// The models the window reads; rows are rewritten in place so a focused chip keeps its focus.
#[derive(Clone, Default)]
struct Models {
    src_keys: Rc<VecModel<KeyCap>>,
    dst_keys: Rc<VecModel<KeyCap>>,
    src_marks: Rc<VecModel<MapMark>>,
    dst_marks: Rc<VecModel<MapMark>>,
    chips: Rc<VecModel<MapChip>>,
    copies: Rc<VecModel<MapChip>>,
    labels: Rc<VecModel<MapLabel>>,
    stats: Rc<VecModel<MapStat>>,
    targets: Rc<VecModel<SharedString>>,
}

pub(crate) struct Session {
    fit: Fit,
    on_done: Option<Done>,
    /// The keyboard cursor of each board (source, target).
    cursor: [Option<KeyId>; 2],
    /// The last result `apply_map` accepted: the target board keeps showing it while Apply is blocked.
    good: Vec<Layer>,
    /// Width of the list in px, to wrap the chips.
    list_w: f32,
    /// The region behind each label of the list, for the group buttons.
    groups: Vec<Option<Region>>,
    models: Models,
}

/// The list's width until the window reports it: wide enough for a maximized window.
const DEFAULT_LIST_W: f32 = 980.0;

impl Session {
    /// `list_w`: the width of the list in px as the window last reported it.
    fn new(request: MapRequest, on_done: Done, list_w: f32) -> Self {
        let fit = Fit::new(
            request.layers,
            request.source,
            request.targets,
            request.current,
        );
        let models = Models::default();
        models.targets.set_vec(
            fit.targets()
                .iter()
                .map(|t| SharedString::from(t.name.as_str()))
                .collect::<Vec<_>>(),
        );
        Self {
            on_done: Some(on_done),
            cursor: [None; 2],
            good: fit.layers().to_vec(),
            list_w,
            groups: Vec::new(),
            models,
            fit,
        }
    }

    /// The key whose chip takes the focus when the window opens: the first one not mapped.
    fn first_open(&self) -> Option<KeyId> {
        let first = self.fit.groups().into_iter().flat_map(|(_, keys)| keys);
        first
            .into_iter()
            .find(|&k| self.fit.status(k) == Status::Open)
    }
}

impl App {
    /// Opens the window; a window already open is cancelled first. `on_done` runs once, after the window closes.
    pub fn open_mapping(
        &self,
        request: MapRequest,
        on_done: impl FnOnce(Option<Fitted>) + 'static,
    ) {
        let previous = self.state.borrow_mut().mapping.take();
        if let Some(done) = previous.and_then(|s| s.on_done) {
            done(None);
        }
        let (title, subtitle, confirm) = (
            format!("Fit \u{201c}{}\u{201d} to your keyboard", request.name),
            format!(
                "Made on {}. Effects fit any board; only painted keys need a place.",
                request.source.name
            ),
            request.confirm.clone(),
        );
        let list_w = self
            .with_mapping(|m| m.get_list_w())
            .filter(|&w| w > 0.0)
            .unwrap_or(DEFAULT_LIST_W);
        let session = Session::new(request, Box::new(on_done), list_w);
        let (models, first, current) = (
            session.models.clone(),
            session.first_open(),
            session.fit.current(),
        );
        self.state.borrow_mut().mapping = Some(session);
        self.with_mapping(|m| {
            m.set_src_keys(ModelRc::from(models.src_keys.clone()));
            m.set_dst_keys(ModelRc::from(models.dst_keys.clone()));
            m.set_src_marks(ModelRc::from(models.src_marks.clone()));
            m.set_dst_marks(ModelRc::from(models.dst_marks.clone()));
            m.set_chips(ModelRc::from(models.chips.clone()));
            m.set_copies(ModelRc::from(models.copies.clone()));
            m.set_labels(ModelRc::from(models.labels.clone()));
            m.set_stats(ModelRc::from(models.stats.clone()));
            m.set_targets(ModelRc::from(models.targets.clone()));
            m.set_title(title.into());
            m.set_subtitle(subtitle.into());
            m.set_confirm_text(confirm.into());
            m.set_fill_label("Copy colors to new keys at the same spot".into());
            m.set_target_index(current as i32);
            m.set_open(true);
        });
        self.show_boards();
        self.draw_mapping();
        // The window takes no focus of its own on open, so nothing runs after this and takes it away.
        self.ask_mapping_focus(first);
    }

    fn with_mapping<R>(&self, f: impl FnOnce(&Mapping<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        let mapping = window.global::<Mapping>();
        Some(f(&mapping))
    }

    /// Asks the window to put the keyboard focus on the chip of `key`, or on Apply when there is none. A chip that
    /// does not exist yet takes it when it is made (it reads the key then); one that exists, on the tick.
    fn ask_mapping_focus(&self, key: Option<KeyId>) {
        let key = key.map(|k| k.to_string()).unwrap_or_default();
        self.with_mapping(|m| {
            m.set_focus_key(key.into());
            m.set_focus_tick(m.get_focus_tick() + 1);
        });
    }

    /// The names and sizes of the two boards: they change with the keyboard shown, not with an edit.
    fn show_boards(&self) {
        let s = self.state.borrow();
        let Some(session) = s.mapping.as_ref() else {
            return;
        };
        let (source, target) = (session.fit.source(), &session.fit.target().layout);
        self.with_mapping(|m| {
            m.set_src_title(source.name.as_str().into());
            m.set_dst_title(target.name.as_str().into());
            m.set_src_w(source.size[0]);
            m.set_src_h(source.size[1]);
            m.set_dst_w(target.size[0]);
            m.set_dst_h(target.size[1]);
        });
    }

    /// Runs `edit` on the open session, then redraws.
    fn edit_mapping<R>(&self, edit: impl FnOnce(&mut Session) -> R) -> Option<R> {
        let out = edit(self.state.borrow_mut().mapping.as_mut()?);
        self.draw_mapping();
        Some(out)
    }

    /// Closes the window and reports the outcome; Apply is refused while the plan has an error.
    fn finish_mapping(&self, apply: bool) {
        let session = {
            let mut s = self.state.borrow_mut();
            if apply && s.mapping.as_ref().is_some_and(|m| m.fit.result().is_err()) {
                return;
            }
            s.mapping.take()
        };
        let Some(mut session) = session else { return };
        self.with_mapping(|m| {
            m.set_open(false);
            // The next window must not hand its first focus to a key of this one.
            m.set_focus_key("".into());
        });
        let outcome = apply.then(|| session.fit.outcome());
        if let Some(done) = session.on_done.take() {
            done(outcome);
        }
    }

    fn mapping_press(&self, board: i32, key: Option<KeyId>) {
        self.edit_mapping(|s| {
            let Some(key) = key else { return };
            s.cursor[board as usize] = Some(key);
            if board == 0 {
                s.fit.select(key);
            } else {
                s.fit.click_target(key);
            }
        });
    }

    fn mapping_key_at(&self, board: i32, point: (f32, f32)) -> Option<KeyId> {
        let s = self.state.borrow();
        let fit = &s.mapping.as_ref()?.fit;
        let layout = if board == 0 {
            fit.source()
        } else {
            &fit.target().layout
        };
        geometry::key_at(layout, point)
    }

    fn mapping_arrow(&self, board: i32, dir: i32) {
        let dir = [Dir::Up, Dir::Down, Dir::Left, Dir::Right][dir.clamp(0, 3) as usize];
        self.edit_mapping(|s| {
            let layout = if board == 0 {
                s.fit.source()
            } else {
                &s.fit.target().layout
            };
            let next = geometry::neighbor(layout, s.cursor[board as usize], dir);
            s.cursor[board as usize] = next.or(s.cursor[board as usize]);
        });
    }

    fn mapping_cursor(&self, board: i32) -> Option<KeyId> {
        self.state.borrow().mapping.as_ref()?.cursor[board as usize]
    }

    pub(crate) fn wire_mapping(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let model = window.global::<Mapping>();
        macro_rules! on {
            ($register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = self.me.clone();
                model.$register(move |$($arg),*| {
                    if let Some($a) = weak.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_board_down, |a, board, x, y| {
            let key = a.mapping_key_at(board, (x, y));
            a.mapping_press(board, key);
        });
        on!(on_board_arrow, |a, board, dir| a.mapping_arrow(board, dir));
        on!(on_board_activate, |a, board| {
            let key = a.mapping_cursor(board);
            a.mapping_press(board, key);
        });
        on!(on_chip_clicked, |a, key| {
            if let Ok(key) = key.parse::<KeyId>() {
                a.edit_mapping(|s| s.fit.lists_missing().then(|| s.fit.select(key)));
            }
        });
        on!(on_chip_drop, |a, key| {
            if let Ok(key) = key.parse::<KeyId>() {
                a.edit_mapping(|s| s.fit.drop_key(key));
            }
        });
        on!(on_group_action, |a, index| {
            a.edit_mapping(|s| {
                if let Some(Some(region)) = s.groups.get(index as usize).copied() {
                    s.fit.toggle_drop_region(region);
                }
            });
        });
        on!(on_accept_selected, |a| {
            a.edit_mapping(|s| s.fit.selected().is_some_and(|k| s.fit.accept(k)));
        });
        on!(on_drop_selected, |a| {
            a.edit_mapping(|s| s.fit.toggle_drop_selected());
        });
        on!(on_delete_pressed, |a| {
            a.edit_mapping(|s| s.fit.drop_selected());
        });
        on!(on_accept_all, |a| {
            a.edit_mapping(|s| s.fit.accept_all());
        });
        on!(on_drop_all, |a| {
            a.edit_mapping(|s| s.fit.drop_open());
        });
        on!(on_reset, |a| {
            a.edit_mapping(|s| s.fit.reset());
        });
        on!(on_fill_toggled, |a, on| {
            a.edit_mapping(|s| s.fit.set_fill_new_keys(on));
        });
        on!(on_target_picked, |a, index| {
            // The keyboard stays on the select (↑/↓ step the targets): no focus request, and the old request is
            // cleared so the chips made by the redraw below do not take the focus when they are created.
            a.with_mapping(|m| m.set_focus_key("".into()));
            let changed = a.edit_mapping(|s| {
                s.fit.set_target(index as usize).then(|| {
                    s.cursor = [None; 2];
                    s.good = s.fit.layers().to_vec();
                })
            });
            if changed.flatten().is_some() {
                a.show_boards();
            }
        });
        on!(on_list_resized, |a, width| {
            // Kept with no window open too: the next one starts from it.
            a.with_mapping(|m| m.set_list_w(width));
            let changed = a
                .state
                .borrow_mut()
                .mapping
                .as_mut()
                .is_some_and(|s| std::mem::replace(&mut s.list_w, width) != width);
            if changed {
                a.draw_mapping();
            }
        });
        on!(on_apply, |a| a.finish_mapping(true));
        on!(on_cancel, |a| a.finish_mapping(false));
        on!(on_escape, |a| {
            if a.edit_mapping(|s| s.fit.clear_selection()) != Some(true) {
                a.finish_mapping(false);
            }
        });
    }
}
