//! The covers: small keyboards on cards, each lit by a look, a preset, an effect or a layer. An area says what its cards
//! show ([`App::set_covers`]) and gives the pictures to its global ([`App::cover_pictures`]); the cards tell through the
//! `Covers` global how large they are, which ones are in view and which one is under the pointer. Only those in view
//! are drawn, and a tick of the timer spends no more than [`BUDGET`] on them.

use std::{
    collections::BTreeSet,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    rc::Rc,
    time::Duration,
};

use led_core::{Layer, Layout, Rgb};
use slint::{ComponentHandle, Image, Model as _, ModelRc, VecModel};

use super::{App, area::on};
use crate::{
    Covers, MainWindow, Screen,
    draw::{Cover, Framing, Style},
    sample::with_layout,
    thumbs,
};

/// The groups of pictures of lighting, named in the views (`group: "looks"` of a card).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverGroup {
    /// Lighting: "My looks" of the strip.
    StripLooks,
    /// Lighting: "Presets" of the strip.
    StripPresets,
    /// My looks.
    Looks,
    /// Customise: the effect of the layer.
    Effect,
    /// Layers.
    Layers,
    /// The effect picker.
    Picker,
    /// Presets.
    Presets,
    /// Choose keys: the preset as it was made.
    Original,
}

impl CoverGroup {
    pub(super) fn of(name: &str) -> Option<CoverGroup> {
        GROUPS.into_iter().find(|group| group.name() == name)
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            CoverGroup::StripLooks => "strip-looks",
            CoverGroup::StripPresets => "strip-presets",
            CoverGroup::Looks => "looks",
            CoverGroup::Effect => "effect",
            CoverGroup::Layers => "layers",
            CoverGroup::Picker => "picker",
            CoverGroup::Presets => "presets",
            CoverGroup::Original => "original",
        }
    }
}

const GROUPS: [CoverGroup; 8] = [
    CoverGroup::StripLooks,
    CoverGroup::StripPresets,
    CoverGroup::Looks,
    CoverGroup::Effect,
    CoverGroup::Layers,
    CoverGroup::Picker,
    CoverGroup::Presets,
    CoverGroup::Original,
];
/// The covers of one tick take no longer than this: half of the 4 ms a tick may cost, for Slint's copy to the window
/// costs about as much again.
const BUDGET: Duration = Duration::from_millis(2);
/// 12 frames a second for a cover in view, unless there are too many; then fewer, but never less than 5.
const PACE: Duration = Duration::from_millis(83);
const SLOWEST: Duration = Duration::from_millis(200);
/// How far card `i` of a page is ahead of the first, so the cards do not all do the same thing at once. A card that
/// plays only under the pointer is not: it goes on from its still picture.
fn phase(group: CoverGroup, i: usize) -> Duration {
    if plays_alone(group) {
        Duration::from_millis(800) * i as u32
    } else {
        Duration::ZERO
    }
}

/// The screen the cards of a group are on.
fn screen_of(group: CoverGroup) -> Screen {
    match group {
        CoverGroup::StripLooks | CoverGroup::StripPresets => Screen::Lighting,
        CoverGroup::Looks => Screen::Looks,
        CoverGroup::Effect => Screen::Customise,
        CoverGroup::Layers => Screen::Layers,
        CoverGroup::Picker => Screen::Picker,
        CoverGroup::Presets => Screen::Presets,
        CoverGroup::Original => Screen::Match,
    }
}

/// The radius of its corners, as in the kit's `Card`: the large ones have `Tokens.radius-sheet`.
fn radius(group: CoverGroup) -> f32 {
    match group {
        CoverGroup::Looks => 18.0,
        _ => 12.0,
    }
}

/// The cards of the strip stand still until the pointer comes.
fn plays_alone(group: CoverGroup) -> bool {
    !matches!(group, CoverGroup::StripLooks | CoverGroup::StripPresets)
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Art {
    Layers(Vec<Layer>),
    /// The colours of a look whose layers are not loaded yet, from left to right.
    Strip(Vec<Rgb>),
}

/// What one card shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CoverSpec {
    /// `None`: the keyboard in use, also when it changes.
    pub layout: Option<Rc<Layout>>,
    pub art: Art,
    pub framing: Framing,
}

struct Card {
    spec: CoverSpec,
    /// [`fingerprint`] of `spec`.
    print: u64,
    moves: bool,
    /// Made when it is first drawn, gone when the card leaves the view or is destroyed.
    cover: Option<Cover>,
    /// Its picture is not, or no longer, the one it should have.
    stale: bool,
    /// The clock when it was at its beginning.
    start: Duration,
    /// The clock when it was drawn last.
    drawn: Duration,
}

impl Card {
    fn new(spec: CoverSpec, print: u64) -> Self {
        Self {
            print,
            moves: matches!(&spec.art, Art::Layers(layers) if thumbs::moves(layers)),
            spec,
            cover: None,
            stale: true,
            start: Duration::ZERO,
            drawn: Duration::ZERO,
        }
    }

    /// Everything about it is drawn again; the picture on screen stays until then.
    fn redraw(&mut self) {
        self.cover = None;
        self.stale = true;
    }
}

/// What a card shows, in short: a sorted or filtered list looks for every card among all the old ones, and comparing
/// this first spares comparing their layers.
fn fingerprint(spec: &CoverSpec) -> u64 {
    let mut hasher = DefaultHasher::new();
    match &spec.art {
        Art::Layers(layers) => serde_json::to_vec(layers)
            .unwrap_or_default()
            .hash(&mut hasher),
        Art::Strip(colors) => colors.hash(&mut hasher),
    }
    hasher.finish()
}

#[derive(Default)]
struct Group {
    size: (u32, u32),
    cards: Vec<Card>,
    pictures: Rc<VecModel<Image>>,
    seen: BTreeSet<usize>,
    hovered: Option<usize>,
}

/// A cover that moves, for the choice of what a tick draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Turn {
    group: usize,
    card: usize,
    hovered: bool,
    /// Since it was drawn last.
    waited: Duration,
}

/// What a tick draws, in order: the one under the pointer, then those that waited longest. The others wait on. The
/// cards of a page are spread over the ticks of [`PACE`]: drawn all at once, every third tick would be a spike.
fn due(mut turns: Vec<Turn>) -> Vec<Turn> {
    let ticks = PACE.as_millis().div_ceil(super::motion::TICK.as_millis()) as usize;
    let hovered = turns.iter().filter(|t| t.hovered).count();
    let share = (turns.len() - hovered).div_ceil(ticks);
    turns.retain(|t| t.hovered || t.waited >= PACE);
    turns.sort_by_key(|t| (!t.hovered, std::cmp::Reverse(t.waited)));
    turns.truncate(hovered + share);
    turns
}

#[derive(Default)]
pub(crate) struct CoverState {
    groups: [Group; GROUPS.len()],
}

impl CoverState {
    fn group(&mut self, group: CoverGroup) -> &mut Group {
        &mut self.groups[index(group)]
    }

    /// The cards in view with their places.
    fn in_view(&self) -> impl Iterator<Item = (usize, usize, &Group, &Card)> {
        self.groups.iter().enumerate().flat_map(|(g, group)| {
            let drawable = group.size.0 > 0 && group.size.1 > 0;
            let seen = group.seen.iter().filter(move |_| drawable);
            seen.filter_map(move |&i| Some((g, i, group, group.cards.get(i)?)))
        })
    }

    fn stale(&self) -> Option<(usize, usize)> {
        let mut stale = self.in_view().filter(|(.., card)| card.stale);
        stale.next().map(|(g, i, ..)| (g, i))
    }

    fn moving(&self) -> impl Iterator<Item = (usize, usize, bool, &Card)> {
        self.in_view().filter_map(|(g, i, group, card)| {
            let hovered = group.hovered == Some(i);
            (card.moves && (hovered || plays_alone(GROUPS[g]))).then_some((g, i, hovered, card))
        })
    }
}

fn index(group: CoverGroup) -> usize {
    GROUPS
        .iter()
        .position(|&g| g == group)
        .expect("every group is listed")
}

impl App {
    pub(super) fn wire_covers(&self, window: &MainWindow) {
        let covers = window.global::<Covers<'_>>();
        on!(self, covers, on_sized, |a, group, w, h| {
            if let Some(group) = CoverGroup::of(&group) {
                a.covers_sized(group, (w.max(0) as u32, h.max(0) as u32));
            }
        });
        on!(self, covers, on_seen, |a, group, i, on| {
            if let (Some(group), Ok(i)) = (CoverGroup::of(&group), usize::try_from(i)) {
                a.cover_seen(group, i, on);
            }
        });
        on!(self, covers, on_kept, |a, group, from, to| {
            if let Some(group) = CoverGroup::of(&group) {
                a.covers_kept(
                    group,
                    from.max(0) as usize..to.max(-1).saturating_add(1) as usize,
                );
            }
        });
        on!(self, covers, on_hovered, |a, group, i, on| {
            if let (Some(group), Ok(i)) = (CoverGroup::of(&group), usize::try_from(i)) {
                a.cover_hovered(group, i, on);
            }
        });
    }

    /// What the cards of `group` show, one per card in their order. Cheap when nothing changed, so call it whenever
    /// the list is written.
    pub(crate) fn set_covers(&self, group: CoverGroup, specs: Vec<CoverSpec>) {
        {
            let mut covers = self.covers.borrow_mut();
            let group = covers.group(group);
            let mut old: Vec<Option<(Card, Option<Image>)>> = std::mem::take(&mut group.cards)
                .into_iter()
                .enumerate()
                .map(|(i, card)| Some((card, group.pictures.row_data(i))))
                .collect();
            let mut pictures = Vec::with_capacity(specs.len());
            for (i, spec) in specs.into_iter().enumerate() {
                // The same card at its place, or moved to it, or a new one.
                let stayed = old
                    .get_mut(i)
                    .and_then(|o| o.take_if(|(c, _)| c.spec == spec));
                let (card, picture) = stayed.unwrap_or_else(|| {
                    let print = fingerprint(&spec);
                    let moved = old
                        .iter_mut()
                        .find_map(|o| o.take_if(|(c, _)| c.print == print && c.spec == spec));
                    moved.unwrap_or_else(|| (Card::new(spec, print), None))
                });
                pictures.push(picture.unwrap_or_default());
                group.cards.push(card);
            }
            super::sync_model(&group.pictures, pictures);
        }
        self.tick_covers();
        self.update_motion();
    }

    /// The pictures of `group`, for the global of its area. They change as they are drawn.
    pub(crate) fn cover_pictures(&self, group: CoverGroup) -> ModelRc<Image> {
        ModelRc::from(self.covers.borrow_mut().group(group).pictures.clone())
    }

    /// For tests: the cards of `group` that count as in view, and the pictures kept for it.
    #[doc(hidden)]
    pub fn covers_held(&self, group: CoverGroup) -> (usize, usize) {
        let mut covers = self.covers.borrow_mut();
        let group = covers.group(group);
        let kept = group.pictures.iter().filter(|p| p.size().width > 0);
        (group.seen.len(), kept.count())
    }

    fn covers_sized(&self, group: CoverGroup, size: (u32, u32)) {
        {
            let mut covers = self.covers.borrow_mut();
            let group = covers.group(group);
            if group.size == size {
                return;
            }
            group.size = size;
            group.cards.iter_mut().for_each(Card::redraw);
        }
        self.update_motion();
    }

    fn cover_seen(&self, group: CoverGroup, i: usize, on: bool) {
        {
            let mut covers = self.covers.borrow_mut();
            let group = covers.group(group);
            if on {
                group.seen.insert(i);
            } else {
                group.seen.remove(&i);
                group.hovered.take_if(|h| *h == i);
                if let Some(card) = group.cards.get_mut(i) {
                    card.cover = None;
                }
            }
        }
        self.update_motion();
    }

    /// The cards of these places went, without a word. Another card may take a place over, and tells then whether it is
    /// in view.
    pub(crate) fn covers_freed(&self, group: CoverGroup, places: &[usize]) {
        let mut covers = self.covers.borrow_mut();
        let group = covers.group(group);
        for i in places {
            group.seen.remove(i);
            group.hovered.take_if(|h| h == i);
            if let Some(card) = group.cards.get_mut(*i) {
                card.redraw();
            }
        }
    }

    /// Cards outside kept are gone: they are not in view, and need no picture.
    fn covers_kept(&self, group: CoverGroup, kept: std::ops::Range<usize>) {
        let (pictures, gone) = {
            let mut covers = self.covers.borrow_mut();
            let group = covers.group(group);
            group.seen.retain(|i| kept.contains(i));
            group.hovered.take_if(|h| !kept.contains(h));
            let mut gone = Vec::new();
            for (i, card) in group.cards.iter_mut().enumerate() {
                if !kept.contains(&i) {
                    card.redraw();
                    gone.push(i);
                }
            }
            (group.pictures.clone(), gone)
        };
        for i in gone {
            if pictures.row_data(i).is_some_and(|p| p.size().width > 0) {
                pictures.set_row_data(i, Image::default());
            }
        }
        self.update_motion();
    }

    fn cover_hovered(&self, group: CoverGroup, i: usize, on: bool) {
        {
            let mut covers = self.covers.borrow_mut();
            let group = covers.group(group);
            let before = group.hovered;
            if on {
                group.hovered = Some(i);
            } else if before == Some(i) {
                group.hovered = None;
            }
        }
        if !on && !plays_alone(group) {
            // Back to its still picture.
            if let Some(card) = self.covers.borrow_mut().group(group).cards.get_mut(i) {
                card.stale |= card.moves;
            }
        }
        self.update_motion();
    }

    /// The layout of the keyboard in use, the theme or the wish for motion changed.
    pub(super) fn redraw_covers(&self) {
        let mut covers = self.covers.borrow_mut();
        for group in &mut covers.groups {
            group.cards.iter_mut().for_each(Card::redraw);
        }
        drop(covers);
        self.update_motion();
    }

    /// The cards of the other screens are gone without a word.
    pub(super) fn forget_covers_off(&self, screen: Screen) {
        for (group, name) in self.covers.borrow_mut().groups.iter_mut().zip(GROUPS) {
            if screen_of(name) != screen {
                group.seen.clear();
                group.hovered = None;
                group.cards.iter_mut().for_each(|c| c.cover = None);
            }
        }
    }

    /// Covers in view that have no picture yet. They are drawn also while nothing may move.
    pub(super) fn covers_wait(&self) -> bool {
        self.state.borrow().window_visible && self.covers.borrow().stale().is_some()
    }

    pub(super) fn covers_move(&self) -> bool {
        self.covers.borrow().moving().next().is_some()
    }

    /// One tick: the stills that are missing, then the next frame of those that move, as many as fit the budget.
    pub(super) fn tick_covers(&self) {
        if !self.state.borrow().window_visible {
            return;
        }
        let begun = self.now();
        let spent = || self.now().saturating_sub(begun);
        loop {
            // The borrow ends here: drawing needs the covers itself.
            let next = self.covers.borrow().stale();
            let Some((g, i)) = next else { break };
            self.draw_cover(g, i, true);
            if spent() >= BUDGET {
                return;
            }
        }
        if !self.may_move() {
            return;
        }
        let clock = self.clock.get();
        let turns = self
            .covers
            .borrow()
            .moving()
            .map(|(group, card, hovered, c)| Turn {
                group,
                card,
                hovered,
                waited: clock.saturating_sub(c.drawn),
            })
            .collect();
        for turn in due(turns) {
            // Over budget a card waits, unless after one more tick it would have waited too long.
            if spent() >= BUDGET && !turn.hovered && turn.waited + super::motion::TICK <= SLOWEST {
                break;
            }
            self.draw_cover(turn.group, turn.card, false);
        }
    }

    fn draw_cover(&self, g: usize, i: usize, still: bool) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let dark = window.global::<crate::Tokens<'_>>().get_dark();
        let scale = window.window().scale_factor();
        let state = self.state.borrow();
        let clock = self.clock.get();
        let mut covers = self.covers.borrow_mut();
        let group = &mut covers.groups[g];
        let size = group.size;
        let Some(card) = group.cards.get_mut(i) else {
            return;
        };
        let layout = card.spec.layout.as_deref().or(state.layout.as_ref());
        let spec = &card.spec;
        let picture = with_layout(layout, |layout| {
            let cover = card.cover.get_or_insert_with(|| {
                let layers = match &spec.art {
                    Art::Layers(layers) => layers.as_slice(),
                    Art::Strip(_) => &[],
                };
                // Its first frame is the still picture.
                card.start = clock.saturating_sub(thumbs::STILL);
                let style = Style::card(dark, scale, radius(GROUPS[g]));
                Cover::new(layout, layers, size, spec.framing, style)
            });
            match &spec.art {
                Art::Strip(colors) => cover.colors(&thumbs::strip(layout, colors)),
                Art::Layers(_) if still => cover.still(),
                Art::Layers(_) => {
                    cover.frame(clock.saturating_sub(card.start) + phase(GROUPS[g], i))
                }
            }
        });
        if still {
            card.start = clock.saturating_sub(thumbs::STILL);
        }
        card.stale = false;
        card.drawn = clock;
        let pictures = group.pictures.clone();
        drop(covers);
        drop(state);
        if i < pictures.row_count() {
            pictures.set_row_data(i, picture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(card: usize, hovered: bool, waited: u64) -> Turn {
        Turn {
            group: 5,
            card,
            hovered,
            waited: Duration::from_millis(waited),
        }
    }

    fn cards(turns: Vec<Turn>) -> Vec<usize> {
        due(turns).iter().map(|t| t.card).collect()
    }

    #[test]
    fn the_card_under_the_pointer_is_first_then_who_waited_longest() {
        let order = cards(vec![
            turn(0, false, 90),
            turn(1, false, 40),
            turn(2, true, 33),
            turn(3, false, 180),
            turn(4, false, 120),
            turn(5, false, 100),
            turn(6, false, 40),
            turn(7, false, 40),
        ]);
        assert_eq!(order, [2, 3, 4, 5], "a card that had its turn waits");
        assert_eq!(cards(vec![turn(0, false, 90), turn(1, false, 40)]), [0]);
    }

    #[test]
    fn a_card_of_the_strip_goes_on_from_its_still_picture() {
        assert_eq!(phase(CoverGroup::StripLooks, 3), Duration::ZERO);
        assert!(phase(CoverGroup::Picker, 3) > Duration::ZERO);
    }

    #[test]
    fn a_page_is_spread_over_the_ticks_and_every_card_gets_its_turn() {
        // As many as a page shows, all due, as right after it opened.
        let mut waited = [99; 14];
        let mut drawn = [0; 14];
        for _ in 0..30 {
            let order = cards((0..14).map(|i| turn(i, false, waited[i])).collect());
            assert!(order.len() <= 5, "{order:?}");
            waited.iter_mut().for_each(|w| *w += 33);
            for i in order {
                waited[i] = 33;
                drawn[i] += 1;
            }
        }
        // 30 ticks are a second: 14 cards in turns of 5 are 10 frames each.
        assert!(drawn.iter().all(|&n| (9..=11).contains(&n)), "{drawn:?}");
    }

    #[test]
    fn the_cards_of_a_page_are_each_at_another_place_of_the_loop() {
        // The loop of a picture is 2.5 s long, 2.1 s when it answers to keys.
        for length in [2500, 2100] {
            let places: BTreeSet<u128> = (0..12)
                .map(|i| phase(CoverGroup::Picker, i).as_millis() % length)
                .collect();
            assert_eq!(places.len(), 12);
        }
    }

    #[test]
    fn every_group_has_a_place_and_a_screen() {
        for (i, group) in GROUPS.into_iter().enumerate() {
            assert_eq!(index(group), i);
            screen_of(group);
        }
    }
}
