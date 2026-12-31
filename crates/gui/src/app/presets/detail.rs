//! The page of one preset (`docs/DESIGN.md` 5.8): the preset on the stage, its facts, and what can be done with it.

use std::rc::Rc;

use led_core::{APP_VERSION, EffectSpec, KeyId, Layer, Layout, Rgb, preset::Preset};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    super::{
        App, State,
        area::on,
        layer_presets::offered,
        layers::ground,
        stage::{Source as Shows, StageView, to_color},
    },
    card::{Looks, Mark, board_name, getting_text, misfit_text, needs_text},
    files::Do,
    trying::Switch,
    wall::{Whose, facts},
};
use crate::{
    Icons, LayerRole, LedIcons, MainWindow, MenuRow, PresetUi, Screen, layer_view,
    online::Failure,
    preset_list::{Card, TAGS, plain_version},
    presets::{Entry, Fetch, Source, count},
    roles,
    sample::with_layout,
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
    main: String,
    /// It leads to where a newer Lampkey is.
    newer: bool,
    main_tip: String,
    usable: bool,
    facts: Option<Facts>,
    on_keyboard: bool,
    saved: bool,
    /// `None`: it is on the keyboard, or can't be used.
    switch: Option<Switch>,
    tags: Vec<&'static str>,
    line: String,
    /// Said in a narrow row instead.
    line_short: String,
    /// Its place in the list, and how many that has.
    position: (usize, usize),
}

struct Facts {
    parts: Vec<LayerRole>,
    made_label: String,
    made: String,
    dots: Vec<Rgb>,
    more: usize,
    fit_label: &'static str,
    fit: String,
    fit_mark: Mark,
    /// Keys have no place on this keyboard, and Choose keys gives them one.
    misfit: bool,
    /// It can now.
    can_place: bool,
    by: String,
    /// How many there are of the same person; 0 when nobody is named.
    by_count: usize,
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

/// "Base + Reactive" over the names of the layers, from the ground up as well. Of an online preset without its file
/// the list tells the effect, or else how many layers there are.
fn made_of(card: &Card, preset: Option<&Preset>, layers: Option<usize>) -> (String, String) {
    let mut names: Vec<String> = Vec::new();
    match preset {
        Some(preset) => {
            for layer in preset.layers.iter().rev() {
                let name = layer_view::title(layer);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        None => names.clone_from(&card.effects),
    }
    let label = roles::words(&card.parts);
    if names.is_empty() {
        let count = layers.map(|n| n.to_string());
        return ("Layers".to_owned(), count.unwrap_or_default());
    }
    let more = names.len().saturating_sub(NAMES);
    let mut text = names[..names.len() - more].join(", ");
    if more > 0 {
        text.push_str(&format!(" +{more}"));
    }
    (label, text)
}

/// So many tags have room beside the switch.
const MOST_TAGS: usize = 3;

/// The keys that go together, as a person calls them.
const GROUPS: [(&str, &[KeyId]); 4] = [
    ("F row", {
        use KeyId::*;
        &[F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12]
    }),
    ("arrows", {
        use KeyId::*;
        &[ArrowUp, ArrowLeft, ArrowDown, ArrowRight]
    }),
    ("numpad", {
        use KeyId::*;
        &[
            NumLock,
            Numpad0,
            Numpad1,
            Numpad2,
            Numpad3,
            Numpad4,
            Numpad5,
            Numpad6,
            Numpad7,
            Numpad8,
            Numpad9,
            NumpadDivide,
            NumpadMultiply,
            NumpadSubtract,
            NumpadAdd,
            NumpadEnter,
            NumpadDecimal,
        ]
    }),
    ("navigation keys", {
        use KeyId::*;
        &[
            Insert,
            Home,
            PageUp,
            Delete,
            End,
            PageDown,
            PrintScreen,
            ScrollLock,
            Pause,
        ]
    }),
];

/// What becomes of the painted keys `lacks` on `board`, and the same in short. `made_on`: the keyboard of the preset.
fn misfit_lines(lacks: &[KeyId], board: &Layout, made_on: Option<&str>) -> (String, String) {
    let name = board_name(board);
    // "an 80HE"
    let made = made_on.map(|made| {
        let vowel = made.starts_with(['8', 'A', 'E', 'I', 'O']);
        format!("Made on {} {made}. ", if vowel { "an" } else { "a" })
    });
    let made = made.unwrap_or_default();
    // A group is only missing when the keyboard has none of it.
    let missing = GROUPS.iter().filter(|(_, group)| {
        lacks.iter().any(|k| group.contains(k)) && !group.iter().any(|&k| board.covers(k))
    });
    let missing: Vec<_> = missing.collect();
    let told = |k: &KeyId| missing.iter().any(|(_, group)| group.contains(k));
    let long = if lacks.iter().all(told) {
        let names: Vec<String> = missing
            .iter()
            .map(|(name, _)| format!("no {name}"))
            .collect();
        let names = match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => names.concat(),
        };
        format!("{made}Your {name} has {names}, so those stay unlit.")
    } else {
        let keys = count(lacks.len(), "of its keys is", "of its keys are");
        format!("{made}{keys} not on your {name}, and stay unlit.")
    };
    let short = count(lacks.len(), "key stays", "keys stay");
    (long, format!("{made}{short} unlit here."))
}

/// The sentence at the foot of the page.
fn note(card: &Card, on_keyboard: bool) -> String {
    if card.over && !on_keyboard {
        "It has no base: Use lays it on your look.".to_owned()
    } else if card.typing() {
        "Key presses are never stored or sent.".to_owned()
    } else {
        String::new()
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
    if let Some(version) = &card.needs {
        let made_with = if version.is_empty() {
            "a newer Lampkey".to_owned()
        } else {
            format!("Lampkey {version}")
        };
        let mine = plain_version(APP_VERSION);
        return Sub {
            text: format!("Made with {made_with}. You have {mine}."),
            mark: Some(Mark::Clock),
            strong: true,
            again: false,
        };
    }
    let fetch = entry.online.as_ref().map(|r| &r.fetch);
    match fetch {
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

/// The opened preset.
fn opened(s: &mut State) -> Option<Detail> {
    let key = s.presets.selected.clone()?;
    detail(s, &key)
}

fn detail(s: &mut State, key: &str) -> Option<Detail> {
    let looks = Looks::of(s);
    let entry = s.presets.entry(key)?.clone();
    let layout = s.layout.as_ref();
    s.presets.shelf.for_layout(layout);
    let placed = s.presets.shelf.of(&entry, layout);
    let homeless = s.presets.shelf.homeless(&entry, layout);
    let card = facts(&entry);
    let offline = s.presets.online.offline();
    let sub = sub_of(&entry, card.as_ref(), offline);
    let position = {
        let keys = s.presets.neighbours();
        let at = keys.iter().position(|k| k == key);
        (at.map_or(0, |at| at + 1), keys.len())
    };
    let own = entry.source == Source::Yours;
    let Some(card) = card else {
        let newer = entry.item.as_ref().is_err_and(|why| why.newer);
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
            main: if newer { get_text("") } else { String::new() },
            newer,
            main_tip: String::new(),
            usable: newer,
            facts: None,
            on_keyboard: false,
            saved: false,
            switch: None,
            tags: Vec::new(),
            line: String::new(),
            line_short: String::new(),
            position,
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
    let on_keyboard = card.needs.is_none() && looks.wears(&entry, &placed.layers);
    let saved = looks.has(&entry, &placed.layers);
    let newer = card.needs.is_some();
    let (main, main_tip) = match &card.needs {
        Some(version) => (get_text(version), String::new()),
        None if on_keyboard => ("Customise".to_owned(), String::new()),
        None if usable => ("Use".to_owned(), String::new()),
        None => ("Use".to_owned(), sub.text.clone()),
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
    if layers.is_none_or(|n| n == 1) && (preset.is_none() || !offered(&entry).is_empty()) {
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
    let can_choose = paints && usable && layout.is_some();
    rows.push((Do::ChooseKeys, can_choose, why_not.to_owned()));
    if own {
        let for_all = "Put it in Presets for everyone".to_owned();
        rows.push((Do::Share, true, for_all));
    }
    rows.push((Do::Export, preset.is_some(), String::new()));
    if own {
        rows.push((Do::Rename, true, String::new()));
        rows.push((Do::Delete, true, String::new()));
    }

    let (made_label, made) = made_of(&card, preset, layers);
    let all = match (preset, &entry.online) {
        (Some(preset), _) => colors(&preset.layers),
        (None, Some(remote)) => remote.index.colors.clone(),
        _ => Vec::new(),
    };
    let (dots, more) = dots(&all);
    let (fit, fit_mark) = match (&card.needs, layout) {
        (Some(version), _) if version.is_empty() => ("A newer Lampkey".to_owned(), Mark::Clock),
        (Some(version), _) => (format!("Lampkey {version}"), Mark::Clock),
        (None, None) => ("Not connected".to_owned(), Mark::None),
        (None, Some(_)) if homeless > 0 => (misfit_text(homeless), Mark::Keyboard),
        (None, Some(l)) => (format!("Fits the {}", board_name(l)), Mark::Check),
    };
    let by = match (&card.author, own) {
        (Some(author), _) => author.clone(),
        (None, true) => "You".to_owned(),
        (None, false) => "Not named".to_owned(),
    };
    let misfit = homeless > 0 && !newer;
    let switch = (!newer && !on_keyboard).then(|| s.presets.trying.switch(s, &entry));
    let tried = switch.as_ref().is_some_and(|s| s.on);
    let mut tags = tags(&card);
    let (mut line, mut line_short) = (note(&card, on_keyboard), String::new());
    if newer {
        line =
            "The picture is from the list. The preset itself needs the newer version.".to_owned();
        line_short = "The picture is from the list.".to_owned();
        tags.clear();
    } else if tried {
        line = if switch.as_ref().is_some_and(|s| s.waits) {
            "It shows as soon as it is here.".to_owned()
        } else {
            let look = s.session.name().unwrap_or("Your look");
            format!("{look} comes back when you leave this page.")
        };
        line_short = "Your look comes back when you leave.".to_owned();
        tags.clear();
    } else if let Some(board) = layout.filter(|_| misfit) {
        let lacks = s.presets.shelf.lacks(&entry, layout);
        let made = preset.and_then(|p| Some(p.layout.as_ref()?.id.clone()));
        let made = made.or_else(|| entry.online.as_ref()?.index.layout.clone());
        let made = made.and_then(|id| s.presets.shelf.board(&id));
        (line, line_short) = misfit_lines(&lacks, board, made.as_deref().map(board_name));
        tags.clear();
    }
    let by_count = card.author.as_ref().map(|by| s.presets.count_by(by));
    Some(Detail {
        title: card.name.clone(),
        rows,
        can_save: usable,
        save_tip: if usable { "" } else { "It can't be used now" },
        main,
        newer,
        main_tip,
        usable: usable || on_keyboard || newer,
        facts: Some(Facts {
            parts: card.parts.clone(),
            made_label,
            made,
            dots,
            more,
            fit_label: if newer { "Needs" } else { "Your keyboard" },
            fit,
            fit_mark,
            // The row says what trying does instead while it is on.
            misfit: misfit && !tried,
            can_place: can_choose,
            by,
            by_count: by_count.unwrap_or(0),
        }),
        on_keyboard,
        saved,
        switch,
        tags,
        line,
        line_short,
        position,
        sub,
    })
}

/// "Get Lampkey 1.4".
fn get_text(version: &str) -> String {
    if version.is_empty() {
        "Get the newest Lampkey".to_owned()
    } else {
        format!("Get Lampkey {version}")
    }
}

/// Its first tags that have a word on screen.
fn tags(card: &Card) -> Vec<&'static str> {
    let has = |tag: &str| card.tags.iter().any(|t| t == tag);
    let known = TAGS.iter().filter(|(tag, _)| has(tag));
    known.map(|(_, word)| *word).take(MOST_TAGS).collect()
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
        on!(self, ui, on_place, |a| a.choose_keys());
        on!(self, ui, on_try_toggled, |a, on| a.try_toggled(on));
        on!(self, ui, on_tag_picked, |a, i| {
            let word = {
                let mut s = a.state.borrow_mut();
                let tags = opened(&mut s).map(|d| d.tags).unwrap_or_default();
                usize::try_from(i).ok().and_then(|i| tags.get(i).copied())
            };
            if let Some(word) = word {
                a.browse_word(word);
            }
        });
        on!(self, ui, on_by_clicked, |a| {
            let by = {
                let s = a.state.borrow();
                let key = s.presets.selected.as_deref();
                let entry = key.and_then(|k| s.presets.entry(k));
                entry.and_then(facts).and_then(|card| card.author)
            };
            if let Some(by) = by {
                a.show_all(Whose::All);
                a.narrow(|f| f.by = Some(by));
                a.go(Screen::Presets);
            }
        });
        on!(self, ui, on_step, |a, by| a.step(by));
    }

    /// The menu of the card of a preset: its name, what each row does, and the row. "Choose keys" is on its page, where
    /// the keys are seen.
    pub(in crate::app) fn preset_card_rows(
        &self,
        key: &str,
    ) -> Option<(String, Vec<(Do, MenuRow)>)> {
        let window = self.window.upgrade()?;
        let icons = window.global::<Icons<'_>>();
        let own = window.global::<LedIcons<'_>>();
        let (view, here) = {
            let mut s = self.state.borrow_mut();
            let here = s.presets.entry(key)?.preset().is_some();
            (detail(&mut s, key)?, here)
        };
        let row = |what: Do, enabled: bool, why_not: &str| {
            let row = MenuRow {
                disabled: !enabled,
                tip: if enabled { "" } else { why_not }.into(),
                ..what.row(&icons, &own)
            };
            (what, row)
        };
        let mut rows = Vec::new();
        if view.facts.is_some() {
            let main = if view.on_keyboard {
                Do::Customise
            } else {
                Do::Use
            };
            let why_not = if view.newer {
                &view.sub.text
            } else {
                &view.main_tip
            };
            rows.push(row(main, view.usable && !view.newer, why_not));
            rows.push(row(Do::See, true, ""));
            let why_not = if view.saved {
                "It is in My looks already"
            } else {
                view.save_tip
            };
            rows.push(row(Do::Keep, view.can_save && !view.saved, why_not));
        }
        let first = rows.len();
        for (what, enabled, sub) in view.rows {
            if what == Do::ChooseKeys {
                continue;
            }
            let why_not = if here { "" } else { "Not on this computer yet" };
            let (what, mut row) = row(what, enabled, why_not);
            row.sub = sub.into();
            row.gap |= rows.len() == first;
            rows.push((what, row));
        }
        Some((view.title, rows))
    }

    fn detail_picked(&self, i: i32) {
        let picked = {
            let mut s = self.state.borrow_mut();
            let rows = opened(&mut s).map(|d| d.rows).unwrap_or_default();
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

    /// Use or Customise: what the button says.
    fn detail_main(&self) {
        let main = {
            let mut s = self.state.borrow_mut();
            opened(&mut s).filter(|d| d.usable)
        };
        match main {
            Some(d) if d.newer => self.get_newer(),
            Some(d) if d.on_keyboard => self.go(Screen::Customise),
            Some(_) => self.use_selected(),
            None => {}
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
        let mut layers = match &entry {
            Some(entry) => s.presets.shelf.of(entry, layout).layers.to_vec(),
            None => Vec::new(),
        };
        // The preset alone, not the look on the keyboard: without a base it lies on the dim one of its card.
        if roles::lies_over(&layers) {
            layers.push(ground());
        }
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
        let view = opened(&mut self.state.borrow_mut());
        let (Some(view), Some(window)) = (view, self.window.upgrade()) else {
            return;
        };
        let icons = window.global::<Icons<'_>>();
        let own = window.global::<LedIcons<'_>>();
        let ui = window.global::<PresetUi<'_>>();
        ui.set_title(view.title.into());
        ui.set_sub(view.sub.text.into());
        ui.set_sub_icon(
            view.sub
                .mark
                .map(|m| m.glyph(&icons, &own))
                .unwrap_or_default(),
        );
        ui.set_sub_strong(view.sub.strong);
        ui.set_sub_action(if view.sub.again { "Try again" } else { "" }.into());
        // One that needs a newer Lampkey has one thing to do.
        let rows = view
            .rows
            .into_iter()
            .filter(|_| !view.newer || view.facts.is_none());
        let rows = rows.map(|(what, enabled, sub)| MenuRow {
            sub: sub.into(),
            disabled: !enabled,
            ..what.row(&icons, &own)
        });
        ui.set_rows(ModelRc::new(VecModel::from_iter(rows)));
        ui.set_save_shown(!view.saved && !view.newer && view.facts.is_some());
        ui.set_save_enabled(view.can_save);
        ui.set_save_tip(view.save_tip.into());
        ui.set_main(view.main.into());
        ui.set_main_leads(view.newer);
        ui.set_main_enabled(view.usable);
        ui.set_main_tip(view.main_tip.into());
        ui.set_readable(view.facts.is_some());
        ui.set_misfit(view.facts.as_ref().is_some_and(|f| f.misfit));
        ui.set_can_place(view.facts.as_ref().is_some_and(|f| f.can_place));
        if let Some(facts) = view.facts {
            ui.set_parts(roles::row(&facts.parts));
            ui.set_made_label(facts.made_label.into());
            ui.set_made(facts.made.into());
            let dots = facts.dots.into_iter().map(to_color);
            ui.set_dots(ModelRc::new(VecModel::from_iter(dots)));
            let more = (facts.more > 0).then(|| format!("+{}", facts.more));
            ui.set_more(more.unwrap_or_default().into());
            ui.set_fit_label(facts.fit_label.into());
            ui.set_fit(facts.fit.into());
            ui.set_fit_icon(facts.fit_mark.glyph(&icons, &own));
            ui.set_by(facts.by.into());
            let more = (facts.by_count > 0).then(|| count(facts.by_count, "preset", "presets"));
            ui.set_by_count(more.unwrap_or_default().into());
        }
        ui.set_on_keyboard(view.on_keyboard);
        ui.set_saved(view.saved);
        ui.set_try_shown(view.switch.is_some());
        let switch = view.switch.unwrap_or_default();
        ui.set_try_enabled(switch.why_not.is_empty());
        ui.set_try_tip(switch.why_not.into());
        ui.set_trying(switch.on);
        let tags = view.tags.into_iter().map(Into::into);
        ui.set_tags(ModelRc::new(VecModel::from_iter(tags)));
        ui.set_line(view.line.into());
        ui.set_line_short(view.line_short.into());
        let (at, of) = view.position;
        ui.set_position(
            if at > 0 {
                format!("{at} of {of}")
            } else {
                String::new()
            }
            .into(),
        );
        ui.set_steps(of > 1);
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

#[cfg(test)]
mod tests {
    use led_core::preset_motion::Motion;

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
    fn the_first_fact_names_the_layers_from_the_ground_up() {
        let of =
            |preset: &Preset| made_of(&Card::of(preset), Some(preset), Some(preset.layers.len()));
        let said = |label: &str, names: &str| (label.to_owned(), names.to_owned());
        let mut wasd = built_in("profile/wasd-focus").unwrap();
        assert_eq!(of(&wasd), said("Base + Painted", "Board, Keys"));
        for name in ["A", "B", "B", "C"] {
            let mut layer = wasd.layers[0].clone();
            layer.name = name.to_owned();
            wasd.layers.insert(0, layer);
        }
        assert_eq!(of(&wasd), said("Base + Painted", "Board, Keys, A +2"));
        // The online list knows the effect of one layer, and of several how many there are.
        let mut card = Card::of(&built_in("effect/candy").unwrap());
        assert_eq!(made_of(&card, None, None), said("Base", "Wave"));
        card.effects.clear();
        card.parts.clear();
        assert_eq!(made_of(&card, None, Some(4)), said("Layers", "4"));
    }

    #[test]
    fn the_note_says_what_use_does_without_a_base() {
        let mut card = Card::of(&built_in("effect/candy").unwrap());
        assert_eq!(note(&card, false), "");
        card.motion = Motion::Reacts;
        assert_eq!(note(&card, false), "Key presses are never stored or sent.");
        card.over = true;
        assert!(note(&card, false).starts_with("It has no base: "));
        assert!(!note(&card, true).contains("base"));
    }

    #[test]
    fn missing_keys_are_told_by_their_group_when_all_of_it_is_missing() {
        use KeyId::{ArrowUp, Delete, F1, F5, Numpad1};
        let small = crate::sample::ansi_60(false);
        let said = |lacks: &[KeyId], made_on| misfit_lines(lacks, &small, made_on).0;
        let name = board_name(&small);
        assert_eq!(
            said(&[F1, F5, ArrowUp], Some("Two HE")),
            format!(
                "Made on a Two HE. Your {name} has no F row and no arrows, so those stay unlit."
            )
        );
        assert_eq!(
            said(&[Numpad1], None),
            format!("Your {name} has no numpad, so those stay unlit.")
        );
        // A keyboard with some of the group.
        let mut some = small.clone();
        let mut key = some.keys[0].clone();
        key.id = KeyId::Home;
        some.keys.push(key);
        let (long, short) = misfit_lines(&[F1, Delete], &some, Some("80HE"));
        assert!(
            long.starts_with("Made on an 80HE. 2 of its keys are not on your "),
            "{long}"
        );
        assert_eq!(short, "Made on an 80HE. 2 keys stay unlit here.");
    }
}
