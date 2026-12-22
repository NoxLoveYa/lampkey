//! The page of one preset (`docs/DESIGN.md` 5.8): the preset on the stage, its facts, and what can be done with it.

use std::rc::Rc;

use led_core::{EffectSpec, Layer, Layout, Rgb};
use slint::{ComponentHandle, Image, ModelRc, VecModel};

use super::{
    super::{
        App, State,
        anim::with_layout,
        area::on,
        stage::{Source as Shows, StageView, to_color},
    },
    card::{Looks, Mark, board_name, facts, getting_text, needs_text, places_text},
    files::Do,
};
use crate::{
    Icons, MainWindow, MenuRow, PresetUi, Screen,
    online::Failure,
    preset_list::{Card, Mood},
    presets::{Entry, Fetch, Source},
};

/// This many colours have a dot, and this many effects a name; the rest is a number.
const DOTS: usize = 7;
const NAMES: usize = 3;

/// The line under the name.
#[derive(Default)]
struct Sub {
    text: String,
    mark: Option<Mark>,
    /// It is trouble, not the description.
    strong: bool,
    /// "Try again" after it.
    again: bool,
}

/// What the page shows of a preset.
struct Detail {
    title: String,
    sub: Sub,
    rows: Vec<(Do, bool, String)>,
    can_save: bool,
    save_tip: &'static str,
    /// Empty: a file that cannot be read has nothing to do.
    main: &'static str,
    main_tip: String,
    usable: bool,
    facts: Option<Facts>,
    on_keyboard: bool,
    saved: bool,
    moods: Vec<Mood>,
    typing: bool,
    steps: bool,
}

struct Facts {
    made_label: String,
    made: String,
    dots: Vec<Rgb>,
    more: usize,
    fit: String,
    fit_mark: Mark,
    by: String,
}

/// The colours of `layers`, each once, in their order.
fn colors(layers: &[Layer]) -> Vec<Rgb> {
    let mut out: Vec<Rgb> = Vec::new();
    let mut take = |c: Rgb| {
        if c != Rgb::BLACK && !out.contains(&c) {
            out.push(c);
        }
    };
    for layer in layers {
        match &layer.effect {
            EffectSpec::Paint { keys } => keys.values().for_each(|&c| take(c)),
            spec => spec
                .colors()
                .unwrap_or_default()
                .iter()
                .for_each(|&c| take(c)),
        }
    }
    out
}

/// The dots of `colors`: all of them, or as many as fit, spread over the whole list. And how many have no dot.
fn dots(colors: &[Rgb]) -> (Vec<Rgb>, usize) {
    if colors.len() <= DOTS {
        return (colors.to_vec(), 0);
    }
    let spread = (0..DOTS).map(|i| colors[i * (colors.len() - 1) / (DOTS - 1)]);
    (spread.collect(), colors.len() - DOTS)
}

/// "Effect" over "Candy wave", "3 layers" over the names of their effects.
fn made_of(card: &Card, layers: Option<usize>) -> (String, String) {
    let more = card.effects.len().saturating_sub(NAMES);
    let mut names = card.effects[..card.effects.len() - more].join(", ");
    if more > 0 {
        names.push_str(&format!(" +{more}"));
    }
    match layers {
        Some(n) if n > 1 && names.is_empty() => ("Layers".to_owned(), n.to_string()),
        Some(n) if n > 1 => (format!("{n} layers"), names),
        _ => ("Effect".to_owned(), names),
    }
}

fn sub_of(entry: &Entry, card: Option<&Card>, offline: bool) -> Sub {
    let trouble = |text: String, again: bool| Sub {
        text,
        mark: Some(Mark::Alert),
        strong: true,
        again,
    };
    let Some(card) = card else {
        let why = entry.item.as_ref().err();
        return match why {
            Some(why) if !why.newer => {
                trouble(format!("This file can't be used: {}", why.why), false)
            }
            _ => trouble(format!("{}.", needs_text("")), false),
        };
    };
    let fetch = entry.online.as_ref().map(|r| &r.fetch);
    match fetch {
        _ if card.needs.is_some() => {}
        Some(Fetch::Downloading(percent)) => {
            return Sub {
                text: getting_text(*percent),
                mark: Some(Mark::Download),
                ..Sub::default()
            };
        }
        Some(Fetch::Failed(failure)) if *failure != Failure::Offline => {
            return trouble(failure.text(), *failure == Failure::Damaged);
        }
        Some(Fetch::Idle | Fetch::Failed(_)) if offline => {
            return trouble(
                "Not on this computer yet. It needs a connection.".to_owned(),
                true,
            );
        }
        _ => {}
    }
    Sub {
        text: card.description.clone().unwrap_or_default(),
        ..Sub::default()
    }
}

fn detail(s: &mut State) -> Option<Detail> {
    let looks = Looks::of(s);
    let entry = s.presets.entry(s.presets.selected.as_deref()?)?.clone();
    let layout = s.layout.as_ref();
    s.presets.shelf.for_layout(layout);
    let placed = s.presets.shelf.of(&entry, layout);
    let card = facts(&entry);
    let offline = s.presets.online.offline();
    let sub = sub_of(&entry, card.as_ref(), offline);
    let steps = s.presets.neighbours().len() > 1;
    let own = entry.source == Source::Yours;
    let Some(card) = card else {
        return Some(Detail {
            title: entry.title.clone(),
            sub,
            rows: if own {
                vec![(Do::Delete, true, String::new())]
            } else {
                Vec::new()
            },
            can_save: false,
            save_tip: "",
            main: "",
            main_tip: String::new(),
            usable: false,
            facts: None,
            on_keyboard: false,
            saved: false,
            moods: Vec::new(),
            typing: false,
            steps,
        });
    };
    let preset = entry.preset();
    // An online preset without its file is had by its buttons, unless that cannot work now.
    let reach = preset.is_some()
        || entry.online.as_ref().is_some_and(|r| match &r.fetch {
            Fetch::Cached => true,
            // Pressed once, the button waits for the file with the person.
            Fetch::Downloading(_) => !s.presets.online.awaited(&r.index.id),
            Fetch::Failed(why) => !offline && *why == Failure::Damaged,
            _ => !offline,
        });
    let usable = card.needs.is_none() && reach;
    let on_keyboard = looks.wears(&entry, &placed.layers);
    let saved = looks.has(&card.name);
    let (main, main_tip) = if on_keyboard {
        ("Customise", String::new())
    } else {
        let tip = match &card.needs {
            Some(version) => needs_text(version),
            None if !usable => sub.text.clone(),
            None => String::new(),
        };
        let main = if placed.homeless > 0 && card.needs.is_none() {
            "Choose keys"
        } else {
            "Use"
        };
        (main, tip)
    };

    let paints = match (preset, &entry.online) {
        (Some(preset), _) => preset.needs_mapping(),
        (None, Some(remote)) => !remote.index.keys.is_empty(),
        _ => false,
    };
    let mut rows = Vec::new();
    let layers = match (preset, &entry.online) {
        (Some(preset), _) => Some(preset.layers.len()),
        (None, Some(remote)) => remote.index.layers,
        _ => None,
    };
    if layers.is_none_or(|n| n == 1) {
        let room = s.draft.as_ref().is_some_and(|d| d.can_add());
        let sub = if s.draft.is_some() && !room {
            "The look on your keyboard is full".to_owned()
        } else {
            s.draft
                .as_ref()
                .map(|d| format!("To {}", d.profile().name))
                .unwrap_or_default()
        };
        rows.push((Do::AddLayer, preset.is_some() && room, sub));
    }
    let why_not = if paints {
        "Give painted keys another place"
    } else {
        "It works on every key"
    };
    rows.push((
        Do::ChooseKeys,
        paints && usable && layout.is_some(),
        why_not.to_owned(),
    ));
    rows.push((Do::Export, preset.is_some(), String::new()));
    if own {
        rows.push((Do::Rename, true, String::new()));
        rows.push((Do::Delete, true, String::new()));
    }

    let (made_label, made) = made_of(&card, layers);
    let all = match (preset, &entry.online) {
        (Some(preset), _) => colors(&preset.layers),
        (None, Some(remote)) => remote.index.colors.clone(),
        _ => Vec::new(),
    };
    let (dots, more) = dots(&all);
    let (fit, fit_mark) = match (&card.needs, layout) {
        (Some(_), _) => ("Needs a newer app".to_owned(), Mark::Clock),
        (None, None) => ("Not connected".to_owned(), Mark::None),
        (None, Some(_)) if placed.homeless > 0 => (places_text(placed.homeless), Mark::Alert),
        (None, Some(l)) => (format!("Fits the {}", board_name(l)), Mark::Check),
    };
    let by = match (&card.author, own) {
        (Some(author), _) => author.clone(),
        (None, true) => "You".to_owned(),
        (None, false) => "Not named".to_owned(),
    };
    Some(Detail {
        title: card.name.clone(),
        rows,
        can_save: usable,
        save_tip: if usable { "" } else { "It can't be used now" },
        main,
        main_tip,
        usable: usable || on_keyboard,
        facts: Some(Facts {
            made_label,
            made,
            dots,
            more,
            fit,
            fit_mark,
            by,
        }),
        on_keyboard,
        saved,
        moods: moods(&card),
        typing: card.typing,
        steps,
        sub,
    })
}

/// The moods with a tag. What reacts to typing has a sentence instead.
fn moods(card: &Card) -> Vec<Mood> {
    let moods = Mood::ALL.into_iter();
    moods
        .filter(|m| *m != Mood::Typing && m.has(card))
        .collect()
}

impl super::PresetsState {
    /// The presets that previous and next step through: those of the page, or all of this computer when the opened
    /// one is not on it.
    fn neighbours(&self) -> Vec<String> {
        let keys = &self.page.keys;
        if self.selected.as_ref().is_some_and(|k| keys.contains(k)) {
            return keys.clone();
        }
        let every = self.builtin.iter().chain(&self.yours);
        every.map(|e| e.key.clone()).collect()
    }
}

impl App {
    pub(super) fn wire_detail(&self, window: &MainWindow) {
        let ui = window.global::<PresetUi<'_>>();
        on!(self, ui, on_sub_clicked, |a| {
            // The file is had again, for nothing else than to have it.
            a.online_again();
        });
        on!(self, ui, on_picked, |a, i| a.detail_picked(i));
        on!(self, ui, on_save, |a| a.save_selected());
        on!(self, ui, on_main_clicked, |a| a.detail_main());
        on!(self, ui, on_mood_picked, |a, i| {
            let mood = {
                let mut s = a.state.borrow_mut();
                let moods = detail(&mut s).map(|d| d.moods).unwrap_or_default();
                usize::try_from(i).ok().and_then(|i| moods.get(i).copied())
            };
            if let Some(mood) = mood {
                a.browse_mood(mood);
            }
        });
        on!(self, ui, on_step, |a, by| a.step(by));
    }

    fn detail_picked(&self, i: i32) {
        let picked = {
            let mut s = self.state.borrow_mut();
            let rows = detail(&mut s).map(|d| d.rows).unwrap_or_default();
            usize::try_from(i).ok().and_then(|i| rows.get(i).cloned())
        };
        let entry = {
            let s = self.state.borrow();
            let key = s.presets.selected.as_deref();
            key.and_then(|k| s.presets.entry(k)).cloned()
        };
        if let (Some((what, true, _)), Some(entry)) = (picked, entry) {
            self.do_with(what, &entry);
        }
    }

    /// Use, Choose keys or Customise: what the button says.
    fn detail_main(&self) {
        let main = {
            let mut s = self.state.borrow_mut();
            detail(&mut s).filter(|d| d.usable).map(|d| d.main)
        };
        match main {
            Some("Customise") => self.go(Screen::Customise),
            Some("Choose keys") => self.choose_keys(),
            Some("Use") => self.use_selected(),
            _ => {}
        }
    }

    /// The preset before or after the opened one; the list goes round.
    fn step(&self, by: i32) {
        let to = {
            let s = self.state.borrow();
            let keys = s.presets.neighbours();
            let at = keys
                .iter()
                .position(|k| Some(k) == s.presets.selected.as_ref());
            let n = keys.len() as i32;
            let to = at.map_or(0, |at| (at as i32 + by).rem_euclid(n.max(1)));
            keys.into_iter().nth(to as usize)
        };
        if let Some(to) = to {
            self.open_preset(&to);
        }
    }

    /// The stage: the preset on the keyboard in use, or on the sample one. Of an online preset without its file the
    /// colours the list has, on the same keyboard, so that nothing jumps when the file comes.
    pub(super) fn preset_stage(&self) -> StageView {
        let mut s = self.state.borrow_mut();
        let s = &mut *s;
        let layout = s.layout.as_ref();
        s.presets.shelf.for_layout(layout);
        let entry = s
            .presets
            .selected
            .as_deref()
            .and_then(|k| s.presets.entry(k));
        let entry = entry.cloned();
        let layers = match &entry {
            Some(entry) => s.presets.shelf.of(entry, layout).layers.to_vec(),
            None => Vec::new(),
        };
        StageView {
            source: Shows::Layers {
                layout: Rc::new(with_layout(layout, Layout::clone)),
                layers,
            },
            name: entry.map_or_else(String::new, |e| format!("{} on a keyboard", e.title)),
            ..StageView::default()
        }
    }

    /// Writes the page of the opened preset.
    pub(super) fn sync_detail(&self) {
        let view = detail(&mut self.state.borrow_mut());
        let (Some(view), Some(window)) = (view, self.window.upgrade()) else {
            return;
        };
        let icons = window.global::<Icons<'_>>();
        let ui = window.global::<PresetUi<'_>>();
        ui.set_title(view.title.into());
        ui.set_sub(view.sub.text.into());
        ui.set_sub_icon(view.sub.mark.map(|m| m.glyph(&icons)).unwrap_or_default());
        ui.set_sub_strong(view.sub.strong);
        ui.set_sub_action(if view.sub.again { "Try again" } else { "" }.into());
        let rows = view.rows.into_iter().map(|(what, enabled, sub)| MenuRow {
            sub: sub.into(),
            disabled: !enabled,
            ..what.row(&icons)
        });
        ui.set_rows(ModelRc::new(VecModel::from_iter(rows)));
        ui.set_save_shown(!view.saved && view.facts.is_some());
        ui.set_save_enabled(view.can_save);
        ui.set_save_tip(view.save_tip.into());
        ui.set_main(view.main.into());
        ui.set_main_enabled(view.usable);
        ui.set_main_tip(view.main_tip.into());
        ui.set_readable(view.facts.is_some());
        if let Some(facts) = view.facts {
            ui.set_made_label(facts.made_label.into());
            ui.set_made(facts.made.into());
            let dots = facts.dots.into_iter().map(to_color);
            ui.set_dots(ModelRc::new(VecModel::from_iter(dots)));
            let more = (facts.more > 0).then(|| format!("+{}", facts.more));
            ui.set_more(more.unwrap_or_default().into());
            ui.set_fit(facts.fit.into());
            ui.set_fit_icon(facts.fit_mark.glyph(&icons));
            ui.set_by(facts.by.into());
        }
        ui.set_on_keyboard(view.on_keyboard);
        ui.set_saved(view.saved);
        let moods = view.moods.into_iter().map(|m| m.label().into());
        ui.set_moods(ModelRc::new(VecModel::from_iter(moods)));
        ui.set_typing(view.typing);
        ui.set_steps(view.steps);
    }

    /// The download of `key` came this far: its line on the page of cards or on its own page says so. Nothing else
    /// is built again for every percent.
    pub(crate) fn download_moved(&self, key: &str, percent: u8) {
        let text = getting_text(percent);
        let (screen, opened) = {
            let s = self.state.borrow();
            (s.screen, s.presets.selected.as_deref() == Some(key))
        };
        match screen {
            Screen::Presets => self.sync_card_line(key, &text),
            Screen::Preset if opened => {
                if let Some(window) = self.window.upgrade() {
                    window.global::<PresetUi>().set_sub(text.into());
                }
            }
            _ => {}
        }
    }
}

// ---- Before v3 ----
// shortcut: `anim.rs`, which another change owns, still asks for the moving picture of the old detail card. There is
// none; remove these together with what asks.

pub(crate) struct Stage {
    pub(crate) layout: Layout,
    pub(crate) layers: Vec<Layer>,
}

impl State {
    pub(crate) fn playing_preset(&self, _playing: Option<&str>) -> Option<(String, Option<Stage>)> {
        None
    }
}

impl App {
    pub(crate) fn preset_preview_size(&self) -> (u32, u32) {
        (1, 1)
    }

    pub(crate) fn preset_preview_dark(&self) -> bool {
        true
    }

    pub(crate) fn show_preset_preview(&self, _image: Image) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset_list::built_in;

    #[test]
    fn many_colours_are_seven_dots_from_first_to_last_and_a_number() {
        let shade = |n: u8| Rgb::new(n, 0, 0);
        let few: Vec<Rgb> = (1..=7).map(shade).collect();
        assert_eq!(dots(&few), (few.clone(), 0));
        let many: Vec<Rgb> = (1..=20).map(shade).collect();
        let (shown, more) = dots(&many);
        assert_eq!((shown.len(), more), (7, 13));
        assert_eq!((shown[0], shown[6]), (shade(1), shade(20)));
        assert_eq!(dots(&[]), (Vec::new(), 0));
    }

    #[test]
    fn a_colour_counts_once_and_off_is_none() {
        let layer = Layer::new(EffectSpec::Paint {
            keys: [
                (led_core::KeyId::KeyA, Rgb::WHITE),
                (led_core::KeyId::KeyB, Rgb::BLACK),
                (led_core::KeyId::KeyC, Rgb::WHITE),
            ]
            .into(),
        });
        assert_eq!(colors(&[layer.clone(), layer]), [Rgb::WHITE]);
    }

    #[test]
    fn the_first_fact_names_the_effect_or_the_layers() {
        let of = |id: &str| {
            let preset = built_in(id).unwrap();
            made_of(&Card::of(&preset), Some(preset.layers.len()))
        };
        assert_eq!(of("effect/candy").0, "Effect");
        assert!(of("profile/wasd-focus").0.ends_with("layers"));
        let mut card = Card::of(&built_in("effect/candy").unwrap());
        card.effects = ["A", "B", "C", "D", "E"].map(str::to_owned).to_vec();
        assert_eq!(
            made_of(&card, Some(5)),
            ("5 layers".to_owned(), "A, B, C +2".to_owned())
        );
        // The online list says how many layers there are, not which.
        card.effects.clear();
        assert_eq!(
            made_of(&card, Some(4)),
            ("Layers".to_owned(), "4".to_owned())
        );
    }
}
