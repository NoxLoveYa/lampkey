//! The effect picker: every effect and every preset of one layer as a picture, and what choosing one does to the layer.

use std::rc::Rc;

use led_core::{EffectKind, Layer, Layout, Rgb};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    App,
    anim::with_layout,
    area::{Area, on},
    layer_presets::{layer_of, named_by_choice},
    layers::{self, layer_kind},
    stage::StageView,
    sync_model,
};
use crate::{
    AddOption, Choice, CoverGroup, LayerKind, MainWindow, Model, PickerCard, PickerGroup, PickerUi,
    Screen,
    draft::Draft,
    effect_list::{self, Effect, Group},
    layer_view,
    preset_list::{self, Mood},
    presets::Entry,
    stack, thumbs,
};

/// The area `picker`: `ui/picker`.
pub(crate) struct Picker;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct PickerState {
    /// The add-layer tile under the pointer or the keyboard.
    pub hovered_tile: Option<usize>,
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
#[derive(Debug, Clone, Default)]
struct Filter {
    tab: Tab,
    /// The chosen chip; 0 is "All".
    chip: usize,
    search: String,
    /// "In my colours" for the effects, "Take the colours only" for the presets.
    switched: bool,
}

impl Filter {
    /// Every word of the search is in one of `texts`.
    fn finds(&self, texts: &[&str]) -> bool {
        self.search.split_whitespace().all(|word| {
            let word = word.to_lowercase();
            texts.iter().any(|t| t.to_lowercase().contains(&word))
        })
    }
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

/// The effects, kind by kind, those that react to typing once more at the end. `colors` instead of their own.
fn effect_offers(
    filter: &Filter,
    colors: Option<&[Rgb]>,
    now: Option<EffectKind>,
) -> Vec<(&'static str, Vec<Offer>)> {
    let offer = |e: &Effect| {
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
    };
    let all = kinds();
    let chip = filter
        .chip
        .checked_sub(1)
        .and_then(|i| all.get(i))
        .map(|k| k.0);
    all.into_iter()
        .filter(|(label, _)| chip.is_none_or(|chip| chip == *label))
        .map(|(label, effects)| {
            let found = effects
                .iter()
                .filter(|e| filter.finds(&[e.name, e.sentence, label]));
            (label, found.map(offer).collect::<Vec<_>>())
        })
        .filter(|(_, offers)| !offers.is_empty())
        .collect()
}

/// The groups of the effects with their names. One without effects is not there.
fn kinds() -> Vec<(&'static str, Vec<Effect>)> {
    let typing: Vec<Effect> = effect_list::all()
        .into_iter()
        .filter(|e| e.typing)
        .collect();
    effect_list::groups()
        .into_iter()
        .map(|(group, effects)| (Group::label(group), effects))
        .chain((!typing.is_empty()).then(|| (Mood::Typing.label(), typing)))
        .collect()
}

fn effect_chips() -> Vec<&'static str> {
    std::iter::once("All")
        .chain(kinds().into_iter().map(|(label, _)| label))
        .collect()
}

/// The presets of one layer among `entries`. With "Take the colours only" they are `layer` in the colours of each.
fn preset_offers<'a>(
    filter: &Filter,
    entries: impl Iterator<Item = &'a Entry>,
    layer: Option<&Layer>,
) -> Vec<Offer> {
    let mood = filter
        .chip
        .checked_sub(1)
        .and_then(|i| Mood::ALL.get(i).copied());
    let mut offers: Vec<Offer> = entries
        .filter_map(|entry| {
            let preset = entry.preset()?;
            let of_preset = layer_of(preset)?;
            let card = preset_list::Card::of(preset);
            let found = filter
                .search
                .split_whitespace()
                .all(|word| card.found(word));
            if !found || mood.is_some_and(|mood| !mood.has(&card)) {
                return None;
            }
            let mut offered = of_preset.clone();
            offered.name = preset.name.clone();
            offered.enabled = true;
            if filter.switched {
                offered.effect = layer?.effect.clone();
                *offered.effect.colors_mut()? = of_preset.effect.colors()?.to_vec();
            }
            Some(Offer {
                name: preset.name.clone(),
                sentence: card.description.unwrap_or_default(),
                chosen: layer.is_some_and(|l| l.effect == offered.effect),
                layer: offered,
            })
        })
        .collect();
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

/// `layer` with the effect of `offer`. Keys, strength, brightness and visibility stay; the name is the one of the
/// preset, or none, unless the user gave it (`docs/LIGHTING.md` 4.2). With `colors_only` the name stays too.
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
        let model = window.global::<Model<'_>>();
        on!(app, model, on_add_layer, |a, kind| a.add_layer(kind));
        on!(app, model, on_gallery_hover, |a, i, over| a
            .gallery_hover(i, over));
        on!(app, model, on_gallery_changed, |a| a.gallery_changed());
        app.wire_picker(window);
    }

    fn opened(&self, app: &App, _: Screen) {
        app.state.borrow_mut().effects.filter = Filter::default();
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

    fn stage(&self, _: &App, _: Screen) -> StageView {
        StageView::live()
    }

    fn draft_changed(&self, app: &App, sliders: bool) {
        if sliders {
            app.sync_offers();
        }
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_offers();
    }

    fn layout_changed(&self, app: &App) {
        app.sync_add_options();
    }
}

/// `None` for a scene: the row kind does not say which, and the gallery offers none.
fn effect_kind(kind: LayerKind) -> Option<EffectKind> {
    Some(match kind {
        LayerKind::StaticColor => EffectKind::Static,
        LayerKind::Paint => EffectKind::Paint,
        LayerKind::Breathing => EffectKind::Breathing,
        LayerKind::Wave => EffectKind::Wave,
        LayerKind::Spectrum => EffectKind::Spectrum,
        LayerKind::Ripple => EffectKind::Ripple,
        LayerKind::Fade => EffectKind::Fade,
        LayerKind::Scene => return None,
    })
}

/// One line under the name of a gallery tile.
fn describe(kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::Static => "One solid color",
        EffectKind::Paint => "Paint by hand",
        EffectKind::Breathing => "Fades in and out",
        EffectKind::Wave => "Colors roll by",
        EffectKind::Spectrum => "Cycles all hues",
        EffectKind::Ripple => "Rings on presses",
        EffectKind::Fade => "Glow, then fade",
        EffectKind::Scene(scene) => scene.description(),
    }
}

/// The gallery heading a tile sits under: 0 Color, 1 Animated, 2 Reacts to typing.
fn group(kind: EffectKind) -> i32 {
    match kind {
        EffectKind::Static | EffectKind::Paint => 0,
        EffectKind::Breathing | EffectKind::Wave | EffectKind::Spectrum => 1,
        EffectKind::Ripple | EffectKind::Fade => 2,
        EffectKind::Scene(scene) => 1 + i32::from(scene.needs_input()),
    }
}

/// The add-layer gallery: every effect, in its group, with its picture on `layout`.
pub fn add_options(layout: &Layout, size: (u32, u32)) -> Vec<AddOption> {
    EffectKind::ALL
        .iter()
        .map(|&kind| {
            let colors = thumbs::still(layout, &[thumbs::demo_layer(kind)]);
            AddOption {
                kind: layer_kind(kind),
                label: kind.label().into(),
                desc: describe(kind).into(),
                group: group(kind),
                thumb: thumbs::draw(layout, &colors, size.0, size.1),
            }
        })
        .collect()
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
            a.filter_offers(|f| (f.tab, f.chip, f.switched) = (tab, 0, false));
        });
        on!(self, ui, on_pick_chip, |a, i| a
            .filter_offers(|f| f.chip = i.max(0) as usize));
        on!(self, ui, on_searched, |a| {
            let text = a.with_picker(|ui| ui.get_search().to_string());
            a.filter_offers(|f| f.search = text.unwrap_or_default());
        });
        on!(self, ui, on_toggle_switch, |a| a
            .filter_offers(|f| f.switched = !f.switched));
        on!(self, ui, on_show_all, |a| a.filter_offers(|f| {
            f.chip = 0;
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
    fn sync_offers(&self) {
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
            let (groups, any) = if filter.tab == Tab::Effects {
                let mine = layer.as_ref().filter(|_| filter.switched);
                let colors = mine.and_then(|l| l.effect.colors());
                let kind = now.map(|l| l.effect.kind());
                (effect_offers(&filter, colors, kind), true)
            } else {
                let any = of_tab().any(|e| e.preset().and_then(layer_of).is_some());
                (vec![("", preset_offers(&filter, of_tab(), now))], any)
            };
            (filter, layer, adds, groups, any)
        };
        let effects = filter.tab == Tab::Effects;
        let sizes: Vec<usize> = groups.iter().map(|g| g.1.len()).collect();
        let columns = self.with_picker(|ui| ui.get_columns()).unwrap_or(1).max(1);
        let mut cards = places(&sizes, columns as usize);
        let first_row = |g: usize| cards.iter().find(|c| c.group == g as i32).map(|c| c.row);
        let headings: Vec<PickerGroup> = groups
            .iter()
            .enumerate()
            .filter(|(_, (label, _))| !label.is_empty())
            .map(|(g, (label, _))| PickerGroup {
                name: (*label).into(),
                row: first_row(g).unwrap_or(0),
            })
            .collect();
        let offers: Vec<Offer> = groups.into_iter().flat_map(|g| g.1).collect();
        for (card, offer) in cards.iter_mut().zip(&offers) {
            card.name = offer.name.as_str().into();
            card.sentence = offer.sentence.as_str().into();
            card.chosen = offer.chosen;
        }
        let covers = offers
            .iter()
            .map(|offer| {
                if adds {
                    return layers::cover_of(&offer.layer, false);
                }
                // The layer takes the effect and keeps its own keys and brightness.
                layers::cover_of(&Layer::new(offer.layer.effect.clone()), false)
            })
            .collect();
        let chips = match (effects, any) {
            (true, _) => effect_chips(),
            (false, true) => std::iter::once("All")
                .chain(Mood::ALL.map(Mood::label))
                .collect(),
            (false, false) => Vec::new(),
        };
        let chips = chips.into_iter().map(|text| Choice {
            text: text.into(),
            ..Choice::default()
        });
        self.sync_offer_words(&filter, layer.as_ref(), adds, any, &look);
        let (groups_model, cards_model, chips_model) = {
            let mut s = self.state.borrow_mut();
            s.effects.offers = offers;
            let p = &s.effects;
            (p.groups.clone(), p.cards.clone(), p.chips.clone())
        };
        self.with_picker(|ui| {
            ui.set_rows(cards.last().map_or(0, |c| c.row + 1));
            if ui.get_stop() >= cards.len() as i32 {
                ui.set_stop(0);
            }
        });
        sync_model(&chips_model, chips.collect());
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
        let (none, hint) = if !any && filter.tab == Tab::Yours {
            (
                "No presets of your own yet".to_owned(),
                "Customise a layer, then save it as a preset.",
            )
        } else if search.is_empty() {
            ("No presets here".to_owned(), "Try another mood.")
        } else {
            (
                format!("Nothing called \u{201c}{search}\u{201d}"),
                "Try a word like fire, water or typing.",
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
            ui.set_chip(filter.chip as i32);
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
            ui.set_filtered(any);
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

    /// Rebuilds the gallery's pictures for the selected keyboard's layout (or the sample keyboard).
    pub(crate) fn sync_add_options(&self) {
        let size = self.tile_size();
        let options = {
            let s = self.state.borrow();
            with_layout(s.layout.as_ref(), |l| add_options(l, size))
        };
        self.with_model(|m| m.set_add_options(ModelRc::new(VecModel::from(options))));
        self.sync_presets_ui();
    }

    /// `Model.gallery-open` flipped: the gallery shows, or the layers do.
    pub(crate) fn gallery_changed(&self) {
        let layers = self
            .state
            .borrow()
            .draft
            .as_ref()
            .map(|d| d.profile().layers.len());
        self.with_model(|m| {
            m.set_gallery_shown(
                layers.is_some_and(|n| stack::gallery_shown(m.get_gallery_open(), n)),
            );
        });
        self.update_anim();
    }

    /// The gallery's pointer or keyboard moved to a tile (`over`) or left it.
    pub(crate) fn gallery_hover(&self, index: i32, over: bool) {
        let index = index.max(0) as usize;
        {
            let mut s = self.state.borrow_mut();
            if over {
                s.effects.hovered_tile = Some(index);
            } else if s.effects.hovered_tile == Some(index) {
                s.effects.hovered_tile = None;
            }
        }
        self.update_anim();
    }

    /// Adds a layer of `kind` where `stack::insert_index` puts it; the gallery closes and its row takes the focus.
    pub(crate) fn add_layer(&self, kind: LayerKind) {
        let Some(kind) = effect_kind(kind) else {
            return;
        };
        if self.with_draft(|d| d.add_layer(kind)).unwrap_or(false) {
            self.with_model(|m| m.set_gallery_open(false));
            self.state.borrow_mut().paint.color_index = 0;
            self.pull_picker_from_layer();
            self.edited(true);
            if let Some(at) = self.with_draft(|d| d.selected()).flatten() {
                self.focus_layer_row(at);
            }
        } else {
            self.show_error("A profile has at most 16 layers. Remove one to add another.");
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{
        EffectSpec, KeyId,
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

    fn labels(groups: &[(&'static str, Vec<Offer>)]) -> Vec<&'static str> {
        groups.iter().map(|(label, _)| *label).collect()
    }

    #[test]
    fn every_effect_is_offered_in_its_kind_and_typing_ones_once_more_at_the_end() {
        let groups = effect_offers(&Filter::default(), None, None);
        let (last, typing) = groups.last().unwrap();
        assert_eq!(*last, "Reacts to typing");
        let in_kinds: usize = groups[..groups.len() - 1].iter().map(|g| g.1.len()).sum();
        assert_eq!(in_kinds, effect_list::all().len());
        let reacting = effect_list::all().iter().filter(|e| e.typing).count();
        assert_eq!(typing.len(), reacting);
        assert_eq!(effect_chips().len(), groups.len() + 1, "and All");
        // A chip leaves its own group.
        for (chip, label) in effect_chips().into_iter().enumerate().skip(1) {
            let of_chip = Filter {
                chip,
                ..Filter::default()
            };
            assert_eq!(labels(&effect_offers(&of_chip, None, None)), [label]);
        }
    }

    #[test]
    fn search_reads_the_name_the_sentence_and_the_kind() {
        let first = effect_list::all()[0];
        for text in [first.name.to_uppercase(), format!("  {} ", first.sentence)] {
            let found = effect_offers(&searching(&text), None, None);
            let is_first = |o: &Offer| o.name == first.name;
            assert!(found.iter().any(|g| g.1.iter().any(is_first)), "{text}");
        }
        let typing = effect_offers(&searching("typing"), None, None);
        assert_eq!(labels(&typing).last(), Some(&"Reacts to typing"));
        assert!(effect_offers(&searching("xyzzy"), None, None).is_empty());
    }

    #[test]
    fn my_colours_are_on_every_effect_that_has_colours() {
        let mine = [Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)];
        for (_, offers) in effect_offers(&Filter::default(), Some(&mine), None) {
            for offer in offers {
                let colors = offer.layer.effect.colors();
                assert!(colors.is_none_or(|c| c == mine), "{}", offer.name);
                assert_eq!(offer.layer.validate(), Ok(()), "{}", offer.name);
            }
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
            item: Ok(Preset::from_layer(layer, name, Meta::default(), None)),
            online: None,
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
        let all = preset_offers(&Filter::default(), entries.iter(), None);
        assert_eq!(all.len(), kinds.len() + 1);
        assert_eq!(all.last().unwrap().layer.mask, masked.mask);
        // Only the colours: the effect of the layer stays, and painted keys have none to give.
        let layer = thumbs::demo_layer(EffectKind::Wave);
        let colours = Filter {
            switched: true,
            ..Filter::default()
        };
        let only = preset_offers(&colours, entries.iter(), Some(&layer));
        assert_eq!(only.len(), kinds.len());
        let of_wave = |o: &Offer| o.layer.effect.kind() == EffectKind::Wave;
        assert!(only.iter().all(of_wave));
    }

    #[test]
    fn moods_and_search_filter_the_presets() {
        let built = builtin();
        let count = |f: &Filter| preset_offers(f, built.iter(), None).len();
        let all = count(&Filter::default());
        for (i, mood) in Mood::ALL.into_iter().enumerate() {
            let n = count(&Filter {
                chip: i + 1,
                ..Filter::default()
            });
            assert!(n > 0 && n < all, "{mood:?}: {n} of {all}");
        }
        assert_eq!(count(&searching("ocean wave")), 1);
        assert_eq!(count(&searching("xyzzy")), 0);
    }

    #[test]
    fn one_preset_is_the_one_in_use() {
        let mut layer = thumbs::demo_layer(EffectKind::Wave);
        let same = [entry("A", &layer), entry("B", &layer)];
        let chosen = |layer: &Layer| -> Vec<bool> {
            let offers = preset_offers(&Filter::default(), same.iter(), Some(layer));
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
        assert_eq!(next.mask, layer.mask);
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
