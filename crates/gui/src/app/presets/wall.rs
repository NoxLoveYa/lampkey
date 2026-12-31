//! What the Presets page lists (`docs/DESIGN.md` 5.7): the built-in, the shared and the own presets in one wall, what
//! narrows it, and its order. The list can be 2000 long, so what is worked out of a preset is kept until its file or
//! the online list changes, and only the cards near the view are made ([`View`]).

use std::{
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use led_core::{Layout, preset_index::IndexEntry, preset_motion::Motion};

use super::PresetsState;
use crate::{
    hue::Hue,
    online::Failure,
    preset_list::{Card, above_this},
    presets::{Entry, Fetch, Source},
};

/// Placing the keys of a preset for "Fits my keyboard" takes a moment, and there may be 2000. One pass places this
/// many for this long, and the next one goes on: no frame waits for it.
const PLACED_A_PASS: usize = 64;
const PASS_TIME: Duration = Duration::from_millis(3);

/// Whose presets are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Whose {
    #[default]
    All,
    Lampkey,
    Shared,
    Yours,
}

impl Whose {
    pub(super) const ALL: [Whose; 4] = [Whose::All, Whose::Lampkey, Whose::Shared, Whose::Yours];
}

pub(super) const MOTIONS: [(Motion, &str); 3] = [
    (Motion::Still, "Still"),
    (Motion::Moves, "Moves"),
    (Motion::Reacts, "Reacts to typing"),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Order {
    #[default]
    NewFirst,
    ByName,
    LampkeyFirst,
}

impl Order {
    pub(super) const ALL: [Order; 3] = [Order::NewFirst, Order::ByName, Order::LampkeyFirst];

    pub(super) fn label(self) -> &'static str {
        match self {
            Order::NewFirst => "New first",
            Order::ByName => "By name",
            Order::LampkeyFirst => "Lampkey first",
        }
    }
}

/// What leaves presets out of the wall. A preset has to pass all of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Filter {
    pub whose: Whose,
    pub search: String,
    pub motion: Option<Motion>,
    pub hue: Option<Hue>,
    /// Only those the keyboard has every painted key of.
    pub fits: bool,
    /// Only those of this person.
    pub by: Option<String>,
}

impl Filter {
    pub(super) fn searches(&self) -> bool {
        !self.search.trim().is_empty()
    }

    /// Something besides the search and whose they are.
    pub(super) fn picks(&self) -> bool {
        self.motion.is_some() || self.hue.is_some() || self.fits || self.by.is_some()
    }

    pub(super) fn narrows(&self) -> bool {
        self.searches() || self.picks()
    }

    /// `"zebra", still and pink`: what a page without a match says it looks for.
    pub(super) fn words(&self, board: &str) -> String {
        let mut words = Vec::new();
        if self.searches() {
            let cut: String = self.search.trim().chars().take(40).collect();
            words.push(format!("\u{201c}{cut}\u{201d}"));
        }
        words.extend(self.motion.map(|m| {
            let word = match m {
                Motion::Still => "still",
                Motion::Moves => "moving",
                Motion::Reacts => "reacting to typing",
            };
            word.to_owned()
        }));
        words.extend(self.hue.map(|h| h.name().to_lowercase()));
        if self.fits {
            words.push(format!("made to fit your {board}"));
        }
        words.extend(self.by.as_ref().map(|by| format!("by {by}")));
        words.extend(match self.whose {
            Whose::All => None,
            Whose::Lampkey => Some("by Lampkey".to_owned()),
            Whose::Shared => Some("shared".to_owned()),
            Whose::Yours => Some("your own".to_owned()),
        });
        match words.split_last() {
            None => String::new(),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        }
    }
}

/// What the wall reads of a preset.
pub(super) struct About {
    /// `None` for a file that cannot be read.
    pub card: Option<Card>,
    /// It comes with the app. Never by the author a file or the online list names: anyone can write that.
    pub lampkey: bool,
    /// Its name and everything the search looks at, in lower case.
    name: String,
    words: String,
}

impl About {
    fn of(entry: &Entry) -> Self {
        let card = facts(entry);
        let words = match &card {
            Some(card) => card.words(),
            None => entry.title.to_lowercase(),
        };
        Self {
            lampkey: entry.source == Source::BuiltIn,
            name: entry.title.to_lowercase(),
            words,
            card,
        }
    }

    fn whose(&self, entry: &Entry) -> Whose {
        match entry.source {
            _ if self.lampkey => Whose::Lampkey,
            Source::Yours => Whose::Yours,
            _ => Whose::Shared,
        }
    }

    fn is_by(&self, name: &str) -> bool {
        let author = self.card.as_ref().and_then(|c| c.author.as_ref());
        author.is_some_and(|a| a.to_lowercase() == name.to_lowercase())
    }
}

/// What the page reads of an entry; `None` for a file that cannot be read.
pub(super) fn facts(entry: &Entry) -> Option<Card> {
    let Some(remote) = entry.online.as_ref().filter(|_| entry.item.is_err()) else {
        return entry.preset().map(Card::of);
    };
    let mut card = Card::of_index(&remote.index);
    if let Fetch::Failed(Failure::Newer(app)) = &remote.fetch {
        card.needs = Some(above_this(app.as_deref().unwrap_or_default()));
    }
    Some(card)
}

/// What was worked out holds for the same line of the online list and the same state of its file.
#[derive(Clone)]
pub(super) struct Stamp {
    index: Option<Arc<IndexEntry>>,
    here: bool,
    newer: bool,
}

impl Stamp {
    pub(super) fn of(entry: &Entry) -> Self {
        let remote = entry.online.as_ref();
        Self {
            index: remote.map(|r| r.index.clone()),
            here: entry.item.is_ok(),
            newer: remote.is_some_and(|r| matches!(r.fetch, Fetch::Failed(Failure::Newer(_)))),
        }
    }

    pub(super) fn holds(&self, entry: &Entry) -> bool {
        let index = match (&self.index, &entry.online) {
            (Some(index), Some(remote)) => Arc::ptr_eq(index, &remote.index),
            (None, None) => true,
            _ => false,
        };
        let now = Self::of(entry);
        index && self.here == now.here && self.newer == now.newer
    }
}

/// The [`About`] of every preset seen so far, by key.
#[derive(Default)]
pub(crate) struct Abouts(HashMap<String, (Stamp, Rc<About>)>);

impl Abouts {
    pub(super) fn of(&mut self, entry: &Entry) -> Rc<About> {
        if let Some((stamp, about)) = self.0.get(&entry.key)
            && stamp.holds(entry)
        {
            return about.clone();
        }
        let about = Rc::new(About::of(entry));
        let kept = (Stamp::of(entry), about.clone());
        self.0.insert(entry.key.clone(), kept);
        about
    }

    /// Files of `source` ("yours/") were read again: they may have other content under the same name.
    pub(super) fn forget(&mut self, source: &str) {
        self.0.retain(|key, _| !key.starts_with(source));
    }
}

/// Whether `filter` leaves it in the wall, but for "Fits my keyboard", which has to place its keys. A file that cannot be read shows unless it is asked for something the file
/// cannot say, so that it can be seen and deleted.
fn passes(filter: &Filter, entry: &Entry, about: &About) -> bool {
    let whose = filter.whose == Whose::All || filter.whose == about.whose(entry);
    let search = filter.search.to_lowercase();
    if !whose || !search.split_whitespace().all(|w| about.words.contains(w)) {
        return false;
    }
    let Some(card) = &about.card else {
        return !filter.picks();
    };
    filter.motion.is_none_or(|m| card.motion == m)
        && filter.hue.is_none_or(|h| card.hues.has(h))
        && filter.by.as_ref().is_none_or(|by| about.is_by(by))
}

impl PresetsState {
    /// The keys of the presets that pass the filter, in the order of the page. `false`: "Fits my keyboard" has not
    /// placed the keys of all of them yet. The keys are then the first of the wall, and another call gives more.
    pub(super) fn wall(&mut self, layout: Option<&Layout>) -> (Vec<String>, bool) {
        let page = &self.page;
        let own = self.builtin.iter().chain(&self.yours);
        let mut found: Vec<(&Entry, Rc<About>)> = Vec::new();
        for entry in own.chain(self.online.listed()) {
            let about = self.abouts.of(entry);
            if passes(&page.filter, entry, &about) {
                found.push((entry, about));
            }
        }
        // By name in the end, and by key, so that two of one name never change places.
        found.sort_unstable_by(|(a, x), (b, y)| {
            let first = match page.order {
                Order::NewFirst => b.day.cmp(&a.day),
                Order::ByName => std::cmp::Ordering::Equal,
                Order::LampkeyFirst => (x.whose(a) as u8).cmp(&(y.whose(b) as u8)),
            };
            first
                .then_with(|| x.name.cmp(&y.name))
                .then_with(|| a.key.cmp(&b.key))
        });
        if !page.filter.fits {
            let keys = found.into_iter().map(|(e, _)| e.key.clone());
            return (keys.collect(), true);
        }
        // In the order of the wall, so that what comes with a later pass comes below what is on show.
        let begun = Instant::now();
        let mut placed = 0;
        let mut keys = Vec::new();
        for (entry, _) in found {
            if !self.shelf.knows(entry) {
                if placed >= PLACED_A_PASS || (placed > 0 && begun.elapsed() >= PASS_TIME) {
                    return (keys, false);
                }
                placed += 1;
            }
            // A file that cannot be read is left out before: it has no card.
            if self.shelf.homeless(entry, layout) == 0 {
                keys.push(entry.key.clone());
            }
        }
        (keys, true)
    }

    /// How many presets of the page are by `name`.
    pub(super) fn count_by(&mut self, name: &str) -> usize {
        let own = self.builtin.iter().chain(&self.yours);
        let all = own.chain(self.online.listed());
        all.filter(|e| self.abouts.of(e).is_by(name)).count()
    }
}

/// The cards that exist: those near the view, and the one Tab goes to. Each has a place for its picture, a `slot`, for
/// as long as it exists.
#[derive(Debug, Default)]
pub(crate) struct View {
    from: usize,
    to: usize,
    pub(super) stop: usize,
    /// The card of each slot, by its place in the wall.
    slots: Vec<Option<usize>>,
    /// The slots whose card went since [`View::freed`] was asked.
    freed: Vec<usize>,
}

impl View {
    pub(super) fn show(&mut self, from: usize, to: usize, stop: usize) {
        (self.from, self.to, self.stop) = (from, to, stop);
    }

    /// The places of the cards of a wall `len` long and the slot of each, in the order of the wall.
    pub(super) fn cards(&mut self, len: usize) -> Vec<(usize, usize)> {
        // Before the page has told its size: what a small window shows.
        let to = if self.to == 0 { 20 } else { self.to };
        let mut cards: Vec<usize> = (self.from.min(len)..to.min(len)).collect();
        if self.stop < len && !cards.contains(&self.stop) {
            let at = cards.partition_point(|&c| c < self.stop);
            cards.insert(at, self.stop);
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.take_if(|c| !cards.contains(c)).is_some() {
                self.freed.push(i);
            }
        }
        let mut placed = Vec::with_capacity(cards.len());
        for card in cards {
            let slot = match self.slots.iter().position(|s| *s == Some(card)) {
                Some(slot) => slot,
                None => {
                    let free = self.slots.iter().position(Option::is_none);
                    free.unwrap_or_else(|| {
                        self.slots.push(None);
                        self.slots.len() - 1
                    })
                }
            };
            self.slots[slot] = Some(card);
            placed.push((card, slot));
        }
        placed
    }

    pub(super) fn slots(&self) -> usize {
        self.slots.len()
    }

    /// The slots whose card is gone, also those another card has by now.
    pub(super) fn freed(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.freed)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use led_core::{
        EffectKind, EffectSpec, KeyId, Layer, Rgb,
        preset::{LayoutRef, Meta, Preset},
    };

    use super::*;
    use crate::{presets::day_of, sample};

    fn entry(source: Source, name: &str, by: &str, day: &str, layer: Layer) -> Entry {
        let meta = Meta {
            author: Some(by.to_owned()).filter(|b| !b.is_empty()),
            tags: vec!["calm".into()],
            ..Meta::default()
        };
        let layout = LayoutRef {
            id: "wooting/two-he-iso".into(),
            name: None,
        };
        let preset = Preset::from_layer(&layer, name, meta, Some(layout));
        let from = match source {
            Source::BuiltIn => "builtin",
            Source::Yours => "yours",
            Source::Online => "online",
        };
        Entry {
            key: format!("{from}/{name}"),
            source,
            file: None,
            title: name.to_owned(),
            item: Ok(Arc::new(preset)),
            online: None,
            day: day_of(day),
        }
    }

    fn still(r: u8, g: u8, b: u8) -> Layer {
        Layer::new(EffectSpec::solid(Rgb::new(r, g, b)))
    }

    fn painted(key: KeyId) -> Layer {
        let keys = [(key, Rgb::new(255, 0, 0))].into();
        Layer::new(EffectSpec::Paint { keys })
    }

    /// Three of Lampkey, two of the person.
    fn presets() -> PresetsState {
        use Source::{BuiltIn, Yours};
        let mut wave = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        *wave.effect.colors_mut().unwrap() = vec![Rgb::new(0, 60, 255)];
        let ripple = Layer::new(EffectSpec::default_for(EffectKind::Ripple));
        PresetsState {
            builtin: vec![
                entry(BuiltIn, "Ocean", "Lampkey", "2026-12-20", wave),
                entry(BuiltIn, "Ash", "Lampkey", "2026-12-20", still(20, 60, 255)),
                entry(BuiltIn, "Drops", "Lampkey", "2026-12-23", ripple),
            ],
            yours: vec![
                entry(Yours, "Zed", "Kiko", "2026-12-24", painted(KeyId::F1)),
                entry(Yours, "Bay", "", "2026-12-01", painted(KeyId::KeyA)),
            ],
            ..PresetsState::default()
        }
    }

    fn names(s: &mut PresetsState, change: impl FnOnce(&mut Filter)) -> Vec<String> {
        let mut filter = Filter::default();
        change(&mut filter);
        s.page.filter = filter;
        let layout = sample::ansi_60(false);
        s.shelf.for_layout(Some(&layout));
        let (mut keys, mut done) = s.wall(Some(&layout));
        while !done {
            (keys, done) = s.wall(Some(&layout));
        }
        let name = |k: String| k.split_once('/').unwrap().1.to_owned();
        keys.into_iter().map(name).collect()
    }

    #[test]
    fn the_orders() {
        let mut s = presets();
        assert_eq!(
            names(&mut s, |_| {}),
            ["Zed", "Drops", "Ash", "Ocean", "Bay"]
        );
        s.page.order = Order::ByName;
        assert_eq!(
            names(&mut s, |_| {}),
            ["Ash", "Bay", "Drops", "Ocean", "Zed"]
        );
        s.page.order = Order::LampkeyFirst;
        assert_eq!(
            names(&mut s, |_| {}),
            ["Ash", "Drops", "Ocean", "Bay", "Zed"]
        );
    }

    #[test]
    fn the_filters_narrow_the_wall_together() {
        let mut s = presets();
        s.page.order = Order::ByName;
        let mut shows = |change: fn(&mut Filter)| names(&mut s, change);
        assert_eq!(
            shows(|f| f.whose = Whose::Lampkey),
            ["Ash", "Drops", "Ocean"]
        );
        assert_eq!(shows(|f| f.whose = Whose::Yours), ["Bay", "Zed"]);
        assert!(shows(|f| f.whose = Whose::Shared).is_empty());
        assert_eq!(
            shows(|f| f.motion = Some(Motion::Still)),
            ["Ash", "Bay", "Zed"]
        );
        assert_eq!(shows(|f| f.motion = Some(Motion::Reacts)), ["Drops"]);
        assert_eq!(shows(|f| f.hue = Some(Hue::Blue)), ["Ash", "Ocean"]);
        assert_eq!(shows(|f| f.by = Some("kiko".into())), ["Zed"]);
        assert_eq!(
            shows(|f| f.search = " CALM kik".into()),
            ["Zed"],
            "tag, author"
        );
        assert_eq!(shows(|f| f.search = "ripple".into()), ["Drops"], "effect");
        // A 60 % keyboard has no F1.
        assert_eq!(shows(|f| f.fits = true), ["Ash", "Bay", "Drops", "Ocean"]);
        assert_eq!(
            shows(|f| {
                f.hue = Some(Hue::Blue);
                f.motion = Some(Motion::Moves);
            }),
            ["Ocean"]
        );
        assert!(
            shows(|f| {
                f.hue = Some(Hue::Blue);
                f.search = "zed".into();
            })
            .is_empty()
        );
    }

    #[test]
    fn a_shared_preset_that_names_lampkey_as_its_author_is_not_lampkeys() {
        let claims = entry(
            Source::Online,
            "Fake",
            "Lampkey",
            "2026-12-20",
            still(1, 2, 3),
        );
        let mut abouts = Abouts::default();
        assert_eq!(abouts.of(&claims).whose(&claims), Whose::Shared);
    }

    #[test]
    fn a_file_that_cannot_be_read_stays_to_be_deleted() {
        let mut s = presets();
        s.yours[0].item = Err(crate::presets::Unreadable {
            why: "not a valid preset".into(),
            newer: false,
        });
        assert_eq!(names(&mut s, |f| f.whose = Whose::Yours), ["Zed", "Bay"]);
        assert_eq!(names(&mut s, |f| f.search = "zed".into()), ["Zed"]);
        assert!(names(&mut s, |f| f.search = "kiko".into()).is_empty());
        assert!(!names(&mut s, |f| f.fits = true).contains(&"Zed".to_owned()));
    }

    #[test]
    fn a_person_is_counted_over_the_whole_page_whatever_is_filtered() {
        let mut s = presets();
        s.page.filter.search = "zed".into();
        assert_eq!(s.count_by("lampkey"), 3);
        assert_eq!(s.count_by("Kiko"), 1);
    }

    #[test]
    fn an_empty_page_says_what_was_looked_for() {
        let mut filter = Filter {
            search: " zebra ".into(),
            motion: Some(Motion::Still),
            hue: Some(Hue::Pink),
            ..Filter::default()
        };
        assert_eq!(
            filter.words("60HE+"),
            "\u{201c}zebra\u{201d}, still and pink"
        );
        filter = Filter {
            fits: true,
            ..Filter::default()
        };
        assert_eq!(filter.words("60HE+"), "made to fit your 60HE+");
        assert!(filter.narrows() && !filter.searches());
        filter = Filter {
            search: "  ".into(),
            whose: Whose::Shared,
            ..Filter::default()
        };
        assert!(!filter.narrows(), "a blank search");
    }

    #[test]
    fn a_card_keeps_its_picture_while_it_exists_and_few_exist() {
        let mut view = View::default();
        view.show(0, 12, 0);
        let first = view.cards(2000);
        assert_eq!(first.len(), 12);
        view.show(4, 16, 0);
        let second = view.cards(2000);
        // Those of the first row went, but for the one Tab goes to.
        let places: Vec<usize> = second.iter().map(|c| c.0).collect();
        assert_eq!(places, [&[0][..], &(4..16).collect::<Vec<_>>()].concat());
        for card in &second[..9] {
            assert!(first.contains(card), "{card:?} has another slot");
        }
        for from in (0..1900).step_by(4) {
            view.show(from, from + 20, from + 5);
            let cards = view.cards(2000);
            let slots: BTreeSet<usize> = cards.iter().map(|c| c.1).collect();
            assert_eq!(slots.len(), cards.len(), "two cards with one picture");
        }
        assert!(view.slots() <= 33, "{}", view.slots());
        assert!(!view.freed().is_empty() && view.freed().is_empty());
        // A shorter wall: no card past its end.
        assert_eq!(view.cards(3).len(), 0);
        view.show(0, 20, 0);
        assert_eq!(view.cards(3).len(), 3);
    }
}
