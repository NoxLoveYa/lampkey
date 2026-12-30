//! One preset as a large card: its words, its button and its picture.

use std::{collections::HashMap, rc::Rc};

use led_core::{
    EffectKind, EffectSpec, Layer, Layout, Rgb,
    preset::{LayoutRef, Meta, Preset},
    preset_index::IndexEntry,
};

use super::{
    super::{
        State,
        covers::{Art, CoverSpec},
        layers::ground,
    },
    on_keyboard,
};
use crate::{
    Icons, LedIcons, PresetCard,
    draw::{Crop, Framing},
    effect_list, layer_view,
    look::OnKeyboard,
    online::{Failure, entries},
    preset_list::{self, Card, CardLine, card_line},
    presets::{self, Entry, Fetch, Source},
    reference_layout, roles,
};

/// The name of a preset for [`crate::app::App::use_preset`]: a built-in one by its bare id, as the strip of Lighting
/// has it.
pub(crate) fn use_key(entry_key: &str) -> &str {
    entry_key.strip_prefix("builtin/").unwrap_or(entry_key)
}

/// What a card must know of the looks.
pub(super) struct Looks {
    /// The layers of each saved look in My looks.
    saved: Vec<Vec<Layer>>,
    /// The key and name of the preset on the keyboard.
    preset: Option<(String, String)>,
    /// The name and layers of the look on the keyboard, unless it was changed since it was saved.
    look: Option<(String, Vec<Layer>)>,
    /// The layers on the keyboard, whatever they came from, with every change.
    shown: Vec<Layer>,
}

impl Looks {
    pub(super) fn of(s: &State) -> Self {
        let edited = s
            .draft
            .as_ref()
            .map_or_else(|| s.session.edited(), crate::draft::Draft::is_dirty);
        let (preset, look) = match s.session.on_keyboard() {
            OnKeyboard::Preset { key, name, .. } => (Some((key.to_owned(), name.to_owned())), None),
            OnKeyboard::Look(id) if !edited => {
                let look = s.session.look(id);
                (None, look.map(|p| (p.name.clone(), p.layers.clone())))
            }
            _ => (None, None),
        };
        let saved = s.session.looks();
        let saved = saved.iter().filter_map(|l| s.session.saved(&l.id));
        Self {
            saved: saved.map(|p| p.layers.clone()).collect(),
            preset,
            look,
            shown: layers_in_use(s).to_vec(),
        }
    }

    /// A look in My looks lights as this preset does on this keyboard. An online preset without its file has no
    /// layers to compare yet.
    pub(super) fn has(&self, entry: &Entry, placed: &[Layer]) -> bool {
        entry.preset().is_some() && self.saved.iter().any(|layers| layers == placed)
    }

    /// It is on the keyboard as a preset, not kept in My looks. The name too: another preset can take a file name
    /// over.
    pub(super) fn uses(&self, entry: &Entry) -> bool {
        self.preset
            .as_ref()
            .is_some_and(|(key, name)| key == use_key(&entry.key) && *name == entry.title)
    }

    /// It is on the keyboard: used as a preset, or kept in My looks and not changed since. One without a base lies on
    /// the look there.
    pub(super) fn wears(&self, entry: &Entry, placed: &[Layer]) -> bool {
        self.uses(entry)
            || self
                .look
                .as_ref()
                .is_some_and(|(name, layers)| *name == entry.title && layers == placed)
            || (roles::lies_over(placed) && placed.iter().all(|l| self.shown.contains(l)))
    }
}

/// The layers of the look on the keyboard, with its unsaved changes.
fn layers_in_use(s: &State) -> &[Layer] {
    let draft = s.draft.as_ref().map(crate::draft::Draft::profile);
    draft
        .or_else(|| s.session.shown())
        .map_or(&[], |p| &p.layers)
}

/// What the page reads of an entry; `None` for a file that cannot be read.
pub(super) fn facts(entry: &Entry) -> Option<Card> {
    let Some(remote) = entry.online.as_ref().filter(|_| entry.item.is_err()) else {
        return entry.preset().map(Card::of);
    };
    let mut card = Card::of_index(&remote.index);
    if let Fetch::Failed(Failure::Newer(app)) = &remote.fetch {
        let app = app.as_deref().unwrap_or_default();
        card.needs = Some(app.trim_start_matches("led-setter-").to_owned());
    }
    Some(card)
}

/// "Needs Lampkey 0.4 or newer".
pub(super) fn needs_text(version: &str) -> String {
    if version.is_empty() {
        "Needs a newer Lampkey".to_owned()
    } else {
        format!("Needs Lampkey {version} or newer")
    }
}

/// So many painted keys have no place on the keyboard.
pub(super) fn misfit_text(n: usize) -> String {
    match n {
        1 => "1 key doesn't fit".to_owned(),
        n => format!("{n} keys don't fit"),
    }
}

pub(super) fn getting_text(percent: u8) -> String {
    format!("Getting it, {percent}%")
}

/// "60HE+": the model without its maker, as a person says it.
pub(crate) fn board_name(layout: &Layout) -> &str {
    let model = layout.model.as_str();
    model.strip_prefix("Wooting ").unwrap_or(model)
}

/// What is worked out once per preset and keyboard.
#[derive(Clone)]
pub(super) struct Placed {
    /// Its layers on this keyboard; of an online preset without its file, the colours the list has.
    pub layers: Rc<Vec<Layer>>,
    /// The painted keys this keyboard has no place for.
    pub homeless: usize,
    pub cover: CoverSpec,
}

/// The [`Placed`] of every preset seen so far, so that a letter typed in the search does not place each one again.
#[derive(Default)]
pub(crate) struct Shelf {
    /// The id of the layout they were placed on.
    layout: Option<String>,
    placed: HashMap<String, Placed>,
    /// The layouts online pictures are on, by id: each is read once.
    boards: HashMap<String, Option<Rc<Layout>>>,
}

impl Shelf {
    pub(super) fn for_layout(&mut self, layout: Option<&Layout>) {
        let id = layout.map(|l| l.id.clone());
        if self.layout != id {
            self.layout = id;
            self.placed.clear();
        }
    }

    /// Files of `source` ("yours/") were read again: they may have other content under the same name.
    pub(super) fn forget(&mut self, source: &str) {
        self.placed.retain(|key, _| !key.starts_with(source));
    }

    pub(super) fn of(&mut self, entry: &Entry, layout: Option<&Layout>) -> Placed {
        // A file that arrived or a list that was replaced is another picture under the same key.
        let key = match &entry.online {
            Some(r) => format!("{}#{}#{}", entry.key, r.index.sha256, entry.item.is_ok()),
            None => entry.key.clone(),
        };
        if let Some(placed) = self.placed.get(&key) {
            return placed.clone();
        }
        let placed = match (&entry.item, &entry.online) {
            (Ok(preset), _) => {
                let layers = on_keyboard(preset, layout).layers;
                Placed {
                    cover: CoverSpec {
                        layout: None,
                        framing: framing(&layers),
                        art: Art::Layers(on_card(&layers)),
                    },
                    layers: Rc::new(layers),
                    homeless: layout.map_or(0, |l| presets::to_map(preset, l)),
                }
            }
            (Err(_), Some(remote)) => {
                let made = entries::keyed(&remote.index);
                let layers = self.frame(&remote.index, layout);
                Placed {
                    cover: CoverSpec {
                        layout: None,
                        art: Art::Layers(layers.clone()),
                        framing: Framing::Full,
                    },
                    layers: Rc::new(layers),
                    homeless: layout.map_or(0, |l| presets::to_map(&made, l)),
                }
            }
            (Err(_), None) => Placed {
                layers: Rc::default(),
                homeless: 0,
                cover: CoverSpec {
                    layout: None,
                    art: Art::Layers(Vec::new()),
                    framing: Framing::Full,
                },
            },
        };
        self.placed.insert(key, placed.clone());
        placed
    }

    /// The picture in the online list as a layer, placed on `layout` as the preset itself will be: the card keeps its
    /// shape when the file comes. No layer when this build lacks the layout of the picture or it does not fit it.
    fn frame(&mut self, index: &IndexEntry, layout: Option<&Layout>) -> Vec<Layer> {
        let colors = index.frame_colors();
        let id = index.layout.as_deref();
        let id = id.unwrap_or(reference_layout::REFERENCE).to_owned();
        let board = self.boards.entry(id.clone());
        let board = board.or_insert_with_key(|id| reference_layout::load(id).map(Rc::new));
        let Some(board) = board.as_ref().filter(|b| b.keys.len() == colors.len()) else {
            return Vec::new();
        };
        let keys = board.keys.iter().map(|k| k.id).zip(colors);
        let picture = Layer::new(EffectSpec::Paint {
            keys: keys.filter(|(_, c)| *c != Rgb::BLACK).collect(),
        });
        let made_on = LayoutRef { id, name: None };
        let preset = Preset::from_layer(&picture, &index.name, Meta::default(), Some(made_on));
        on_keyboard(&preset, layout).layers
    }
}

/// What a card shows of `layers`: those without a base lie on a dim one, so that they do not pass for a dark look.
/// What answers to typing has the speed of the effect cards: at its own the answer is over long before the loop.
fn on_card(layers: &[Layer]) -> Vec<Layer> {
    let ground = roles::lies_over(layers).then(ground);
    let mut shown: Vec<Layer> = layers.iter().cloned().chain(ground).collect();
    for layer in shown.iter_mut().filter(|l| l.needs_input()) {
        if let Some(speed) = effect_list::card(&layer.effect).speed {
            layer_view::set_speed(&mut layer.effect, speed);
        }
    }
    shown
}

/// How close a card comes. Where every key does the same, a few large keys say more than a small keyboard; where the
/// keys differ, the picture is the whole of them.
fn framing(layers: &[Layer]) -> Framing {
    match layers {
        [layer] if layer.mask.is_none() => match layer.effect.kind() {
            EffectKind::Static => Framing::CloseUp(Crop::TopLeft),
            EffectKind::Breathing => Framing::CloseUp(Crop::Letters),
            EffectKind::Spectrum => Framing::CloseUp(Crop::BottomRight),
            EffectKind::Fade => Framing::CloseUp(Crop::Letters),
            _ => Framing::Full,
        },
        _ => Framing::Full,
    }
}

/// The icon of a line, from `Icons` and `LedIcons`.
pub(super) enum Mark {
    None,
    Clock,
    Check,
    Keyboard,
    Alert,
    Download,
}

impl Mark {
    pub(super) fn glyph(&self, icons: &Icons<'_>, own: &LedIcons<'_>) -> slint::SharedString {
        match self {
            Mark::None => slint::SharedString::new(),
            Mark::Clock => icons.get_clock(),
            Mark::Check => icons.get_check(),
            Mark::Keyboard => own.get_kbd(),
            Mark::Alert => icons.get_alert(),
            Mark::Download => icons.get_download(),
        }
    }
}

/// The card of `entry`, without the glyph of its line. `board` is the keyboard it was placed on, as [`board_name`] has it.
pub(super) fn card(
    entry: &Entry,
    facts: Option<&Card>,
    placed: &Placed,
    looks: &Looks,
    offline: bool,
    board: &str,
) -> (PresetCard, Mark) {
    let mut card = PresetCard {
        name: entry.title.as_str().into(),
        own: entry.source == Source::Yours,
        action_enabled: true,
        ..PresetCard::default()
    };
    let Some(facts) = facts else {
        let newer = entry.item.as_ref().is_err_and(|why| why.newer);
        card.line = if newer {
            needs_text("").into()
        } else {
            "This file can't be read".into()
        };
        let mark = if newer { Mark::Clock } else { Mark::Alert };
        return (card, mark);
    };
    card.made = roles::row(&facts.parts);
    card.made_text = roles::words(&facts.parts).into();
    card.on_keyboard = looks.wears(entry, &placed.layers);
    card.action = if card.on_keyboard { "Customise" } else { "Use" }.into();
    if looks.has(entry, &placed.layers) {
        card.badge = "In My looks".into();
    }
    let line = card_line(facts, card.on_keyboard, placed.homeless);
    let (text, mark) = match line {
        CardLine::Needs(version) => {
            card.action_enabled = false;
            card.action_tip = "Update Lampkey to use it".into();
            (needs_text(&version), Mark::Clock)
        }
        CardLine::OnKeyboard => ("On your keyboard".to_owned(), Mark::Check),
        CardLine::KeysDontFit(n) => (format!("{} your {board}", misfit_text(n)), Mark::Keyboard),
        CardLine::Text(_) if facts.over => ("No base. It lies on your look".to_owned(), Mark::None),
        CardLine::Text(text) => (text, Mark::None),
    };
    card.line = text.into();
    // How its file stands comes before what is known about it, except that it can never be used.
    let fetch = entry.online.as_ref().map(|r| &r.fetch);
    if facts.needs.is_some() || card.on_keyboard {
        return (card, mark);
    }
    match fetch {
        Some(Fetch::Downloading(percent)) => {
            card.line = getting_text(*percent).into();
            card.action_enabled = false;
            (card, Mark::Download)
        }
        Some(Fetch::Failed(failure)) if *failure != Failure::Offline => {
            card.line = failure.text().into();
            (card, Mark::Alert)
        }
        Some(Fetch::Idle | Fetch::Failed(_)) if offline => {
            card.action_enabled = false;
            card.action_tip = "Not on this computer yet. It needs a connection".into();
            (card, mark)
        }
        _ => (card, mark),
    }
}

/// Whether the chip, the search and the filter leave it in the list. A file that cannot be read shows unless they
/// ask for something it cannot say, so that it can be seen and deleted.
pub(super) fn listed(
    entry: &Entry,
    facts: Option<&Card>,
    homeless: usize,
    filter: &super::list::Filter,
) -> bool {
    let Some(facts) = facts else {
        let needle = filter.search.trim().to_lowercase();
        return filter.motion.is_none()
            && filter.mood.is_none()
            && !filter.fits
            && entry.title.to_lowercase().contains(&needle);
    };
    filter.motion.is_none_or(|m| m.has(facts))
        && filter.mood.is_none_or(|m: preset_list::Mood| m.has(facts))
        && (!filter.fits || homeless == 0)
        && facts.found(&filter.search)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::KeyId;

    use super::*;
    use crate::{
        app::presets::list::{Filter, Motion},
        preset_list::Mood,
        sample, thumbs,
    };

    fn entry(layer: &Layer, layout: Option<&str>) -> Entry {
        let layout = layout.map(|id| LayoutRef {
            id: id.into(),
            name: None,
        });
        let meta = Meta {
            author: Some("Kiko".into()),
            tags: vec!["calm".into()],
            ..Meta::default()
        };
        let preset = Preset::from_layer(layer, "Night drive", meta, layout);
        Entry {
            key: "yours/night-drive.json".into(),
            source: Source::Yours,
            file: None,
            title: preset.name.clone(),
            item: Ok(preset),
            online: None,
        }
    }

    fn looks() -> Looks {
        Looks {
            saved: Vec::new(),
            preset: None,
            look: None,
            shown: Vec::new(),
        }
    }

    fn painted(keys: &[KeyId]) -> Entry {
        let keys = keys.iter().map(|&k| (k, Rgb::WHITE)).collect();
        entry(
            &Layer::new(EffectSpec::Paint { keys }),
            Some("wooting/two-he-iso"),
        )
    }

    #[test]
    fn motion_mood_search_and_fit_narrow_the_list_together() {
        let layout = sample::ansi_60(false);
        let mut shelf = Shelf::default();
        shelf.for_layout(Some(&layout));
        let far = painted(&[KeyId::F1, KeyId::Numpad1]);
        let facts = facts(&far).unwrap();
        let homeless = shelf.of(&far, Some(&layout)).homeless;
        assert_eq!(homeless, 2);
        let shows = |change: &dyn Fn(&mut Filter)| {
            let mut filter = Filter::default();
            change(&mut filter);
            listed(&far, Some(&facts), homeless, &filter)
        };
        assert!(shows(&|_| {}));
        assert!(shows(&|f| f.search = " kik".into()), "author");
        assert!(shows(&|f| f.search = "painted".into()), "effect");
        assert!(!shows(&|f| f.search = "neon".into()));
        assert!(shows(&|f| f.mood = Some(Mood::Calm)));
        assert!(!shows(&|f| f.mood = Some(Mood::Warm)));
        assert!(!shows(&|f| {
            f.mood = Some(Mood::Calm);
            f.search = "neon".into();
        }));
        assert!(shows(&|f| f.motion = Some(Motion::Still)));
        assert!(!shows(&|f| f.motion = Some(Motion::Moves)));
        assert!(!shows(&|f| f.motion = Some(Motion::Typing)));
        assert!(!shows(&|f| f.fits = true));
        // Without a keyboard there is nothing to fit.
        shelf.for_layout(None);
        assert_eq!(shelf.of(&far, None).homeless, 0);
    }

    #[test]
    fn a_split_space_bar_is_no_missing_key() {
        let split = reference_layout::load("wooting/60he-v2-ansi-split").unwrap();
        let space = painted(&[KeyId::Space]);
        assert_eq!(Shelf::default().of(&space, Some(&split)).homeless, 0);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_listed_and_can_only_be_deleted() {
        let broken = Entry {
            title: "junk.json".into(),
            item: Err(presets::Unreadable {
                why: "not a valid preset".into(),
                newer: false,
            }),
            ..painted(&[])
        };
        let placed = Shelf::default().of(&broken, None);
        assert!(facts(&broken).is_none());
        assert!(listed(&broken, None, 0, &Filter::default()));
        let calm = Filter {
            mood: Some(Mood::Calm),
            ..Filter::default()
        };
        assert!(!listed(&broken, None, 0, &calm));
        let (card, _) = card(&broken, None, &placed, &looks(), false, "60HE");
        assert_eq!(card.line, "This file can't be read");
        assert!(card.own && card.action.is_empty());
    }

    #[test]
    fn it_is_on_the_keyboard_as_a_preset_or_as_the_look_it_was_kept_as() {
        let mine = entry(&Layer::new(EffectSpec::solid(Rgb::WHITE)), None);
        let layers = mine.preset().unwrap().layers.clone();
        let mut looks = looks();
        assert!(!looks.wears(&mine, &layers));
        looks.preset = Some(("yours/night-drive.json".into(), "Night drive".into()));
        assert!(looks.wears(&mine, &layers));
        // Another preset under that file name.
        looks.preset = Some(("yours/night-drive.json".into(), "Candy".into()));
        assert!(!looks.uses(&mine));
        looks.preset = None;
        looks.look = Some(("Night drive".into(), layers.clone()));
        assert!(looks.wears(&mine, &layers));
        looks.look = Some(("Night drive".into(), Vec::new()));
        assert!(!looks.wears(&mine, &layers), "a look of the same name");
        assert_eq!(use_key("builtin/effect/candy"), "effect/candy");
    }

    #[test]
    fn one_without_a_base_says_so_and_is_on_the_keyboard_when_the_look_has_its_layers() {
        let ripple = Layer::new(EffectSpec::default_for(EffectKind::Ripple));
        let mine = entry(&ripple, None);
        let placed = Shelf::default().of(&mine, None);
        let facts = facts(&mine).unwrap();
        let mut looks = looks();
        let shown = |looks: &Looks| card(&mine, Some(&facts), &placed, looks, false, "60HE").0;
        let at_rest = shown(&looks);
        assert_eq!(at_rest.made_text, "Reactive");
        assert_eq!(at_rest.line, "No base. It lies on your look");
        assert_eq!(at_rest.action, "Use");
        assert!(matches!(&placed.cover.art, Art::Layers(l) if l.len() == 2));
        looks.shown = vec![ripple, Layer::new(EffectSpec::solid(Rgb::WHITE))];
        assert!(shown(&looks).on_keyboard);
        // One with a base is a look of its own, whatever the look in use has in it.
        let white = entry(&looks.shown[1], None);
        assert!(!looks.wears(&white, &looks.shown[1..]));
    }

    #[test]
    fn only_where_every_key_does_the_same_a_card_comes_close() {
        let of = |kind| framing(&[Layer::new(EffectSpec::default_for(kind))]);
        assert_ne!(of(EffectKind::Static), Framing::Full);
        assert_ne!(of(EffectKind::Fade), Framing::Full);
        assert_eq!(of(EffectKind::Wave), Framing::Full);
        assert_eq!(of(EffectKind::Paint), Framing::Full);
        let mut masked = Layer::new(EffectSpec::solid(Rgb::WHITE));
        masked.mask = Some([KeyId::KeyW].into());
        assert_eq!(framing(&[masked]), Framing::Full);
    }

    #[test]
    fn a_reactive_layer_shows_on_its_card_all_the_time() {
        let layout = sample::ansi_60(false);
        let mut hidden = Vec::new();
        for id in [
            "ember-ripple",
            "ice-ripple",
            "toxic-ripple",
            "plasma-ripple",
            "afterglow",
            "neon-trail",
            "embers",
            "frost",
        ] {
            let preset = preset_list::built_in(&format!("profile/{id}")).unwrap();
            let all = on_card(&preset.layers);
            let mut rest = all.clone();
            rest.retain(|l| !l.needs_input());
            assert!(rest.len() < all.len(), "{id} has a reactive layer");
            let [mut all, mut rest] = [all, rest].map(|l| thumbs::Player::new(&layout, &l));
            for ms in (1100..7000).step_by(50) {
                let t = Duration::from_millis(ms);
                let answers = (all.colors_at(t).iter().zip(rest.colors_at(t)))
                    .filter(|(a, b)| {
                        let apart = [a.r.abs_diff(b.r), a.g.abs_diff(b.g), a.b.abs_diff(b.b)];
                        apart.into_iter().max() > Some(30)
                    })
                    .count();
                if answers < 2 {
                    hidden.push(format!("{id} at {ms} ms: {answers} keys"));
                }
            }
        }
        assert!(hidden.is_empty(), "{hidden:#?}");
    }
}
