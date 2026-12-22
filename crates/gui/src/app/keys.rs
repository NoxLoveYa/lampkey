//! Keys: which keys a layer lights. A mask names whole keys, so the space bar is one key however many lights it has.

use std::collections::BTreeSet;

use led_core::{KeyId, Layer, Layout, effect::MAX_MASK_KEYS, key::in_set};
use slint::{ComponentHandle, SharedString};

use super::{
    App,
    area::{Area, on},
    canvas,
    customise::layer_name,
    paint::lights,
    stage::{StageInput, StageView},
};
use crate::{Choice, KeysUi, MainWindow, Screen, draft::Draft, geometry};

/// The area `keys`: `ui/keys`.
pub(crate) struct Keys;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct KeysState {
    drag: Option<Drag>,
}

/// A press that goes over the keys.
#[derive(Clone, Copy)]
struct Drag {
    last: (f32, f32),
    /// Whether it adds or takes out. The first key it meets decides.
    adds: Option<bool>,
}

impl Area for Keys {
    fn wire(&self, app: &App, window: &MainWindow) {
        canvas::wire(app, window);
        let ui = window.global::<KeysUi<'_>>();
        on!(app, ui, on_set_clicked, |a, i| a.set_clicked(i as usize));
        on!(app, ui, on_swap, |a| a.edit_chosen(|chosen, all| {
            *chosen = all.difference(chosen).copied().collect();
        }));
        on!(app, ui, on_none, |a| a
            .edit_chosen(|chosen, _| chosen.clear()));
    }

    fn opened(&self, app: &App, _: Screen) {
        app.sync_keys();
        app.refresh_stage();
    }

    fn closed(&self, app: &App, _: Screen) {
        app.state.borrow_mut().keys.drag = None;
    }

    fn parent(&self, _: &App, _: Screen) -> Option<Screen> {
        Some(Screen::Customise)
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        let mut view = app.layer_stage();
        let s = app.state.borrow();
        let layer = s.draft.as_ref().and_then(Draft::selected_layer);
        if let (Some(layout), Some(layer)) = (&s.layout, layer) {
            view.interactive = true;
            view.name = format!("Keys of {}", layer_name(layer));
            if layer.mask.is_some() {
                view.selected = lights(layout, &chosen(layer, &whole(layout)));
                view.bright = Some(view.selected.clone());
            }
        }
        view
    }

    fn stage_input(&self, app: &App, input: StageInput) {
        match input {
            StageInput::Down { at, .. } => {
                app.state.borrow_mut().keys.drag = Some(Drag {
                    last: at,
                    adds: None,
                });
                app.drag_keys(at);
            }
            StageInput::Move {
                at, pressed: true, ..
            } => app.drag_keys(at),
            StageInput::Up { .. } => app.state.borrow_mut().keys.drag = None,
            StageInput::Act(key) => app.edit_chosen(|chosen, _| {
                let key = key.base();
                if !chosen.remove(&key) {
                    chosen.insert(key);
                }
            }),
            StageInput::Move { .. } | StageInput::Leave | StageInput::Cursor(_) => {}
        }
    }

    fn draft_changed(&self, app: &App, _: bool) {
        app.sync_keys();
        if app.state.borrow().screen == Screen::Keys {
            app.refresh_stage();
        }
    }

    fn layout_changed(&self, app: &App) {
        app.sync_keys();
    }
}

/// The keys of the board; a space bar with several lights is one.
fn whole(layout: &Layout) -> BTreeSet<KeyId> {
    layout.keys.iter().map(|k| k.id.base()).collect()
}

/// The keys of the board, `all`, that `layer` lights.
fn chosen(layer: &Layer, all: &BTreeSet<KeyId>) -> BTreeSet<KeyId> {
    match &layer.mask {
        None => all.clone(),
        Some(mask) => all.iter().copied().filter(|&k| in_set(mask, k)).collect(),
    }
}

/// The mask for the keys `chosen` of the board `all`. Every key is no mask. Keys of `old` that this board lacks stay:
/// the look may be for another one as well.
fn mask_of(
    chosen: BTreeSet<KeyId>,
    all: &BTreeSet<KeyId>,
    old: Option<&BTreeSet<KeyId>>,
) -> Option<BTreeSet<KeyId>> {
    if chosen == *all {
        return None;
    }
    let others = old
        .into_iter()
        .flatten()
        .filter(|k| !all.contains(&k.base()));
    let room = MAX_MASK_KEYS.saturating_sub(chosen.len());
    let others: Vec<KeyId> = others.copied().take(room).collect();
    Some(chosen.into_iter().chain(others).collect())
}

/// "All keys", "12 keys".
pub(super) fn keys_text(layer: &Layer, layout: Option<&Layout>) -> String {
    let Some(mask) = &layer.mask else {
        return "All keys".to_owned();
    };
    let count = match layout {
        Some(layout) => chosen(layer, &whole(layout)).len(),
        None => mask.iter().map(|k| k.base()).collect::<BTreeSet<_>>().len(),
    };
    match count {
        0 => "No keys".to_owned(),
        1 => "1 key".to_owned(),
        n => format!("{n} keys"),
    }
}

const SETS: [&str; 6] = [
    "Letters",
    "Numbers",
    "WASD",
    "Arrows",
    "F keys",
    "Modifiers",
];

fn belongs(set: &str, key: KeyId) -> bool {
    use KeyId::*;
    let id = key.to_string();
    match set {
        "Letters" => id.strip_prefix("Key").is_some_and(|rest| rest.len() == 1),
        "Numbers" => id.starts_with("Digit"),
        "WASD" => matches!(key, KeyW | KeyA | KeyS | KeyD),
        "Arrows" => id.starts_with("Arrow"),
        "F keys" => id
            .strip_prefix('F')
            .is_some_and(|rest| rest.parse::<u8>().is_ok()),
        _ => {
            let sides = ["Shift", "Control", "Alt", "Meta"];
            sides.iter().any(|m| id.starts_with(m)) || matches!(key, Fn | CapsLock | Tab)
        }
    }
}

/// The sets the board has, with their keys.
fn sets(all: &BTreeSet<KeyId>) -> Vec<(&'static str, BTreeSet<KeyId>)> {
    SETS.iter()
        .map(|&set| {
            let keys = all.iter().copied().filter(|&k| belongs(set, k));
            (set, keys.collect::<BTreeSet<_>>())
        })
        .filter(|(_, keys)| !keys.is_empty())
        .collect()
}

impl App {
    /// Edits which keys of the board the selected layer lights.
    fn edit_chosen(&self, edit: impl FnOnce(&mut BTreeSet<KeyId>, &BTreeSet<KeyId>)) {
        let mask = {
            let s = self.state.borrow();
            let layer = s.draft.as_ref().and_then(Draft::selected_layer);
            let (Some(layout), Some(layer)) = (&s.layout, layer) else {
                return;
            };
            let all = whole(layout);
            let mut keys = chosen(layer, &all);
            let before = keys.clone();
            edit(&mut keys, &all);
            if keys == before {
                return;
            }
            mask_of(keys, &all, layer.mask.as_ref())
        };
        self.edit_selected(true, |l| l.mask = mask);
    }

    /// The press goes on to `at`: the keys on the way are added or taken out.
    fn drag_keys(&self, at: (f32, f32)) {
        let (met, adds) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let layer = s.draft.as_ref().and_then(Draft::selected_layer);
            let (Some(drag), Some(layout), Some(layer)) = (&mut s.keys.drag, &s.layout, layer)
            else {
                return;
            };
            let from = std::mem::replace(&mut drag.last, at);
            let keys = geometry::keys_on_segment(layout, from, at);
            let met: Vec<KeyId> = keys.into_iter().map(KeyId::base).collect();
            let Some(first) = met.first() else { return };
            let lit = || chosen(layer, &whole(layout)).contains(first);
            let adds = *drag.adds.get_or_insert_with(|| !lit());
            (met, adds)
        };
        self.edit_chosen(|chosen, _| {
            for key in met {
                if adds {
                    chosen.insert(key);
                } else {
                    chosen.remove(&key);
                }
            }
        });
    }

    /// "All keys", or a set: it is added, or taken out when all of it is there. With every key on, a set begins a
    /// choice of its own.
    fn set_clicked(&self, i: usize) {
        self.edit_chosen(|chosen, all| {
            let Some(i) = i.checked_sub(1) else {
                chosen.clone_from(all);
                return;
            };
            let Some((_, keys)) = sets(all).into_iter().nth(i) else {
                return;
            };
            if chosen == all {
                *chosen = keys;
            } else if keys.is_subset(chosen) {
                chosen.retain(|k| !keys.contains(k));
            } else {
                chosen.extend(keys);
            }
        });
    }

    fn sync_keys(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<KeysUi<'_>>();
        let s = self.state.borrow();
        let layer = s.draft.as_ref().and_then(Draft::selected_layer);
        ui.set_title(match layer {
            Some(layer) => format!("Keys of {}", layer_name(layer)).into(),
            None => SharedString::from("Keys"),
        });
        let (Some(layer), Some(layout)) = (layer, &s.layout) else {
            ui.set_ready(false);
            ui.set_count(SharedString::new());
            ui.set_hint(
                if layer.is_none() {
                    "This look has no layers yet."
                } else {
                    "Connect a keyboard to choose its keys."
                }
                .into(),
            );
            return;
        };
        let all = whole(layout);
        let chosen = chosen(layer, &all);
        ui.set_ready(true);
        ui.set_count(format!("{} of {} keys", chosen.len(), all.len()).into());
        ui.set_any_chosen(!chosen.is_empty());
        ui.set_hint(
            if layer.mask.is_none() {
                "The layer shows on every key. Click a key, or drag across several, to take it out."
            } else if chosen.is_empty() {
                "The layer shows on no key. Click a key, or drag across several, to add it."
            } else {
                "The layer shows on the ringed keys only. Click a key, or drag across several, to add or remove it."
            }
            .into(),
        );
        let sets = sets(&all);
        let every = layer.mask.is_none();
        let on: Vec<bool> = std::iter::once(every)
            .chain(
                sets.iter()
                    .map(|(_, keys)| !every && keys.is_subset(&chosen)),
            )
            .collect();
        ui.set_sets_on(on.as_slice().into());
        let names: Vec<SharedString> = std::iter::once("All keys")
            .chain(sets.iter().map(|&(name, _)| name))
            .map(SharedString::from)
            .collect();
        let shown = ui.get_sets();
        // The same chips keep the focus.
        if !slint::Model::iter(&shown)
            .map(|c| c.text)
            .eq(names.iter().cloned())
        {
            let chips: Vec<Choice> = names
                .into_iter()
                .map(|text| Choice {
                    text,
                    ..Choice::default()
                })
                .collect();
            ui.set_sets(chips.as_slice().into());
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec};

    use super::*;
    use crate::sample;

    fn keys(ids: &[KeyId]) -> BTreeSet<KeyId> {
        ids.iter().copied().collect()
    }

    #[test]
    fn every_key_is_no_mask_and_keys_of_other_boards_stay() {
        use KeyId::*;
        let all = keys(&[KeyA, KeyS, Space]);
        assert_eq!(mask_of(all.clone(), &all, None), None);
        assert_eq!(mask_of(keys(&[KeyA]), &all, None), Some(keys(&[KeyA])));
        let old = keys(&[KeyS, ArrowUp, SpaceLed(2)]);
        assert_eq!(
            mask_of(keys(&[KeyA]), &all, Some(&old)),
            Some(keys(&[KeyA, ArrowUp])),
            "S and the bar are of this board and were taken out"
        );
        assert_eq!(mask_of(all.clone(), &all, Some(&old)), None);
        let many: BTreeSet<KeyId> = (0..MAX_MASK_KEYS as u16).map(Grid).collect();
        let mask = mask_of(keys(&[KeyA]), &all, Some(&many)).unwrap();
        assert_eq!(
            mask.len(),
            MAX_MASK_KEYS,
            "never more than a layer may have"
        );
        assert!(mask.contains(&KeyA));
    }

    #[test]
    fn the_bar_is_one_key() {
        let layout = sample::ansi_60(false);
        let all = whole(&layout);
        let mut layer = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        assert_eq!(keys_text(&layer, Some(&layout)), "All keys");
        layer.mask = Some(keys(&[KeyId::SpaceLed(2), KeyId::KeyA]));
        assert_eq!(
            chosen(&layer, &all),
            keys(&[KeyId::Space, KeyId::KeyA]),
            "one light of it is the bar"
        );
        assert_eq!(keys_text(&layer, Some(&layout)), "2 keys");
        layer.mask = Some(keys(&[KeyId::SpaceLed(1), KeyId::SpaceLed(2)]));
        assert_eq!(keys_text(&layer, None), "1 key");
        layer.mask = Some(BTreeSet::new());
        assert_eq!(keys_text(&layer, None), "No keys");
    }

    #[test]
    fn only_the_sets_a_board_has() {
        let names = |all: &BTreeSet<KeyId>| -> Vec<&str> {
            sets(all).into_iter().map(|(name, _)| name).collect()
        };
        let small = whole(&sample::ansi_60(false));
        assert_eq!(names(&small), ["Letters", "Numbers", "WASD", "Modifiers"]);
        let letters = &sets(&small)[0].1;
        assert_eq!(letters.len(), 26);
        let mut large = small.clone();
        large.extend([KeyId::ArrowUp, KeyId::F1, KeyId::F12]);
        assert_eq!(names(&large), SETS);
        assert_eq!(sets(&large)[4].1, keys(&[KeyId::F1, KeyId::F12]));
        assert!(names(&keys(&[KeyId::Grid(3)])).is_empty());
    }
}
