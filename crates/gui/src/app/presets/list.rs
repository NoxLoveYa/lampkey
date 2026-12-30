//! The Presets page (`docs/DESIGN.md` 5.7): what narrows the wall, its cards and what they do, and what it says when
//! it has none. Which presets it has and in what order is in `wall`.

use std::{collections::HashSet, time::Duration};

use slint::{ComponentHandle, Model as _, ModelRc, SharedString, TimerMode, VecModel};

use super::{
    super::{
        App, State,
        area::on,
        covers::{Art, CoverSpec},
        stage::to_color,
    },
    card::{self, Around, Looks},
    wall::{Filter, MOTIONS, Order, View, Whose},
};
use crate::{
    Choice, ColourDot, CoverGroup, Icons, LedIcons, MainWindow, MenuRow, PresetCard, PresetsShow,
    PresetsUi, Screen,
    app::online::Standing,
    draw::Framing,
    hue::Hue,
    presets::{Fetch, Source, count},
};

/// What a button of the band or of an empty page does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Way {
    #[default]
    None,
    ShowAll,
    ClearSearch,
    Import,
    GoOnline,
    Refresh,
    Stop,
    Lampkey,
    Share,
}

#[derive(Default)]
pub(crate) struct Page {
    pub filter: Filter,
    pub order: Order,
    /// The presets of the wall, in their order: previous and next of an opened one follow it.
    pub keys: Vec<String>,
    /// The cards that exist.
    view: View,
    band: Way,
    main: Way,
    other: Way,
}

/// A sentence over the cards.
#[derive(Debug, Default, PartialEq)]
struct Band {
    text: String,
    action: &'static str,
    way: Way,
    alert: bool,
}

/// The words of a page without cards.
#[derive(Debug, Default, PartialEq)]
struct Nothing {
    title: &'static str,
    text: String,
    main: (&'static str, Way),
    other: (&'static str, Way),
    note: &'static str,
}

/// How the shared presets stand, over the cards of a page that lists them.
fn band(whose: Whose, standing: &Standing) -> Band {
    if !matches!(whose, Whose::All | Whose::Shared) {
        return Band::default();
    }
    let trouble = |text: String| Band {
        text,
        action: "Try again",
        way: Way::Refresh,
        alert: true,
    };
    match standing {
        Standing::Waiting => Band {
            text: "Getting the list of shared presets".to_owned(),
            action: "Stop",
            way: Way::Stop,
            alert: false,
        },
        Standing::Old { offline, age } => {
            let why = if *offline {
                "Can't reach GitHub."
            } else {
                "The new list from GitHub can't be read."
            };
            let these = if whose == Whose::Shared {
                "These"
            } else {
                "The shared ones"
            };
            trouble(format!(
                "{why} {these} are the presets from your last visit, {age}."
            ))
        }
        // On the page of the shared ones alone the empty page says it.
        Standing::Offline if whose == Whose::All => trouble(
            "Can't reach GitHub, so the presets that other people shared are missing.".to_owned(),
        ),
        Standing::Unreadable if whose == Whose::All => {
            trouble("The list of shared presets can't be read.".to_owned())
        }
        Standing::Stopped if whose == Whose::All => Band {
            text: "The presets that other people shared are not here yet.".to_owned(),
            action: "Get them",
            way: Way::Refresh,
            alert: false,
        },
        _ => Band::default(),
    }
}

/// What a page without cards says. `any`: the filter left something out.
fn nothing(filter: &Filter, any: bool, standing: &Standing, board: &str) -> Nothing {
    if any {
        let only_search = !filter.picks();
        return Nothing {
            title: "No preset matches",
            text: format!("You are looking for {}.", filter.words(board)),
            main: ("Show all presets", Way::ShowAll),
            other: if filter.searches() && !only_search {
                ("Clear the search", Way::ClearSearch)
            } else {
                Default::default()
            },
            note: "",
        };
    }
    if filter.whose != Whose::Shared {
        return Nothing {
            title: "No presets of your own yet",
            text: "Save a look as a preset to start new looks from it, or import a file."
                .to_owned(),
            main: ("Import a preset", Way::Import),
            ..Nothing::default()
        };
    }
    let again = |title: &'static str, text: &str| Nothing {
        title,
        text: text.to_owned(),
        main: ("Try again", Way::Refresh),
        ..Nothing::default()
    };
    match standing {
        Standing::Ask | Standing::Declined => Nothing {
            title: "Presets that other people shared",
            text: "Lampkey gets a list and small files from GitHub, nothing else. It sends nothing about you or \
                   your keyboard. GitHub sees your internet address, as every website does."
                .to_owned(),
            main: ("Show them", Way::GoOnline),
            note: "Lampkey remembers this. You can change it in Settings.",
            ..Nothing::default()
        },
        Standing::Offline => again(
            "Can't reach GitHub",
            "Presets that other people shared need a connection.",
        ),
        Standing::Unreadable => again(
            "The list of shared presets can't be read",
            "Nothing on this computer has changed.",
        ),
        Standing::Stopped => Nothing {
            title: "The shared presets are not here yet",
            text: "The list was stopped before it arrived.".to_owned(),
            main: ("Get them", Way::Refresh),
            ..Nothing::default()
        },
        _ => Nothing {
            title: "Nobody has shared one yet",
            text: "Yours can be the first. Share a look you made, and everyone can use it."
                .to_owned(),
            main: ("Share a look", Way::Share),
            other: ("Show Lampkey's", Way::Lampkey),
            note: "",
        },
    }
}

/// "41 blue presets"; short without the colour.
fn count_text(n: usize, hue: Option<Hue>) -> (String, String) {
    let short = count(n, "preset", "presets");
    let long = hue.map(|hue| {
        let hue = hue.name().to_lowercase();
        count(n, &format!("{hue} preset"), &format!("{hue} presets"))
    });
    (long.unwrap_or_else(|| short.clone()), short)
}

/// "Fits my 60HE+". A long name would push the count off a narrow window.
fn fits_text(board: Option<&str>) -> String {
    match board {
        Some(board) if board.chars().count() <= 10 => format!("Fits my {board}"),
        _ => "Fits my keyboard".to_owned(),
    }
}

fn order_rows(order: Order) -> Vec<MenuRow> {
    let heading = MenuRow {
        text: "Order".into(),
        heading: true,
        ..MenuRow::default()
    };
    let rows = Order::ALL.map(|o| MenuRow {
        text: o.label().into(),
        sub: match o {
            Order::LampkeyFirst => "Then the shared ones",
            _ => "",
        }
        .into(),
        checked: o == order,
        ..MenuRow::default()
    });
    std::iter::once(heading).chain(rows).collect()
}

/// The page around the cards.
struct Frame {
    show: PresetsShow,
    ask: bool,
    band: Band,
    nothing: Nothing,
    filterable: bool,
    /// The wall is not all there yet: another pass adds to its end.
    more: bool,
}

fn build(s: &mut State, now: Option<u64>) -> Frame {
    let layout = s.layout.as_ref();
    let p = &mut s.presets;
    p.shelf.for_layout(layout);
    let (keys, complete) = p.wall(layout);
    p.page.keys = keys;
    let filter = &p.page.filter;
    let standing = p.online.standing(now);
    let band = band(filter.whose, &standing);
    let ask = standing == Standing::Ask && filter.whose == Whose::All;
    let mut page = Frame {
        show: PresetsShow::Cards,
        ask,
        band,
        nothing: Nothing::default(),
        filterable: true,
        more: !complete,
    };
    if p.page.keys.is_empty() && complete {
        let any = filter.narrows() && p.has_any(filter.whose);
        if !any && standing == Standing::Waiting && filter.whose == Whose::Shared {
            page.show = PresetsShow::Waiting;
        } else {
            page.show = PresetsShow::Empty;
            let board = layout.map_or("keyboard", card::board_name);
            page.nothing = nothing(filter, any, &standing, board);
        }
        page.filterable = any;
    }
    p.page.band = page.band.way;
    p.page.main = page.nothing.main.1;
    p.page.other = page.nothing.other.1;
    page
}

/// The rows of `model` become `cards`, both in the order of the wall. The card of a place stays the one it was, and
/// with it the focus.
fn sync_cards_model(model: &VecModel<PresetCard>, cards: Vec<PresetCard>) {
    let mut i = 0;
    for card in cards {
        while model.row_data(i).is_some_and(|old| old.at < card.at) {
            model.remove(i);
        }
        match model.row_data(i) {
            Some(old) if old == card => {}
            Some(old) if old.at == card.at => model.set_row_data(i, card),
            _ => model.insert(i, card),
        }
        i += 1;
    }
    while model.row_count() > i {
        model.remove(model.row_count() - 1);
    }
}

impl App {
    pub(super) fn wire_page(&self, window: &MainWindow) {
        let ui = window.global::<PresetsUi<'_>>();
        ui.set_cards(ModelRc::from(self.preset_models.cards.clone()));
        ui.set_pictures(self.cover_pictures(CoverGroup::Presets));
        let motions = std::iter::once("All").chain(MOTIONS.map(|(_, text)| text));
        let motions = motions.map(|text| Choice {
            text: text.into(),
            ..Choice::default()
        });
        ui.set_motions(ModelRc::new(VecModel::from_iter(motions)));
        let colours = Hue::ALL.map(|hue| ColourDot {
            name: hue.name().into(),
            colour: to_color(hue.dot()),
        });
        ui.set_colours(ModelRc::new(VecModel::from(colours.to_vec())));
        on!(self, ui, on_view, |a, from, to, stop| {
            let place = |i: i32| usize::try_from(i).unwrap_or(0);
            let (from, to, stop) = (place(from), place(to), place(stop));
            a.state.borrow_mut().presets.page.view.show(from, to, stop);
            a.sync_wall_cards();
        });
        on!(self, ui, on_whose_picked, |a, i| {
            if let Some(&whose) = usize::try_from(i).ok().and_then(|i| Whose::ALL.get(i)) {
                a.narrow(|f| f.whose = whose);
            }
        });
        on!(self, ui, on_searched, |a, text| a.narrow(|f| {
            f.search = text.into();
        }));
        on!(self, ui, on_motion_picked, |a, i| a.narrow(|f| {
            let at = usize::try_from(i - 1).ok();
            f.motion = at.and_then(|i| MOTIONS.get(i)).map(|(motion, _)| *motion);
        }));
        on!(self, ui, on_colour_picked, |a, i| a.narrow(|f| {
            let hue = usize::try_from(i).ok().and_then(|i| Hue::ALL.get(i));
            // The same one again lets it go.
            f.hue = hue.copied().filter(|hue| f.hue != Some(*hue));
        }));
        on!(self, ui, on_fits_toggled, |a| a
            .narrow(|f| f.fits = !f.fits));
        on!(self, ui, on_order_picked, |a, row| {
            // After the heading.
            let order = usize::try_from(row - 1)
                .ok()
                .and_then(|i| Order::ALL.get(i));
            if let Some(&order) = order {
                a.state.borrow_mut().presets.page.order = order;
                a.narrow(|_| {});
            }
        });
        on!(self, ui, on_everyone, |a| a.narrow(|f| f.by = None));
        on!(self, ui, on_import, |a| a.import_file());
        on!(self, ui, on_answered, |a, yes| a.answer_online(yes));
        on!(self, ui, on_band_clicked, |a| {
            let way = a.state.borrow().presets.page.band;
            a.take(way);
        });
        on!(self, ui, on_empty_clicked, |a| {
            let way = a.state.borrow().presets.page.main;
            a.take(way);
        });
        on!(self, ui, on_empty_other_clicked, |a| {
            let way = a.state.borrow().presets.page.other;
            a.take(way);
        });
        on!(self, ui, on_refresh, |a| {
            let whose = a.state.borrow().presets.page.filter.whose;
            if matches!(whose, Whose::All | Whose::Shared) {
                a.online_refresh();
            }
        });
        on!(self, ui, on_open, |a, i| {
            if let Some(key) = a.card_key(i) {
                a.open_preset(&key);
            }
        });
        on!(self, ui, on_use, |a, i| a.card_used(i));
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

    /// The preset at place `i` of the wall.
    pub(in crate::app) fn card_key(&self, i: i32) -> Option<String> {
        let s = self.state.borrow();
        let i = usize::try_from(i).ok()?;
        s.presets.page.keys.get(i).cloned()
    }

    /// The page as it opens: the card that was opened takes the focus, or the first in view.
    pub(super) fn page_opened(&self, from: Screen) {
        self.sync_page();
        let opened = {
            let s = self.state.borrow();
            let opened = s
                .presets
                .selected
                .as_ref()
                .filter(|_| super::super::shows_presets(from));
            let keys = &s.presets.page.keys;
            opened.and_then(|k| keys.iter().position(|o| o == k))
        };
        self.with_page(|ui| {
            let rows = (-ui.get_place() / ui.get_step().max(1.0)).ceil().max(0.0);
            let in_view = rows as i32 * ui.get_columns();
            let last = (ui.get_total() - 1).max(0);
            ui.set_first(opened.map_or(in_view.min(last), |i| i as i32));
        });
        // Nothing is asked before a yes, and a list from less than an hour ago will do.
        self.online_visit();
    }

    /// Writes the page: which presets it has, and what stands around them.
    pub(super) fn sync_page(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<PresetsUi<'_>>();
        let now = self.online_now();
        let columns = ui.get_columns().max(1) as usize;
        let top = (-ui.get_place() / ui.get_step().max(1.0)).max(0.0) as usize * columns;
        let (page, filter, order, board, kept) = {
            let mut s = self.state.borrow_mut();
            let place = |keys: &[String], at: usize| keys.get(at).cloned();
            let keys = &s.presets.page.keys;
            let (stop, first) = (place(keys, s.presets.page.view.stop), place(keys, top));
            let page = build(&mut s, now);
            let keys = &s.presets.page.keys;
            let find = |key: Option<String>| keys.iter().position(|k| Some(k) == key.as_ref());
            let kept = (find(stop), find(first));
            (
                page,
                s.presets.page.filter.clone(),
                s.presets.page.order,
                s.layout.as_ref().map(|l| card::board_name(l).to_owned()),
                kept,
            )
        };
        let total = self.state.borrow().presets.page.keys.len();
        // The presets in view and the one with the focus stay when others come in above them.
        let (stop, first) = kept;
        if let Some(first) = first.filter(|_| top > 0) {
            let rows = (first / columns) as f32 - (top / columns) as f32;
            ui.set_place((ui.get_place() - rows * ui.get_step()).min(0.0));
        }
        let old = ui.get_stop();
        let new = stop.map_or(old, |i| i as i32);
        let new = new.clamp(0, (total as i32 - 1).max(0));
        if new != old {
            self.state.borrow_mut().presets.page.view.stop = new as usize;
            ui.set_stop(new);
            if ui.get_held() && total > 0 {
                ui.set_next(new);
            }
        }
        ui.set_total(total as i32);
        self.sync_wall_cards();
        if page.more {
            self.sync_page_later();
        }

        let icons = window.global::<Icons<'_>>();
        ui.set_show(page.show);
        ui.set_filterable(page.filterable);
        ui.set_ask(page.ask);
        let whose = Whose::ALL.iter().position(|&w| w == filter.whose);
        ui.set_whose(whose.unwrap_or(0) as i32);
        let motion = MOTIONS.iter().position(|(m, _)| Some(*m) == filter.motion);
        ui.set_motion(motion.map_or(0, |i| i as i32 + 1));
        let hue = Hue::ALL.iter().position(|&h| Some(h) == filter.hue);
        ui.set_colour(hue.map_or(-1, |i| i as i32));
        ui.set_fits(filter.fits);
        ui.set_can_fit(board.is_some() || filter.fits);
        ui.set_fits_text(fits_text(board.as_deref()).into());
        ui.set_by(
            filter
                .by
                .as_ref()
                .map(|by| format!("By {by}"))
                .unwrap_or_default()
                .into(),
        );
        let (long, short) = count_text(total, filter.hue);
        ui.set_count(long.into());
        ui.set_count_short(short.into());
        ui.set_order(order.label().into());
        ui.set_orders(ModelRc::new(VecModel::from(order_rows(order))));
        ui.set_empty_title(page.nothing.title.into());
        ui.set_empty_text(page.nothing.text.into());
        ui.set_empty_main(page.nothing.main.0.into());
        ui.set_empty_other(page.nothing.other.0.into());
        ui.set_empty_note(page.nothing.note.into());
        ui.set_band(page.band.text.into());
        ui.set_band_action(page.band.action.into());
        ui.set_band_icon(if page.band.alert {
            icons.get_alert()
        } else {
            icons.get_download()
        });
    }

    /// The next pass of a wall that is not all there.
    fn sync_page_later(&self) {
        let weak = self.me.clone();
        let wait = Duration::from_millis(16);
        self.preset_models
            .fitting
            .start(TimerMode::SingleShot, wait, move || {
                if let Some(app) = weak.upgrade()
                    && app.state.borrow().screen == Screen::Presets
                {
                    app.sync_page();
                }
            });
    }

    /// Writes the cards near the view. Also when only the looks changed: the wall itself is the same then.
    pub(super) fn sync_wall_cards(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let icons = window.global::<Icons<'_>>();
        let own = window.global::<LedIcons<'_>>();
        let today = self.online_now().map(|secs| (secs / 86_400) as i64);
        // The cards in view whose file is in the cache and not read yet: it says what a look of its own would.
        let mut unread = HashSet::new();
        let (cards, covers, freed) = {
            let mut s = self.state.borrow_mut();
            let looks = Looks::of(&s);
            let s = &mut *s;
            let layout = s.layout.as_ref();
            let p = &mut s.presets;
            let near = p.page.view.cards(p.page.keys.len());
            let around = Around {
                looks: &looks,
                offline: p.online.offline(),
                today,
            };
            let unlit = CoverSpec {
                layout: None,
                art: Art::Strip(Vec::new()),
                framing: Framing::Full,
            };
            let mut covers = vec![unlit; p.page.view.slots()];
            let mut cards = Vec::with_capacity(near.len());
            for (at, slot) in near {
                let Some(entry) = p.entry(&p.page.keys[at]).cloned() else {
                    continue;
                };
                if let Some(remote) = entry.online.as_ref().filter(|r| r.fetch == Fetch::Cached) {
                    unread.insert(remote.index.id.clone());
                }
                let about = p.abouts.of(&entry);
                let placed = p.shelf.of(&entry, layout);
                let homeless = p.shelf.homeless(&entry, layout);
                let (card, mark) = card::card(&entry, &about, &placed, homeless, &around);
                covers[slot] = placed.cover;
                cards.push(PresetCard {
                    at: at as i32,
                    slot: slot as i32,
                    line_icon: mark.glyph(&icons, &own),
                    ..card
                });
            }
            (cards, covers, p.page.view.freed())
        };
        // Before the cards that take the places over are made, which tell that they are in view.
        self.covers_freed(CoverGroup::Presets, &freed);
        self.set_covers(CoverGroup::Presets, covers);
        sync_cards_model(&self.preset_models.cards, cards);
        if !unread.is_empty() {
            self.online_load(|id| unread.contains(id));
        }
    }

    /// The card of `key` says how far its download is; nothing else is built again.
    pub(super) fn sync_card_line(&self, key: &str, line: &str) {
        let cards = &self.preset_models.cards;
        let at = {
            let s = self.state.borrow();
            let is = |card: &PresetCard| {
                let of = s.presets.page.keys.get(card.at as usize);
                of.is_some_and(|k| k == key)
            };
            cards.iter().position(|card| is(&card))
        };
        if let Some((i, mut card)) = at.and_then(|i| Some((i, cards.row_data(i)?))) {
            card.line = line.into();
            cards.set_row_data(i, card);
        }
    }

    /// Another wall begins at its top.
    pub(super) fn narrow(&self, change: impl FnOnce(&mut Filter)) {
        {
            let page = &mut self.state.borrow_mut().presets.page;
            change(&mut page.filter);
            // No card of the old one is looked for in the new one.
            page.keys.clear();
            page.view.stop = 0;
        }
        self.with_page(|ui| {
            ui.set_place(0.0);
            ui.set_stop(0);
        });
        self.sync_page();
    }

    /// Every preset, or every one of `whose`: without a search and a filter.
    pub(super) fn show_all(&self, whose: Whose) {
        self.with_page(|ui| ui.set_search(SharedString::new()));
        self.narrow(|f| {
            *f = Filter {
                whose,
                ..Filter::default()
            };
        });
    }

    /// What a button of the band or of an empty page says.
    fn take(&self, way: Way) {
        match way {
            Way::None => {}
            Way::ShowAll => self.show_all(Whose::All),
            Way::ClearSearch => {
                self.with_page(|ui| ui.set_search(SharedString::new()));
                self.narrow(|f| f.search.clear());
            }
            Way::Import => self.import_file(),
            Way::GoOnline => self.answer_online(true),
            Way::Refresh => self.online_refresh(),
            Way::Stop => self.online_stop(),
            Way::Lampkey => self.show_all(Whose::Lampkey),
            Way::Share => self.share_any(),
        }
    }

    /// A tag on the page of a preset: every preset with that word.
    pub(super) fn browse_word(&self, word: &str) {
        self.show_all(Whose::All);
        self.with_page(|ui| ui.set_search(word.into()));
        self.narrow(|f| f.search = word.to_owned());
        self.go(Screen::Presets);
    }

    /// The button of a card.
    fn card_used(&self, i: i32) {
        let card = self.preset_models.cards.iter().find(|card| card.at == i);
        let (Some(key), Some(card)) = (self.card_key(i), card) else {
            return;
        };
        match card.action.as_str() {
            "Customise" => self.go(Screen::Customise),
            "Update" => self.get_newer(),
            _ => {
                self.state.borrow_mut().presets.selected = Some(key);
                self.use_selected();
            }
        }
    }

    /// The page of the newest Lampkey, in the browser.
    pub(super) fn get_newer(&self) {
        if let Err(e) = self.host.open_url(crate::NEWEST_URL) {
            self.show_error(&format!("Couldn't open the browser: {e}"));
        }
    }

    /// For tests: the names of the presets of the wall, in order.
    #[doc(hidden)]
    pub fn preset_card_names(&self) -> Vec<String> {
        let s = self.state.borrow();
        let keys = s.presets.page.keys.iter();
        let entries = keys.filter_map(|k| s.presets.entry(k));
        entries.map(|e| e.title.clone()).collect()
    }
}

impl super::PresetsState {
    /// There are presets of `whose`, whatever the filter says.
    fn has_any(&self, whose: Whose) -> bool {
        let mut listed = self.online.listed().iter();
        match whose {
            Whose::All | Whose::Lampkey => true,
            Whose::Shared => listed.any(|e| e.source == Source::Online),
            Whose::Yours => !self.yours.is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(places: &[i32]) -> Vec<PresetCard> {
        let card = |&at: &i32| PresetCard {
            at,
            ..PresetCard::default()
        };
        places.iter().map(card).collect()
    }

    #[test]
    fn a_card_that_stays_is_the_same_row() {
        let model = VecModel::from(at(&[0, 1, 2, 3, 4, 5]));
        let wanted: [&[i32]; 5] = [&[1, 4, 5, 6, 7], &[1, 8, 9], &[0, 1, 2], &[], &[3]];
        for places in wanted {
            sync_cards_model(&model, at(places));
            let now: Vec<i32> = model.iter().map(|c| c.at).collect();
            assert_eq!(now, places);
        }
    }

    #[test]
    fn the_count_names_the_colour_where_there_is_room() {
        let said = |n, hue| {
            let (long, short) = count_text(n, hue);
            [long, short]
        };
        assert_eq!(said(303, None), ["303 presets", "303 presets"]);
        assert_eq!(said(1, Some(Hue::Blue)), ["1 blue preset", "1 preset"]);
        assert_eq!(fits_text(Some("60HE+")), "Fits my 60HE+");
        assert_eq!(fits_text(Some("60HE v2 (split space)")), "Fits my keyboard");
        assert_eq!(fits_text(None), "Fits my keyboard");
    }

    #[test]
    fn a_page_that_lists_no_shared_presets_says_nothing_of_github() {
        let old = Standing::Old {
            offline: true,
            age: "2 days ago".into(),
        };
        for whose in [Whose::Lampkey, Whose::Yours] {
            assert_eq!(band(whose, &old), Band::default());
        }
        assert_eq!(
            band(Whose::Shared, &old).text,
            "Can't reach GitHub. These are the presets from your last visit, 2 days ago."
        );
        assert!(band(Whose::All, &Standing::Ask).text.is_empty());
    }

    #[test]
    fn an_empty_page_leads_on() {
        let shared = Filter {
            whose: Whose::Shared,
            ..Filter::default()
        };
        let main = |standing| nothing(&shared, false, &standing, "60HE+").main.1;
        assert_eq!(main(Standing::Ask), Way::GoOnline);
        assert_eq!(main(Standing::Declined), Way::GoOnline);
        assert_eq!(main(Standing::Offline), Way::Refresh);
        assert_eq!(main(Standing::Missing), Way::Share);
        assert_eq!(main(Standing::List), Way::Share);
        let blue = Filter {
            hue: Some(Hue::Blue),
            search: "zebra".into(),
            ..Filter::default()
        };
        let page = nothing(&blue, true, &Standing::List, "60HE+");
        assert_eq!(
            (page.main.1, page.other.1),
            (Way::ShowAll, Way::ClearSearch)
        );
    }
}
