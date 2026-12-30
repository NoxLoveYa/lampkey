//! The Presets page (`docs/DESIGN.md` 5.7): where its presets come from, what narrows them, its cards and what they do.

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    super::{App, State, area::on, covers::CoverSpec, sync_model},
    card::{self, Looks, Mark},
};
use crate::{
    Choice, CoverGroup, Icons, LedIcons, MainWindow, MenuRow, PresetCard, PresetsShow, PresetsUi,
    Screen,
    app::online::{Band, Standing},
    preset_list::{Card, Mood},
    presets::{Source, count},
};

/// What a preset does on the keyboard: the chips besides "All".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Motion {
    Still,
    Moves,
    Typing,
}

impl Motion {
    const ALL: [Motion; 3] = [Motion::Still, Motion::Moves, Motion::Typing];

    fn label(self) -> &'static str {
        match self {
            Motion::Still => "Still",
            Motion::Moves => "Moves",
            Motion::Typing => "Reacts to typing",
        }
    }

    pub(super) fn has(self, card: &Card) -> bool {
        match self {
            Motion::Still => !card.moves && !card.typing,
            Motion::Moves => card.moves,
            Motion::Typing => card.typing,
        }
    }
}

/// What leaves presets out of the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Filter {
    pub search: String,
    pub motion: Option<Motion>,
    pub mood: Option<Mood>,
    /// Only those the keyboard has every painted key of.
    pub fits: bool,
}

impl Filter {
    fn narrows(&self) -> bool {
        *self != Self::default() && !(self.search.trim().is_empty() && self.only_search())
    }

    fn only_search(&self) -> bool {
        self.motion.is_none() && !self.in_menu()
    }

    /// Something in the filter menu is on.
    fn in_menu(&self) -> bool {
        self.mood.is_some() || self.fits
    }
}

/// What the button of an empty page does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Way {
    #[default]
    None,
    ShowAll,
    Import,
    GoOnline,
}

pub(crate) struct Page {
    pub source: Source,
    pub filter: Filter,
    /// The presets of the cards, in their order: previous and next of an opened one follow it.
    pub keys: Vec<String>,
    /// The card whose "..." menu is open, or whose dialog is.
    pub menu: Option<String>,
    way: Way,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            source: Source::BuiltIn,
            filter: Filter::default(),
            keys: Vec::new(),
            menu: None,
            way: Way::None,
        }
    }
}

const SOURCES: [Source; 3] = [Source::BuiltIn, Source::Yours, Source::Online];

/// The rows of the filter menu, by their place.
const ANY_MOOD: i32 = 1;
const FITS: i32 = ANY_MOOD + 1 + Mood::ALL.len() as i32;

/// The mood of a row after "Any mood".
fn mood_at(row: i32) -> Option<Mood> {
    let i = usize::try_from(row - ANY_MOOD - 1).ok()?;
    Mood::ALL.get(i).copied()
}

fn filter_rows(filter: &Filter, board: Option<&str>) -> Vec<MenuRow> {
    let mood = |mood: Option<Mood>| MenuRow {
        text: mood.map_or("Any mood", Mood::label).into(),
        checked: filter.mood == mood,
        ..MenuRow::default()
    };
    let mut rows = vec![
        MenuRow {
            text: "Mood".into(),
            heading: true,
            ..MenuRow::default()
        },
        mood(None),
    ];
    rows.extend(Mood::ALL.map(|m| mood(Some(m))));
    rows.push(MenuRow {
        text: format!("Only what fits my {}", board.unwrap_or("keyboard")).into(),
        sub: "Leaves out painted keys it lacks".into(),
        checked: filter.fits,
        disabled: board.is_none(),
        tip: board.map_or("There is no keyboard to fit", |_| "").into(),
        gap: true,
        ..MenuRow::default()
    });
    rows
}

/// The words of a page without cards.
#[derive(Default)]
struct Nothing {
    title: &'static str,
    text: &'static str,
    main: &'static str,
    way: Way,
}

struct View {
    show: PresetsShow,
    cards: Vec<(PresetCard, Mark)>,
    covers: Vec<CoverSpec>,
    count: String,
    band: Option<Band>,
    nothing: Nothing,
    filterable: bool,
}

const NO_MATCH: Nothing = Nothing {
    title: "No preset matches",
    text: "Try another word, or take a filter away.",
    main: "Show all presets",
    way: Way::ShowAll,
};
const NONE_YET: Nothing = Nothing {
    title: "No presets of your own yet",
    text: "Save a look as a preset to share it, or import a file.",
    main: "Import a preset",
    way: Way::Import,
};
const ASK: Nothing = Nothing {
    title: "Presets other people made",
    text: "Lampkey goes online only when you ask it to. The list comes from GitHub.",
    main: "Show online presets",
    way: Way::GoOnline,
};
const OFFLINE: Nothing = Nothing {
    title: "Can't reach GitHub",
    text: "Online presets need a connection.",
    main: "Try again",
    way: Way::GoOnline,
};
const UNREADABLE: Nothing = Nothing {
    title: "The online list can't be read",
    text: "Nothing on this computer has changed.",
    main: "Try again",
    way: Way::GoOnline,
};
/// The app hides the built-in ones from the online list.
const ALL_BUILT_IN: Nothing = Nothing {
    title: "Nothing new online",
    text: "Every preset on GitHub is built in already.",
    main: "",
    way: Way::None,
};
const NOT_THERE: Nothing = Nothing {
    title: "No online presets yet",
    text: "The list on GitHub is empty.",
    main: "",
    way: Way::None,
};

fn build(s: &mut State, now: Option<u64>) -> View {
    let looks = Looks::of(s);
    let layout = s.layout.as_ref();
    let p = &mut s.presets;
    p.shelf.for_layout(layout);
    let standing = match p.page.source {
        Source::Online => p.online.standing(now),
        _ => Standing::List(None),
    };
    let mut view = View {
        show: PresetsShow::Empty,
        cards: Vec::new(),
        covers: Vec::new(),
        count: String::new(),
        band: None,
        nothing: Nothing::default(),
        filterable: true,
    };
    p.page.keys.clear();
    view.nothing = match standing {
        Standing::List(band) => {
            view.band = band;
            let offline = p.online.offline();
            let board = layout.map_or("keyboard", card::board_name);
            let entries = match p.page.source {
                Source::BuiltIn => &p.builtin,
                Source::Yours => &p.yours,
                Source::Online => &p.online.entries,
            };
            for entry in entries {
                let facts = card::facts(entry);
                let placed = p.shelf.of(entry, layout);
                if card::listed(entry, facts.as_ref(), placed.homeless, &p.page.filter) {
                    p.page.keys.push(entry.key.clone());
                    view.cards.push(card::card(
                        entry,
                        facts.as_ref(),
                        &placed,
                        &looks,
                        offline,
                        board,
                    ));
                    view.covers.push(placed.cover);
                }
            }
            view.count = count(view.cards.len(), "preset", "presets");
            if !view.cards.is_empty() {
                view.show = PresetsShow::Cards;
                Nothing::default()
            } else if p.page.filter.narrows() {
                NO_MATCH
            } else if p.page.source == Source::Yours {
                NONE_YET
            } else if p.online.lists_built_in() {
                ALL_BUILT_IN
            } else {
                NOT_THERE
            }
        }
        Standing::Waiting(band) => {
            view.band = Some(band);
            view.show = PresetsShow::Waiting;
            Nothing::default()
        }
        Standing::Ask => {
            view.filterable = false;
            ASK
        }
        Standing::Offline => OFFLINE,
        Standing::Unreadable => UNREADABLE,
        Standing::Missing => NOT_THERE,
    };
    p.page.way = view.nothing.way;
    view
}

impl App {
    pub(super) fn wire_page(&self, window: &MainWindow) {
        let ui = window.global::<PresetsUi<'_>>();
        ui.set_cards(ModelRc::from(self.preset_models.cards.clone()));
        ui.set_pictures(self.cover_pictures(CoverGroup::Presets));
        let motions = std::iter::once("All").chain(Motion::ALL.map(Motion::label));
        let motions = motions.map(|text| Choice {
            text: text.into(),
            ..Choice::default()
        });
        ui.set_motions(ModelRc::new(VecModel::from_iter(motions)));
        on!(self, ui, on_source_picked, |a, i| a.pick_source(i));
        on!(self, ui, on_searched, |a, text| a.narrow(|f| {
            f.search = text.into();
        }));
        on!(self, ui, on_motion_picked, |a, i| a.narrow(|f| {
            f.motion = usize::try_from(i - 1)
                .ok()
                .and_then(|i| Motion::ALL.get(i).copied());
        }));
        on!(self, ui, on_filter_picked, |a, i| a.narrow(|f| match i {
            ANY_MOOD => f.mood = None,
            FITS => f.fits = !f.fits,
            row => f.mood = mood_at(row).or(f.mood),
        }));
        on!(self, ui, on_import, |a| a.import_file());
        on!(self, ui, on_band_clicked, |a| a.online_band_clicked());
        on!(self, ui, on_empty_clicked, |a| a.leave_empty());
        on!(self, ui, on_refresh, |a| {
            if a.state.borrow().presets.page.source == Source::Online {
                a.online_refresh();
            }
        });
        on!(self, ui, on_open, |a, i| {
            if let Some(key) = a.card_key(i) {
                a.open_preset(&key);
            }
        });
        on!(self, ui, on_use, |a, i| a.card_used(i));
        on!(self, ui, on_card_menu, |a, i| {
            let key = a.card_key(i);
            let rows = a.own_rows(key.as_deref());
            a.state.borrow_mut().presets.page.menu = key;
            a.with_page(|ui| ui.set_card_rows(ModelRc::new(VecModel::from(rows))));
        });
        on!(self, ui, on_card_picked, |a, _i, row| a.own_picked(row));
        on!(self, ui, on_rename_edited, |a| {
            a.with_page(|ui| ui.set_rename_error(SharedString::new()));
        });
        on!(self, ui, on_rename_done, |a| a.rename_done());
        on!(self, ui, on_rename_cancelled, |a| {
            a.with_page(|ui| ui.set_rename_open(false));
        });
        on!(self, ui, on_delete_done, |a| a.delete_done());
        on!(self, ui, on_delete_cancelled, |a| {
            a.with_page(|ui| ui.set_delete_open(false));
        });
    }

    /// The preset of card `i`.
    pub(in crate::app) fn card_key(&self, i: i32) -> Option<String> {
        let s = self.state.borrow();
        let i = usize::try_from(i).ok()?;
        s.presets.page.keys.get(i).cloned()
    }

    /// The page as it opens: the card that was opened, else the one on the keyboard, takes the focus.
    pub(super) fn page_opened(&self, from: Screen) {
        self.sync_page();
        let first = {
            let s = self.state.borrow();
            let opened = s.presets.selected.as_ref().filter(|_| from.shows_presets());
            let keys = &s.presets.page.keys;
            opened.and_then(|k| keys.iter().position(|o| o == k))
        };
        let on_keyboard = || {
            use slint::Model as _;
            self.preset_models
                .cards
                .iter()
                .position(|card| card.on_keyboard)
        };
        let first = first.or_else(on_keyboard).unwrap_or(0);
        self.with_page(|ui| ui.set_first(first as i32));
    }

    /// Writes the page.
    pub(super) fn sync_page(&self) {
        let now = self.online_now();
        let (view, source, filter, board) = {
            let mut s = self.state.borrow_mut();
            let view = build(&mut s, now);
            let page = &s.presets.page;
            (
                view,
                page.source,
                page.filter.clone(),
                s.layout.as_ref().map(|l| card::board_name(l).to_owned()),
            )
        };
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let icons = window.global::<Icons<'_>>();
        let own = window.global::<LedIcons<'_>>();
        let cards = view.cards.into_iter().map(|(mut card, mark)| {
            card.line_icon = mark.glyph(&icons, &own);
            card
        });
        sync_model(&self.preset_models.cards, cards.collect::<Vec<_>>());
        self.set_covers(CoverGroup::Presets, view.covers);
        let ui = window.global::<PresetsUi<'_>>();
        ui.set_show(view.show);
        ui.set_count(view.count.into());
        ui.set_filterable(view.filterable);
        let at = SOURCES.iter().position(|&o| o == source).unwrap_or(0);
        ui.set_source(at as i32);
        let motion = filter
            .motion
            .and_then(|m| Motion::ALL.iter().position(|&o| o == m));
        ui.set_motion(motion.map_or(0, |i| i as i32 + 1));
        ui.set_filters(ModelRc::new(VecModel::from(filter_rows(
            &filter,
            board.as_deref(),
        ))));
        ui.set_filtered(filter.in_menu());
        ui.set_empty_title(view.nothing.title.into());
        ui.set_empty_text(view.nothing.text.into());
        ui.set_empty_main(view.nothing.main.into());
        let band = view.band.unwrap_or_default();
        ui.set_band(band.text.into());
        ui.set_band_action(band.action.into());
        ui.set_band_icon(if band.alert {
            icons.get_alert()
        } else {
            icons.get_download()
        });
    }

    /// The card of `key` says how far its download is; nothing else is built again.
    pub(super) fn sync_card_line(&self, key: &str, line: &str) {
        use slint::Model as _;
        let at = {
            let s = self.state.borrow();
            s.presets.page.keys.iter().position(|k| k == key)
        };
        let cards = &self.preset_models.cards;
        if let Some((i, mut card)) = at.and_then(|i| Some((i, cards.row_data(i)?))) {
            card.line = line.into();
            cards.set_row_data(i, card);
        }
    }

    /// Another list begins at its top.
    fn to_top(&self) {
        self.with_page(|ui| ui.set_place(0.0));
    }

    fn narrow(&self, change: impl FnOnce(&mut Filter)) {
        change(&mut self.state.borrow_mut().presets.page.filter);
        self.to_top();
        self.sync_page();
    }

    fn pick_source(&self, i: i32) {
        let Some(&source) = usize::try_from(i).ok().and_then(|i| SOURCES.get(i)) else {
            return;
        };
        self.show_source(source);
    }

    pub(super) fn show_source(&self, source: Source) {
        self.state.borrow_mut().presets.page.source = source;
        self.to_top();
        self.sync_page();
        if source == Source::Online {
            self.online_visit();
        }
    }

    /// Drops the search and every filter.
    pub(super) fn show_all(&self) {
        self.with_page(|ui| ui.set_search(SharedString::new()));
        self.narrow(|f| *f = Filter::default());
    }

    fn leave_empty(&self) {
        let way = self.state.borrow().presets.page.way;
        match way {
            Way::None => {}
            Way::ShowAll => self.show_all(),
            Way::Import => self.import_file(),
            Way::GoOnline => self.go_online(),
        }
    }

    /// "Calm" on the page of a preset: the built-in presets of that mood.
    pub(super) fn browse_mood(&self, mood: Mood) {
        self.show_all();
        self.state.borrow_mut().presets.page.filter.mood = Some(mood);
        self.show_source(Source::BuiltIn);
        self.go(Screen::Presets);
    }

    /// The button of a card: "Use", or "Customise" when it is on the keyboard.
    fn card_used(&self, i: i32) {
        use slint::Model as _;
        let (Some(key), Some(card)) = (
            self.card_key(i),
            self.preset_models.cards.row_data(i as usize),
        ) else {
            return;
        };
        if card.on_keyboard {
            return self.go(Screen::Customise);
        }
        self.state.borrow_mut().presets.selected = Some(key);
        self.use_selected();
    }

    /// For tests: the names of the cards, in order.
    #[doc(hidden)]
    pub fn preset_card_names(&self) -> Vec<String> {
        use slint::Model as _;
        let cards = self.preset_models.cards.iter();
        cards.map(|c| c.name.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_search_narrows_nothing() {
        let mut filter = Filter::default();
        assert!(!filter.narrows());
        filter.search = "  ".into();
        assert!(!filter.narrows());
        filter.search = " x".into();
        assert!(filter.narrows() && !filter.in_menu());
        filter.search.clear();
        filter.motion = Some(Motion::Moves);
        assert!(filter.narrows() && !filter.in_menu());
        filter.motion = None;
        filter.fits = true;
        assert!(filter.narrows() && filter.in_menu());
    }

    #[test]
    fn the_filter_menu_ticks_what_is_on_and_needs_a_keyboard_to_fit() {
        let filter = Filter {
            mood: Some(Mood::Warm),
            fits: true,
            ..Filter::default()
        };
        let ticked = |rows: &[MenuRow]| -> Vec<i32> {
            let ticked = rows.iter().enumerate().filter(|(_, r)| r.checked);
            ticked.map(|(i, _)| i as i32).collect()
        };
        let rows = filter_rows(&filter, Some("60HE+"));
        assert_eq!(ticked(&rows), [3, FITS]);
        assert_eq!((rows[3].text.as_str(), mood_at(3)), ("Warm", filter.mood));
        assert_eq!((mood_at(ANY_MOOD), mood_at(FITS)), (None, None));
        assert_eq!(rows[FITS as usize].text, "Only what fits my 60HE+");
        let rows = filter_rows(&Filter::default(), None);
        assert_eq!(ticked(&rows), [ANY_MOOD]);
        assert!(rows[FITS as usize].disabled);
    }
}
