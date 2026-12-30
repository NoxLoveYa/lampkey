//! One preset as a card of the wall: its words, its button and its picture.

use std::{collections::HashMap, rc::Rc};

use led_core::{
    EffectSpec, KeyId, Layer, Layout, Rgb,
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
    wall::{About, Stamp},
};
use crate::{
    Icons, LedIcons, PresetCard,
    draw::Framing,
    effect_list, layer_view,
    look::OnKeyboard,
    online::{Failure, entries},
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

/// "Needs Lampkey 1.4".
pub(super) fn needs_text(version: &str) -> String {
    if version.is_empty() {
        "Needs a newer Lampkey".to_owned()
    } else {
        format!("Needs Lampkey {version}")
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
    pub cover: CoverSpec,
}

/// So many presets are kept placed: a few screens of cards. A wall of 2000 is not held in memory.
const KEPT: usize = 120;

/// The [`Placed`] of the presets seen last, and which painted keys of each have no place on the keyboard.
#[derive(Default)]
pub(crate) struct Shelf {
    /// The id of the layout they were placed on.
    layout: Option<String>,
    placed: HashMap<String, (Stamp, Placed)>,
    lacking: HashMap<String, (Stamp, Rc<[KeyId]>)>,
    /// The layouts presets were made on, by id: each is read once.
    boards: HashMap<String, Option<Rc<Layout>>>,
}

impl Shelf {
    pub(super) fn for_layout(&mut self, layout: Option<&Layout>) {
        let id = layout.map(|l| l.id.clone());
        if self.layout != id {
            self.layout = id;
            self.placed.clear();
            self.lacking.clear();
        }
    }

    /// Files of `source` ("yours/") were read again: they may have other content under the same name.
    pub(super) fn forget(&mut self, source: &str) {
        self.placed.retain(|key, _| !key.starts_with(source));
        self.lacking.retain(|key, _| !key.starts_with(source));
    }

    /// Which keys of `entry` have no place is worked out already.
    pub(super) fn knows(&self, entry: &Entry) -> bool {
        let known = self.lacking.get(&entry.key);
        known.is_some_and(|(stamp, _)| stamp.holds(entry))
    }

    /// How many painted keys this keyboard has no place for.
    pub(super) fn homeless(&mut self, entry: &Entry, layout: Option<&Layout>) -> usize {
        self.lacks(entry, layout).len()
    }

    /// The painted keys this keyboard has no place for.
    pub(super) fn lacks(&mut self, entry: &Entry, layout: Option<&Layout>) -> Rc<[KeyId]> {
        if let Some((stamp, keys)) = self.lacking.get(&entry.key)
            && stamp.holds(entry)
        {
            return keys.clone();
        }
        let listed;
        let preset = match (entry.preset(), &entry.online) {
            (Some(preset), _) => Some(preset),
            (None, Some(remote)) => {
                listed = entries::keyed(&remote.index);
                Some(&listed)
            }
            (None, None) => None,
        };
        let keys = match (preset, layout) {
            (Some(preset), Some(target)) => presets::unplaced(preset, target, || {
                let id = preset.layout.as_ref().map(|l| l.id.clone());
                match id.filter(|id| *id != target.id).map(|id| self.board(&id)) {
                    Some(Some(board)) => Layout::clone(&board),
                    _ => presets::source_layout(preset, target),
                }
            }),
            _ => Vec::new(),
        };
        let keys: Rc<[KeyId]> = keys.into();
        let kept = (Stamp::of(entry), keys.clone());
        self.lacking.insert(entry.key.clone(), kept);
        keys
    }

    /// The layout `id` as data, when this build has it.
    pub(super) fn board(&mut self, id: &str) -> Option<Rc<Layout>> {
        if let Some(board) = self.boards.get(id) {
            return board.clone();
        }
        let board = reference_layout::load(id).map(Rc::new);
        self.boards.insert(id.to_owned(), board.clone());
        board
    }

    pub(super) fn of(&mut self, entry: &Entry, layout: Option<&Layout>) -> Placed {
        if let Some((stamp, placed)) = self.placed.get(&entry.key)
            && stamp.holds(entry)
        {
            return placed.clone();
        }
        let (layers, shown) = match (&entry.item, &entry.online) {
            (Ok(preset), _) => {
                let layers = on_keyboard(preset, layout).layers;
                let shown = on_card(&layers);
                (layers, shown)
            }
            (Err(_), Some(remote)) => {
                let layers = self.frame(&remote.index, layout);
                (layers.clone(), layers)
            }
            (Err(_), None) => Default::default(),
        };
        let placed = Placed {
            layers: Rc::new(layers),
            cover: CoverSpec {
                layout: None,
                art: Art::Layers(shown),
                framing: Framing::Full,
            },
        };
        if self.placed.len() >= KEPT {
            self.placed.clear();
        }
        let kept = (Stamp::of(entry), placed.clone());
        self.placed.insert(entry.key.clone(), kept);
        placed
    }

    /// The picture in the online list as a layer, placed on `layout` as the preset itself will be: the card keeps its
    /// shape when the file comes. No layer when this build lacks the layout of the picture or it does not fit it.
    fn frame(&mut self, index: &IndexEntry, layout: Option<&Layout>) -> Vec<Layer> {
        let colors = index.frame_colors();
        let id = index.layout.as_deref();
        let id = id.unwrap_or(reference_layout::REFERENCE).to_owned();
        let board = self.board(&id);
        let Some(board) = board.filter(|b| b.keys.len() == colors.len()) else {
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

/// The icon of a line, from `Icons` and `LedIcons`.
pub(super) enum Mark {
    None,
    Clock,
    Check,
    Keyboard,
    Alert,
    Download,
    Bookmark,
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
            Mark::Bookmark => icons.get_bookmark(),
        }
    }
}

/// A shared preset is called new for so many days.
const NEW_DAYS: i64 = 14;

/// What a card must know besides its preset.
pub(super) struct Around<'a> {
    pub looks: &'a Looks,
    /// What is not downloaded cannot be had now.
    pub offline: bool,
    /// Days since 1970.
    pub today: Option<i64>,
}

/// The card of `entry`, without its place, and the icon of its line.
pub(super) fn card(
    entry: &Entry,
    about: &About,
    placed: &Placed,
    homeless: usize,
    around: &Around<'_>,
) -> (PresetCard, Mark) {
    let mut card = PresetCard {
        name: entry.title.as_str().into(),
        action: "Use".into(),
        ..PresetCard::default()
    };
    let mut says = |line: String, mark: Mark| {
        card.line = line.into();
        mark
    };
    let Some(facts) = &about.card else {
        let newer = entry.item.as_ref().is_err_and(|why| why.newer);
        let mark = if newer {
            says(needs_text(""), Mark::Clock)
        } else {
            says("This file can't be read".to_owned(), Mark::Alert)
        };
        card.action = if newer { "Update" } else { "" }.into();
        card.action_enabled = newer;
        return (card, mark);
    };
    // The first that is so: whether it can ever be used, where it is, how its file stands, what it is.
    if let Some(version) = &facts.needs {
        let mark = says(needs_text(version), Mark::Clock);
        card.action = "Update".into();
        card.action_enabled = true;
        return (card, mark);
    }
    if around.looks.wears(entry, &placed.layers) {
        let mark = says("On your keyboard".to_owned(), Mark::Check);
        card.on_keyboard = true;
        card.action = "Customise".into();
        card.action_enabled = true;
        return (card, mark);
    }
    match entry.online.as_ref().map(|r| &r.fetch) {
        Some(Fetch::Downloading(percent)) => {
            let mark = says(getting_text(*percent), Mark::Download);
            return (card, mark);
        }
        Some(Fetch::Failed(Failure::Damaged)) => {
            let mark = says("Damaged. Try again later".to_owned(), Mark::Alert);
            card.action_tip = "Open it to try again".into();
            return (card, mark);
        }
        Some(Fetch::Idle | Fetch::Failed(_)) if around.offline => {
            let mark = says("Needs a connection".to_owned(), Mark::Download);
            card.action_tip = "It is not on this computer yet".into();
            return (card, mark);
        }
        _ => {}
    }
    let mark = if homeless > 0 {
        says(misfit_text(homeless), Mark::Keyboard)
    } else if around.looks.has(entry, &placed.layers) {
        says("In My looks".to_owned(), Mark::Bookmark)
    } else {
        let line = match (&facts.author, entry.source) {
            (Some(by), _) => format!("by {by}"),
            (None, Source::Yours) => "Yours".to_owned(),
            (None, _) => "Shared".to_owned(),
        };
        let mark = says(line, Mark::None);
        let age = around.today.zip(entry.day).map(|(today, day)| today - day);
        let shared = entry.source == Source::Online;
        card.is_new = shared && age.is_some_and(|age| (0..NEW_DAYS).contains(&age));
        mark
    };
    card.action_enabled = true;
    (card, mark)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::EffectKind;

    use super::*;
    use std::sync::Arc;

    use crate::{app::presets::wall::Abouts, preset_list, sample, thumbs};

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
            item: Ok(Arc::new(preset)),
            online: None,
            day: None,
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

    /// `entry` as its card, on a 60 % keyboard.
    fn shown(entry: &Entry, looks: &Looks, offline: bool) -> PresetCard {
        let layout = sample::ansi_60(false);
        let mut shelf = Shelf::default();
        shelf.for_layout(Some(&layout));
        let placed = shelf.of(entry, Some(&layout));
        let homeless = shelf.homeless(entry, Some(&layout));
        let around = Around {
            looks,
            offline,
            today: Some(100),
        };
        let about = Abouts::default().of(entry);
        card(entry, &about, &placed, homeless, &around).0
    }

    fn shared(fetch: Fetch, day: i64) -> Entry {
        let mine = entry(&Layer::new(EffectSpec::solid(Rgb::WHITE)), None);
        let file = mine.preset().unwrap().to_json().unwrap();
        let id = "effect/night-drive".parse().unwrap();
        let index = IndexEntry::new(id, mine.preset().unwrap(), file.as_bytes(), &[Rgb::WHITE]);
        Entry {
            key: "online/effect/night-drive".into(),
            source: Source::Online,
            item: Err(presets::Unreadable {
                why: String::new(),
                newer: false,
            }),
            online: Some(presets::Remote {
                index: Arc::new(index.unwrap()),
                fetch,
            }),
            day: Some(day),
            ..mine
        }
    }

    #[test]
    fn the_line_of_a_shared_preset_says_who_made_it_or_what_is_in_the_way() {
        let said = |fetch, offline| {
            let card = shown(&shared(fetch, 95), &looks(), offline);
            let line = card.line.to_string();
            (line, card.action_enabled)
        };
        let line = |line: &str, enabled| (line.to_owned(), enabled);
        assert_eq!(said(Fetch::Idle, false), line("by Kiko", true));
        assert_eq!(said(Fetch::Cached, true), line("by Kiko", true));
        assert_eq!(said(Fetch::Idle, true), line("Needs a connection", false));
        assert_eq!(
            said(Fetch::Downloading(60), false),
            line("Getting it, 60%", false)
        );
        let damaged = Fetch::Failed(Failure::Damaged);
        assert_eq!(
            said(damaged, false),
            line("Damaged. Try again later", false)
        );
        let newer = Fetch::Failed(Failure::Newer(Some("led-setter-99.4.0".into())));
        assert_eq!(said(newer, true), line("Needs Lampkey 99.4", true));
    }

    #[test]
    fn a_shared_preset_is_new_for_two_weeks() {
        let is_new = |day| shown(&shared(Fetch::Idle, day), &looks(), false).is_new;
        assert!(is_new(100) && is_new(87));
        assert!(!is_new(86) && !is_new(103), "a wrong clock");
    }

    #[test]
    fn keys_that_do_not_fit_are_told() {
        let far = painted(&[KeyId::F1, KeyId::Numpad1]);
        assert_eq!(shown(&far, &looks(), false).line, "2 keys don't fit");
        // Without a keyboard there is nothing to fit.
        assert_eq!(Shelf::default().homeless(&far, None), 0);
    }

    #[test]
    fn a_long_wall_is_not_held_in_memory() {
        let mut shelf = Shelf::default();
        for n in 0..1000 {
            let entry = Entry {
                key: format!("yours/{n}.json"),
                ..painted(&[KeyId::KeyA])
            };
            shelf.of(&entry, None);
            assert!(shelf.placed.len() <= KEPT);
        }
    }

    #[test]
    fn a_split_space_bar_is_no_missing_key() {
        let split = reference_layout::load("wooting/60he-v2-ansi-split").unwrap();
        let space = painted(&[KeyId::Space]);
        assert_eq!(Shelf::default().homeless(&space, Some(&split)), 0);
    }

    #[test]
    fn a_file_that_cannot_be_read_says_so_and_has_no_button() {
        let broken = Entry {
            title: "junk.json".into(),
            item: Err(presets::Unreadable {
                why: "not a valid preset".into(),
                newer: false,
            }),
            ..painted(&[])
        };
        let card = shown(&broken, &looks(), false);
        assert_eq!(card.line, "This file can't be read");
        assert!(card.action.is_empty());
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
    fn one_without_a_base_is_on_the_keyboard_when_the_look_has_its_layers() {
        let ripple = Layer::new(EffectSpec::default_for(EffectKind::Ripple));
        let mine = entry(&ripple, None);
        let mut looks = looks();
        assert_eq!(shown(&mine, &looks, false).action, "Use");
        let placed = Shelf::default().of(&mine, None);
        assert!(matches!(&placed.cover.art, Art::Layers(l) if l.len() == 2));
        looks.shown = vec![ripple, Layer::new(EffectSpec::solid(Rgb::WHITE))];
        assert!(shown(&mine, &looks, false).on_keyboard);
        // One with a base is a look of its own, whatever the look in use has in it.
        let white = entry(&looks.shown[1], None);
        assert!(!looks.wears(&white, &looks.shown[1..]));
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
