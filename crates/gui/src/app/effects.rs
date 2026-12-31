//! The effect picker: every effect and every preset of one layer as a picture, and what choosing one does to the layer.

use std::rc::Rc;

use led_core::{EffectKind, Layer, Rgb, Role};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App, CoverGroup,
    area::{Area, on},
    layer_presets::{named_by_choice, offered},
    layers, sync_model,
};
use crate::{
    Choice, MainWindow, PickerCard, PickerGroup, PickerUi, Screen, draft::Draft, effect_list,
    layer_view, preset_list, presets::Entry, roles, thumbs,
};

/// The area `picker`: `ui/picker`.
pub(crate) struct Picker;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct PickerState {
    /// It was opened to add a layer, not to change the chosen one.
    adds: bool,
    filter: Filter,
    /// What the cards offer, one each.
    offers: Vec<Offer>,
    cards: Rc<VecModel<PickerCard>>,
    groups: Rc<VecModel<PickerGroup>>,
    chips: Rc<VecModel<Choice>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Effects,
    Presets,
    Yours,
}

/// What of all there is to show.
#[derive(Debug, Clone)]
struct Filter {
    tab: Tab,
    /// What the layer is to do in the look: the pages of the picker. A search looks on all of them.
    role: Role,
    search: String,
    /// "In my colours" for the effects, "Take the colours only" for the presets.
    switched: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self::of(Role::Base)
    }
}

impl Filter {
    fn of(role: Role) -> Self {
        Self {
            tab: Tab::default(),
            role,
            search: String::new(),
            switched: false,
        }
    }

    fn searches(&self) -> bool {
        !self.search.trim().is_empty()
    }

    /// Every preset is `layer` in other colours: there is one role on show, that of the layer.
    fn colors_only(&self) -> bool {
        self.switched && self.tab != Tab::Effects
    }
}

/// `word` of a search means an effect of `kind`: its name, its theme, its role, or "typing".
fn means(kind: EffectKind, word: &str) -> bool {
    let role = kind.role();
    let theme = effect_list::effect(kind).map_or("", |e| e.group.label());
    let typing = if role == Role::Reactive { "typing" } else { "" };
    let words = [kind.label(), theme, roles::word(roles::of(role)), typing];
    words.iter().any(|t| t.to_lowercase().contains(word))
}

/// What a card is: a layer to add, or an effect to put into the layer.
#[derive(Debug, Clone, PartialEq)]
struct Offer {
    name: String,
    sentence: String,
    /// The layer has it now.
    chosen: bool,
    layer: Layer,
}

impl Offer {
    fn role(&self) -> Role {
        self.layer.effect.kind().role()
    }
}

/// Every effect the search finds, once. `colors` instead of their own.
fn effect_offers(search: &str, colors: Option<&[Rgb]>, now: Option<EffectKind>) -> Vec<Offer> {
    let search = search.to_lowercase();
    let found = effect_list::all().into_iter().filter(|e| {
        let mut words = search.split_whitespace();
        words.all(|word| means(e.kind, word) || e.sentence.to_lowercase().contains(word))
    });
    found
        .map(|e| {
            let mut layer = thumbs::demo_layer(e.kind);
            if let (Some(own), Some(colors)) = (layer.effect.colors_mut(), colors) {
                *own = colors.to_vec();
            }
            Offer {
                name: e.name.to_owned(),
                sentence: e.sentence.to_owned(),
                chosen: now == Some(e.kind),
                layer,
            }
        })
        .collect()
}

/// The layers of `entries` that the search finds. With "Take the colours only" they are `layer` in the colours of each.
fn preset_offers<'a>(
    filter: &Filter,
    entries: impl Iterator<Item = &'a Entry>,
    layer: Option<&Layer>,
) -> Vec<Offer> {
    let search = filter.search.to_lowercase();
    let mut offers: Vec<Offer> = Vec::new();
    for entry in entries {
        let Some(preset) = entry.preset() else {
            continue;
        };
        let card = preset_list::Card::of(preset);
        for (name, of_preset) in offered(entry) {
            let kind = of_preset.effect.kind();
            let found = search.split_whitespace().all(|word| {
                card.found(word) || name.to_lowercase().contains(word) || means(kind, word)
            });
            if !found {
                continue;
            }
            let mut offered = of_preset.clone();
            offered.name = name.to_owned();
            offered.enabled = true;
            if filter.colors_only() {
                let (Some(layer), Some(colors)) = (layer, of_preset.effect.colors()) else {
                    continue;
                };
                offered.effect = layer.effect.clone();
                if let Some(own) = offered.effect.colors_mut() {
                    *own = colors.to_vec();
                }
            }
            // The same ripple can lie on two bases.
            if offers.iter().any(|o| o.layer == offered) {
                continue;
            }
            offers.push(Offer {
                name: name.to_owned(),
                sentence: card.description.clone().unwrap_or_default(),
                chosen: layer.is_some_and(|l| l.effect == offered.effect),
                layer: offered,
            });
        }
    }
    // Two presets can be the same but for their name: one card is the chosen one.
    let named = |o: &Offer| o.chosen && layer.is_some_and(|l| l.name == o.name);
    let now = offers
        .iter()
        .position(named)
        .or_else(|| offers.iter().position(|o| o.chosen));
    for (i, offer) in offers.iter_mut().enumerate() {
        offer.chosen = Some(i) == now;
    }
    offers
}

/// What of `offers` is on show: the page of the chosen role, or with a search every role that has some.
fn pages(filter: &Filter, offers: Vec<Offer>) -> Vec<(Option<Role>, Vec<Offer>)> {
    if filter.colors_only() {
        return vec![(None, offers)];
    }
    let shown = |role: &Role| filter.searches() || *role == filter.role;
    roles::ALL
        .into_iter()
        .filter(shown)
        .map(|role| {
            let of_role = offers.iter().filter(|o| o.role() == role);
            (Some(role), of_role.cloned().collect::<Vec<_>>())
        })
        .filter(|(_, offers)| !offers.is_empty())
        .collect()
}

/// The page "Add a layer" opens on: the first role the look has nothing of, from the ground up.
fn missing(layers: &[Layer]) -> Role {
    if !roles::has_base(layers) {
        return Role::Base;
    }
    let has = |role: Role| layers.iter().any(|l| l.effect.kind().role() == role);
    let mut above = [Role::Animated, Role::Reactive].into_iter();
    above.find(|&r| !has(r)).unwrap_or(Role::Animated)
}

/// Where the cards of groups of `sizes` stand, `columns` side by side: column, row through all groups, group, and the
/// cards over and under each.
fn places(sizes: &[usize], columns: usize) -> Vec<PickerCard> {
    // Of every row: its group, its first card and how many it has.
    let mut rows: Vec<(usize, usize, usize)> = Vec::new();
    let mut first = 0;
    for (group, &size) in sizes.iter().enumerate() {
        for start in (0..size).step_by(columns) {
            rows.push((group, first + start, (size - start).min(columns)));
        }
        first += size;
    }
    let beside = |row: Option<&(usize, usize, usize)>, column: usize, own: usize| {
        row.map_or(own, |&(_, start, n)| start + column.min(n - 1)) as i32
    };
    let mut cards = Vec::with_capacity(first);
    for (row, &(group, start, n)) in rows.iter().enumerate() {
        for column in 0..n {
            let own = start + column;
            let over = row.checked_sub(1).and_then(|r| rows.get(r));
            cards.push(PickerCard {
                column: column as i32,
                row: row as i32,
                group: group as i32,
                up: beside(over, column, own),
                down: beside(rows.get(row + 1), column, own),
                ..PickerCard::default()
            });
        }
    }
    cards
}

/// `layer` with the effect of `offer`. Keys, strength, mix, brightness and visibility stay; the name is the one of the
/// preset, or none, unless the user gave it (`docs/DESIGN.md` §5.6). With `colors_only` the name stays too.
fn taken(layer: &Layer, offer: &Offer, from_preset: bool, colors_only: bool, auto: bool) -> Layer {
    let mut next = layer.clone();
    next.effect = offer.layer.effect.clone();
    if !colors_only && (auto || layer.name.is_empty()) {
        next.name = if from_preset {
            offer.name.clone()
        } else {
            String::new()
        };
    }
    next
}

impl Area for Picker {
    fn wire(&self, app: &App, window: &MainWindow) {
        app.wire_picker(window);
    }

    fn opened(&self, app: &App, _: Screen) {
        {
            let mut s = app.state.borrow_mut();
            let draft = s.draft.as_ref();
            let role = match draft.and_then(Draft::selected_layer) {
                Some(layer) if !s.effects.adds => layer.effect.kind().role(),
                _ => missing(draft.map_or(&[], |d| &d.profile().layers)),
            };
            s.effects.filter = Filter::of(role);
        }
        // Its cards of presets, and the names they give a layer, need the files.
        app.online_load(|_| true);
        app.show_offers();
        app.with_picker(|ui| ui.set_called(ui.get_stop()));
    }

    fn closed(&self, app: &App, _: Screen) {
        app.state.borrow_mut().effects.adds = false;
    }

    fn parent(&self, app: &App, _: Screen) -> Option<Screen> {
        Some(if app.state.borrow().effects.adds {
            Screen::Layers
        } else {
            Screen::Customise
        })
    }

    fn draft_changed(&self, app: &App, sliders: bool) {
        if sliders {
            app.sync_offers();
        }
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_offers();
    }
}

impl App {
    fn with_picker<R>(&self, f: impl FnOnce(&PickerUi<'_>) -> R) -> Option<R> {
        let window = self.window.upgrade()?;
        Some(f(&window.global::<PickerUi<'_>>()))
    }

    fn wire_picker(&self, window: &MainWindow) {
        let ui = window.global::<PickerUi<'_>>();
        {
            let s = self.state.borrow();
            ui.set_cards(ModelRc::from(s.effects.cards.clone()));
            ui.set_groups(ModelRc::from(s.effects.groups.clone()));
            ui.set_chips(ModelRc::from(s.effects.chips.clone()));
        }
        ui.set_pictures(self.cover_pictures(CoverGroup::Picker));
        on!(self, ui, on_pick_tab, |a, i| {
            let tab = [Tab::Effects, Tab::Presets, Tab::Yours][i.clamp(0, 2) as usize];
            a.filter_offers(|f| (f.tab, f.switched) = (tab, false));
        });
        on!(self, ui, on_pick_chip, |a, i| {
            // A role is a page, a search goes through all of them: it ends here.
            let role = roles::ALL[i.clamp(0, 3) as usize];
            a.filter_offers(|f| (f.role, f.search) = (role, String::new()));
        });
        on!(self, ui, on_searched, |a| {
            let text = a.with_picker(|ui| ui.get_search().to_string());
            a.filter_offers(|f| f.search = text.unwrap_or_default());
        });
        on!(self, ui, on_toggle_switch, |a| a
            .filter_offers(|f| f.switched = !f.switched));
        on!(self, ui, on_show_all, |a| a.filter_offers(|f| {
            // Without a search it was the page that had nothing.
            if !f.searches() {
                f.tab = Tab::Effects;
            }
            f.search.clear();
        }));
        on!(self, ui, on_choose, |a, i| a.choose_offer(i as usize));
    }

    /// "Add a layer": the picker makes a new layer of what is chosen. `go(Screen::Picker)` changes the chosen layer.
    pub(crate) fn ask_new_layer(&self) {
        if self.with_draft(|d| d.can_add()) == Some(false) {
            self.toast(layers::FULL);
            return;
        }
        self.state.borrow_mut().effects.adds = true;
        self.go(Screen::Picker);
    }

    fn filter_offers(&self, edit: impl FnOnce(&mut Filter)) {
        edit(&mut self.state.borrow_mut().effects.filter);
        self.show_offers();
    }

    /// Other cards: they are shown from the top.
    fn show_offers(&self) {
        self.sync_offers();
        let offers = &self.state.borrow().effects.offers;
        let now = offers.iter().position(|o| o.chosen).unwrap_or(0);
        self.with_picker(|ui| {
            ui.set_place(0.0);
            ui.set_stop(now as i32);
        });
    }

    /// Writes what the filter leaves into the picker, while it is on show.
    pub(super) fn sync_offers(&self) {
        if self.state.borrow().screen != Screen::Picker {
            return;
        }
        let look = self.look_name();
        let (filter, layer, adds, groups, any) = {
            let s = self.state.borrow();
            let filter = s.effects.filter.clone();
            let layer = s.draft.as_ref().and_then(Draft::selected_layer).cloned();
            let adds = s.effects.adds || layer.is_none();
            let now = layer.as_ref().filter(|_| !adds);
            let [builtin, yours, downloaded] = s.presets.local();
            let of_tab = || match filter.tab {
                Tab::Yours => yours.iter().chain(&[]),
                _ => builtin.iter().chain(downloaded),
            };
            let (offers, any) = if filter.tab == Tab::Effects {
                let mine = layer.as_ref().filter(|_| filter.switched);
                let colors = mine.and_then(|l| l.effect.colors());
                let kind = now.map(|l| l.effect.kind());
                (effect_offers(&filter.search, colors, kind), true)
            } else {
                let any = of_tab().any(|e| !offered(e).is_empty());
                (preset_offers(&filter, of_tab(), now), any)
            };
            let groups = pages(&filter, offers);
            (filter, layer, adds, groups, any)
        };
        let sizes: Vec<usize> = groups.iter().map(|g| g.1.len()).collect();
        let columns = self.with_picker(|ui| ui.get_columns()).unwrap_or(1).max(1);
        let mut cards = places(&sizes, columns as usize);
        let first_row = |g: usize| cards.iter().find(|c| c.group == g as i32).map(|c| c.row);
        let headings: Vec<PickerGroup> = groups
            .iter()
            .enumerate()
            .filter_map(|(g, (role, _))| {
                let role = (*role)?;
                Some(PickerGroup {
                    // The chip above says the word of the one that is open.
                    named: filter.searches(),
                    mark: roles::marked(roles::of(role)),
                    sentence: roles::sentence(role).into(),
                    row: first_row(g).unwrap_or(0),
                })
            })
            .collect();
        let offers: Vec<Offer> = groups.into_iter().flat_map(|g| g.1).collect();
        for (card, offer) in cards.iter_mut().zip(&offers) {
            card.name = offer.name.as_str().into();
            card.role = roles::word(roles::of(offer.role())).into();
            card.sentence = offer.sentence.as_str().into();
            card.chosen = offer.chosen;
        }
        let covers = offers
            .iter()
            .map(|offer| {
                let over = offer.role() != Role::Base;
                if adds {
                    return layers::cover_of(&offer.layer, false, over);
                }
                // The layer takes the effect and keeps its own keys and brightness.
                layers::cover_of(&Layer::new(offer.layer.effect.clone()), false, over)
            })
            .collect();
        let window = self.window.upgrade();
        let chips = roles::ALL.map(|role| {
            let mark = roles::marked(roles::of(role));
            Choice {
                text: mark.word,
                // The view draws the picture of it (`RoleArt.choices`).
                mark: window
                    .as_ref()
                    .map(|w| roles::glyph(w, mark.role))
                    .unwrap_or_default(),
                ..Choice::default()
            }
        });
        let chips: Vec<Choice> = if any && !filter.colors_only() {
            chips.into()
        } else {
            Vec::new()
        };
        self.sync_offer_words(&filter, layer.as_ref(), adds, any, &look);
        let (groups_model, cards_model, chips_model) = {
            let mut s = self.state.borrow_mut();
            s.effects.offers = offers;
            let p = &s.effects;
            (p.groups.clone(), p.cards.clone(), p.chips.clone())
        };
        let starts = (0..).zip(&cards).filter(|(_, c)| c.column == 0);
        let starts: Vec<i32> = starts.map(|(i, _)| i).chain([cards.len() as i32]).collect();
        self.with_picker(|ui| {
            ui.set_rows(cards.last().map_or(0, |c| c.row + 1));
            ui.set_row_starts(ModelRc::new(VecModel::from(starts)));
            if ui.get_stop() >= cards.len() as i32 {
                ui.set_stop(0);
            }
        });
        sync_model(&chips_model, chips);
        sync_model(&groups_model, headings);
        sync_model(&cards_model, cards);
        self.set_covers(CoverGroup::Picker, covers);
    }

    /// The head, the filters and what stands there when no card does. `any`: the tab has something without a filter.
    fn sync_offer_words(
        &self,
        filter: &Filter,
        layer: Option<&Layer>,
        adds: bool,
        any: bool,
        look: &str,
    ) {
        let effects = filter.tab == Tab::Effects;
        let has_colors = layer.is_some_and(|l| l.effect.colors().is_some());
        let search = filter.search.trim();
        let (title, sub, back) = if adds {
            let sub = format!("A new layer for {look}");
            ("Add a layer", sub, "Back to Layers")
        } else {
            let name = layer.map(layer_view::title).unwrap_or_default();
            let sub = format!("For {name} in {look}");
            ("Choose an effect", sub, "Back to Customise")
        };
        let role = roles::word(roles::of(filter.role)).to_lowercase();
        let (none, hint, main) = if !any && filter.tab == Tab::Yours {
            (
                "No presets of your own yet".to_owned(),
                "Customise a layer, then save it as a preset.".to_owned(),
                "",
            )
        } else if !search.is_empty() {
            (
                format!("Nothing called \u{201c}{search}\u{201d}"),
                "Try a word like fire, water or typing.".to_owned(),
                "Clear the search",
            )
        } else if filter.tab == Tab::Yours {
            (
                format!("No {role} presets of your own"),
                format!("Customise a layer that is {role}, then save it as a preset."),
                "Show effects",
            )
        } else {
            (
                format!("No {role} presets yet"),
                "Choose an effect instead, and give it your colours.".to_owned(),
                "Show effects",
            )
        };
        let switch = match (effects, has_colors, any && !adds) {
            (true, true, _) => "In my colours",
            (false, true, true) => "Take the colours only",
            _ => "",
        };
        self.with_picker(|ui| {
            ui.set_title(title.into());
            ui.set_sub(sub.into());
            ui.set_back_tip(back.into());
            ui.set_tab(filter.tab as i32);
            let page = roles::ALL.iter().position(|r| *r == filter.role);
            let page = page.filter(|_| !filter.searches());
            ui.set_chip(page.map_or(-1, |i| i as i32));
            if ui.get_search().trim() != search {
                ui.set_search(filter.search.as_str().into());
            }
            ui.set_search_hint(
                if effects {
                    "Search effects"
                } else {
                    "Search presets"
                }
                .into(),
            );
            ui.set_switch(SharedString::from(switch));
            ui.set_switched(filter.switched);
            ui.set_none_title(none.into());
            ui.set_none_text(hint.into());
            ui.set_none_main(main.into());
        });
    }

    /// A card was chosen: a new layer, or the chosen one gets the effect. Back in Customise a toast can undo it.
    fn choose_offer(&self, i: usize) {
        let (offer, filter, adds) = {
            let s = self.state.borrow();
            let Some(offer) = s.effects.offers.get(i).cloned() else {
                return;
            };
            (offer, s.effects.filter.clone(), s.effects.adds)
        };
        let Some(before) = self.layers_before() else {
            return;
        };
        let from_preset = filter.tab != Tab::Effects;
        let done = if adds || before.selected.is_none() {
            if self.with_draft(|d| d.add_preset_layer(offer.layer.clone())) != Some(true) {
                self.toast(layers::FULL);
                return;
            }
            Some("Layer added".to_owned())
        } else if !from_preset && offer.chosen {
            // The effect it has already keeps what the user made of it.
            None
        } else {
            let colors_only = from_preset && filter.switched;
            let auto = {
                let s = self.state.borrow();
                let layer = s.draft.as_ref().and_then(Draft::selected_layer);
                layer.is_some_and(|l| named_by_choice(s.presets.local(), l))
            };
            let changed = self.with_draft(|d| {
                let layer = d.selected_layer()?.clone();
                let next = taken(&layer, &offer, from_preset, colors_only, auto);
                let changed = next != layer;
                d.edit_layer(d.selected()?, |l| *l = next);
                changed.then_some(())
            });
            changed.flatten().map(|()| {
                if colors_only {
                    format!("Colours of {}", offer.name)
                } else {
                    offer.name.clone()
                }
            })
        };
        self.go(Screen::Customise);
        if let Some(text) = done {
            self.layers_edited();
            self.toast_undo_edit(&text, move |app| app.undo_layers(&before));
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{
        BlendMode, EffectSpec, KeyId,
        preset::{Meta, Preset},
    };

    use super::*;
    use crate::presets::{Source, builtin};

    fn searching(text: &str) -> Filter {
        Filter {
            search: text.into(),
            ..Filter::default()
        }
    }

    /// The names on show, role by role.
    fn shown(filter: &Filter) -> Vec<(Role, Vec<String>)> {
        let pages = pages(filter, effect_offers(&filter.search, None, None));
        let names = |offers: Vec<Offer>| offers.into_iter().map(|o| o.name).collect();
        let pages = pages.into_iter();
        pages.map(|(role, o)| (role.unwrap(), names(o))).collect()
    }

    #[test]
    fn every_effect_is_on_the_page_of_its_role_and_on_no_other() {
        let mut seen: Vec<String> = Vec::new();
        for role in roles::ALL {
            let pages = shown(&Filter::of(role));
            assert_eq!(pages.len(), 1);
            assert_eq!(pages[0].0, role);
            for name in &pages[0].1 {
                let all = effect_list::all();
                let effect = all.iter().find(|e| e.name == name).unwrap();
                assert_eq!(effect.kind.role(), role, "{name}");
            }
            seen.extend(pages[0].1.clone());
        }
        assert_eq!(seen.len(), effect_list::all().len());
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), effect_list::all().len(), "one is there twice");
    }

    #[test]
    fn a_search_looks_on_every_page() {
        let first = effect_list::all()[0];
        for text in [first.name.to_uppercase(), format!("  {} ", first.sentence)] {
            let found = shown(&searching(&text));
            let has = |p: &(Role, Vec<String>)| p.1.iter().any(|n| n == first.name);
            assert!(found.iter().any(has), "{text}");
        }
        let of =
            |text: &str| -> Vec<Role> { shown(&searching(text)).iter().map(|p| p.0).collect() };
        assert_eq!(of("fire water"), []);
        assert!(of("water").len() > 1, "a theme goes through the roles");
        let typing = shown(&searching("typing"));
        let reactive = typing.iter().find(|p| p.0 == Role::Reactive).unwrap();
        assert_eq!(reactive.1, shown(&Filter::of(Role::Reactive))[0].1);
        assert_eq!(of("xyzzy"), []);
    }

    #[test]
    fn a_new_layer_begins_with_what_the_look_lacks() {
        use EffectKind::{Paint, Ripple, Static, Wave};
        let drift = EffectKind::Scene(led_core::Scene::Fireflies);
        for (kinds, page) in [
            (&[][..], Role::Base),
            (&[Ripple], Role::Base),
            (&[Paint, Wave], Role::Animated),
            (&[Ripple, Static], Role::Animated),
            (&[drift, Static], Role::Reactive),
            (&[Ripple, drift, Static], Role::Animated),
        ] {
            let layers: Vec<Layer> = kinds.iter().map(|&k| thumbs::demo_layer(k)).collect();
            assert_eq!(missing(&layers), page, "{kinds:?}");
        }
    }

    #[test]
    fn my_colours_are_on_every_effect_that_has_colours() {
        let mine = [Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)];
        for offer in effect_offers("", Some(&mine), None) {
            let colors = offer.layer.effect.colors();
            assert!(colors.is_none_or(|c| c == mine), "{}", offer.name);
            assert_eq!(offer.layer.validate(), Ok(()), "{}", offer.name);
        }
    }

    #[test]
    fn up_and_down_go_to_the_nearest_card_of_the_next_row() {
        // 7 and 2 cards, 5 side by side: 0-4, 5-6, then 7-8.
        let cards = places(&[7, 2], 5);
        let of = |i: usize| (cards[i].group, cards[i].row, cards[i].column);
        assert_eq!((of(0), of(6), of(7)), ((0, 0, 0), (0, 1, 1), (1, 2, 0)));
        assert_eq!((cards[4].up, cards[4].down), (4, 6), "a shorter row");
        assert_eq!((cards[6].up, cards[6].down), (1, 8), "into the next group");
        assert_eq!((cards[8].up, cards[8].down), (6, 8));
        assert!(places(&[], 5).is_empty() && places(&[0], 5).is_empty());
    }

    fn entry(name: &str, layer: &Layer) -> Entry {
        Entry {
            key: format!("yours/{name}"),
            source: Source::Yours,
            file: None,
            title: name.into(),
            item: Ok(std::sync::Arc::new(Preset::from_layer(
                layer,
                name,
                Meta::default(),
                None,
            ))),
            online: None,
            day: None,
        }
    }

    #[test]
    fn presets_of_every_kind_of_effect_are_offered() {
        let kinds: Vec<EffectKind> = effect_list::all().iter().map(|e| e.kind).collect();
        let mut masked = thumbs::demo_layer(EffectKind::Static);
        masked.mask = Some([KeyId::KeyW].into());
        let entries: Vec<Entry> = kinds
            .iter()
            .map(|&k| entry(&format!("{k:?}"), &thumbs::demo_layer(k)))
            .chain([entry("Masked", &masked)])
            .collect();
        let all = preset_offers(&searching(""), entries.iter(), None);
        assert_eq!(all.len(), kinds.len() + 1);
        assert_eq!(all.last().unwrap().layer.mask, masked.mask);
        // Only the colours: the effect of the layer stays, and painted keys have none to give.
        let layer = thumbs::demo_layer(EffectKind::Wave);
        let colours = Filter {
            tab: Tab::Presets,
            switched: true,
            ..Filter::of(Role::Base)
        };
        let only = preset_offers(&colours, entries.iter(), Some(&layer));
        assert_eq!(only.len(), kinds.len());
        let of_wave = |o: &Offer| o.layer.effect.kind() == EffectKind::Wave;
        assert!(only.iter().all(of_wave));
        assert_eq!(pages(&colours, only).len(), 1, "no roles to choose from");
    }

    #[test]
    fn the_presets_are_parted_by_role_and_searched() {
        let built = builtin();
        let drift = thumbs::demo_layer(EffectKind::Scene(led_core::Scene::Fireflies));
        let ripple = thumbs::demo_layer(EffectKind::Ripple);
        let ground = thumbs::demo_layer(EffectKind::Static);
        let mut stack = entry("Night", &ripple);
        let preset = std::sync::Arc::make_mut(stack.item.as_mut().unwrap());
        preset.layers = vec![ripple, drift, ground.clone()];
        let entries = [entry("Plain", &ground), stack];
        let offers = preset_offers(&searching(""), entries.iter(), None);
        let names = |role: Role| -> Vec<String> {
            let page = pages(&Filter::of(role), offers.clone()).pop();
            page.map_or(Vec::new(), |p| p.1.into_iter().map(|o| o.name).collect())
        };
        assert_eq!(
            names(Role::Base),
            ["Plain"],
            "a base alone is half of its preset"
        );
        assert_eq!(names(Role::Animated), ["Night"]);
        assert_eq!(names(Role::Reactive), ["Night"]);
        assert!(names(Role::Painted).is_empty());
        let count = |text: &str| preset_offers(&searching(text), built.iter(), None).len();
        assert_eq!(count("ocean wave"), 1);
        assert_eq!(count("xyzzy"), 0);
    }

    #[test]
    fn one_preset_is_the_one_in_use() {
        let mut layer = thumbs::demo_layer(EffectKind::Wave);
        let same = [entry("A", &layer), entry("B", &layer)];
        let chosen = |layer: &Layer| -> Vec<bool> {
            let offers = preset_offers(&searching(""), same.iter(), Some(layer));
            offers.iter().map(|o| o.chosen).collect()
        };
        assert_eq!(chosen(&layer), [true, false]);
        layer.name = "B".into();
        assert_eq!(chosen(&layer), [false, true]);
        layer.effect = EffectSpec::solid(Rgb::WHITE);
        assert_eq!(chosen(&layer), [false, false]);
    }

    #[test]
    fn a_choice_keeps_what_is_not_the_effect() {
        let mut layer = thumbs::demo_layer(EffectKind::Wave);
        layer.mask = Some([KeyId::KeyW].into());
        layer.blend = BlendMode::Tint;
        (layer.enabled, layer.opacity, layer.brightness) = (false, 0.4, 0.7);
        layer.name = "Candy".into();
        let mut offered = thumbs::demo_layer(EffectKind::Fade);
        offered.mask = Some([KeyId::KeyA].into());
        (offered.opacity, offered.brightness) = (0.1, 0.2);
        let offer = Offer {
            name: "Ember".into(),
            sentence: String::new(),
            chosen: false,
            layer: offered,
        };
        let next = taken(&layer, &offer, true, false, true);
        assert_eq!(next.effect, offer.layer.effect);
        assert_eq!(
            (next.mask, next.blend),
            (layer.mask.clone(), BlendMode::Tint)
        );
        assert_eq!(
            (next.enabled, next.opacity, next.brightness),
            (false, 0.4, 0.7)
        );
        assert_eq!(next.name, "Ember", "a name a choice gave goes with it");
        assert_eq!(taken(&layer, &offer, false, false, true).name, "");
        assert_eq!(taken(&layer, &offer, true, false, false).name, "Candy");
        assert_eq!(taken(&layer, &offer, true, true, true).name, "Candy");
        layer.name.clear();
        assert_eq!(taken(&layer, &offer, true, false, false).name, "Ember");
    }
}
