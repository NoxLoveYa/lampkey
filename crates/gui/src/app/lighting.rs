//! Lighting (`docs/DESIGN.md` 5.1): the look on the keyboard, its state, and the strip of looks and presets.

use std::rc::Rc;

use led_core::{Layer, preset::Preset};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    App, CoverGroup,
    area::{Area, on},
    covers::{Art, CoverSpec},
    looks::{Head, LookState, Trouble, look_covers},
    presets::on_keyboard,
    stage::{Source, StageView},
    sync_model,
};
use crate::{
    LightingCard, LightingState as HeadState, LightingUi, MainWindow, MenuRow, Screen,
    devices::brand, draw::Framing, layer_view, preset_list, presets::Entry, sample,
};

/// The button and the row that switch the light on again.
pub(super) const LIGHT_ON: &str = "Turn the light on";

/// The area `lighting`: `ui/lighting`.
pub(crate) struct Lighting;

/// What only this area needs to remember.
#[derive(Default)]
pub(crate) struct LightingState {
    looks: Rc<VecModel<LightingCard>>,
    presets: Rc<VecModel<LightingCard>>,
    rows: Rc<VecModel<MenuRow>>,
    /// The keys of `presets`.
    keys: Vec<String>,
    /// The listed presets with their keys placed on the keyboard shown; made again for another keyboard.
    placed: Vec<(&'static str, Preset)>,
}

impl Area for Lighting {
    fn wire(&self, app: &App, window: &MainWindow) {
        let ui = window.global::<LightingUi<'_>>();
        {
            let s = app.state.borrow();
            ui.set_looks(ModelRc::from(s.lighting.looks.clone()));
            ui.set_presets(ModelRc::from(s.lighting.presets.clone()));
            ui.set_rows(ModelRc::from(s.lighting.rows.clone()));
        }
        ui.set_look_covers(app.cover_pictures(CoverGroup::StripLooks));
        ui.set_preset_covers(app.cover_pictures(CoverGroup::StripPresets));
        on!(app, ui, on_menu_picked, |a, i| a.look_menu_picked(i));
        on!(app, ui, on_sub_action_clicked, |a| a.trouble_action());
        on!(app, ui, on_pause_toggled, |a| {
            a.toggle_preview();
            a.sync_lighting();
        });
        on!(app, ui, on_undo_changes, |a| a.revert_profile());
        on!(app, ui, on_save, |a| a.save_profile());
        on!(app, ui, on_customise, |a| a.go(Screen::Customise));
        on!(app, ui, on_look_clicked, |a, i| a.strip_look(i));
        on!(app, ui, on_preset_clicked, |a, i| a.strip_preset(i));
        on!(app, ui, on_all_clicked, |a| a.go(Screen::Presets));
    }

    fn opened(&self, app: &App, _: Screen) {
        app.sync_lighting();
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        // Without a lit keyboard nothing shines here either.
        if app.look_head().trouble.is_none() {
            return StageView::live();
        }
        let layout = app.state.borrow().layout.clone();
        StageView {
            source: Source::Colors {
                layout: Rc::new(layout.unwrap_or_else(|| sample::ansi_60(false))),
                colors: Vec::new(),
            },
            ..StageView::default()
        }
    }

    fn draft_changed(&self, app: &App, _: bool) {
        app.sync_lighting();
    }

    fn profiles_changed(&self, app: &App) {
        app.sync_lighting();
    }

    fn layout_changed(&self, app: &App) {
        app.state.borrow_mut().lighting.placed.clear();
        app.sync_lighting();
        app.refresh_lighting_stage();
    }

    fn devices_changed(&self, app: &App) {
        app.sync_lighting();
        app.refresh_lighting_stage();
    }
}

/// The line under the name, and its one action when it is trouble.
fn sub_line(head: &Head, layers: &[Layer], description: Option<&str>) -> (String, &'static str) {
    if let Some(trouble) = &head.trouble {
        return match trouble {
            Trouble::NoKeyboard => (brand::none_found(brands::BRANDS), brand::TELL_US),
            Trouble::Unplugged => (
                "Your keyboard is unplugged. Plug it in and this look lights it.".to_owned(),
                "Keyboard setup",
            ),
            Trouble::NoDriver { offered: true } => (
                "This keyboard needs a driver before Lampkey can light it.".to_owned(),
                "Install driver",
            ),
            Trouble::NoDriver { offered: false } => (
                "There is no driver for this keyboard on this computer yet.".to_owned(),
                "",
            ),
            Trouble::Device(why) => (sentence(why), "Try again"),
            Trouble::Refused(words) => (words.clone(), ""),
            Trouble::LightOff => ("The light is off.".to_owned(), LIGHT_ON),
        };
    }
    let line = if head.first_run {
        "Click a picture below. Your keyboard changes right away.".to_owned()
    } else {
        match (&head.state, description) {
            (LookState::Preset { .. }, _) => {
                "It stays on your keyboard. Save it to keep it in My looks.".to_owned()
            }
            (LookState::Edited, _) => "Changed, not saved yet".to_owned(),
            (LookState::Saved, Some(text)) => text.to_owned(),
            (LookState::Saved, None) => layer_names(layers),
        }
    };
    (line, "")
}

/// The daemon's words with an end.
fn sentence(words: &str) -> String {
    let words = words.trim();
    if words.is_empty() {
        "The keyboard stopped answering.".to_owned()
    } else if words.ends_with(['.', '!', '?']) {
        words.to_owned()
    } else {
        format!("{words}.")
    }
}

/// "Painted keys, Wave, Breathing", from the top; of more than three the first three.
fn layer_names(layers: &[Layer]) -> String {
    let names: Vec<String> = layers.iter().take(3).map(layer_view::title).collect();
    match layers.len() {
        0..=3 => names.join(", "),
        n => format!("{} and {} more", names.join(", "), n - 3),
    }
}

impl App {
    /// Writes the head and the strip. Off screen it waits until the screen opens.
    pub(crate) fn sync_lighting(&self) {
        if self.state.borrow().screen != Screen::Lighting {
            return;
        }
        let head = self.look_head();
        let layers = {
            let s = self.state.borrow();
            let shown = s.session.shown();
            shown.map(|p| p.layers.clone()).unwrap_or_default()
        };
        // Trouble with the keyboard is said even before the look has loaded.
        let (sub, action) = if head.name.is_empty() && head.trouble.is_none() {
            (String::new(), "")
        } else {
            sub_line(&head, &layers, self.description(&layers).as_deref())
        };
        let rows = if head.first_run {
            Vec::new()
        } else {
            self.look_menu_rows()
        };
        sync_model(&self.state.borrow().lighting.rows, rows);
        let state = match &head.state {
            _ if head.name.is_empty() || head.first_run => HeadState::None,
            LookState::Saved => HeadState::Saved,
            LookState::Edited => HeadState::Edited,
            LookState::Preset { .. } => HeadState::Preset,
        };
        let title = if head.first_run {
            "Pick a look"
        } else {
            &head.name
        };
        let chosen_look = self.sync_strip_looks();
        let chosen_preset = self.sync_strip_presets(&head, layers);
        let paused = self.state.borrow().preview_paused;
        self.with_lighting(|ui| {
            ui.set_title(title.into());
            ui.set_state(state);
            ui.set_sub(sub.as_str().into());
            ui.set_sub_action(action.into());
            let short = match action {
                brand::TELL_US => brand::TELL_US_SHORT,
                _ => action,
            };
            ui.set_sub_action_short(short.into());
            ui.set_trouble(head.trouble.is_some());
            ui.set_light_off(head.trouble == Some(Trouble::LightOff));
            ui.set_paused(paused);
            ui.set_chosen_look(chosen_look);
            ui.set_chosen_preset(chosen_preset);
            ui.set_all_presets(
                format!("All {} presets", self.preset_total())
                    .as_str()
                    .into(),
            );
        });
    }

    fn with_lighting(&self, f: impl FnOnce(&LightingUi<'_>)) {
        if let Some(window) = self.window.upgrade() {
            f(&window.global::<LightingUi<'_>>());
        }
    }

    /// The trouble with the keyboard, which the stage shows, can be another one now.
    fn refresh_lighting_stage(&self) {
        if self.state.borrow().screen == Screen::Lighting {
            self.refresh_stage();
        }
    }

    /// "My looks" of the strip; the place of the one on the keyboard, or -1.
    fn sync_strip_looks(&self) -> i32 {
        let looks = self.my_looks();
        let cards = looks
            .iter()
            .map(|look| LightingCard {
                name: look.name.as_str().into(),
                note: if look.not_saved { "Not saved" } else { "" }.into(),
            })
            .collect();
        sync_model(&self.state.borrow().lighting.looks, cards);
        self.set_covers(
            CoverGroup::StripLooks,
            look_covers(&looks, |_, _| Framing::Full),
        );
        place_of(looks.iter().position(|l| l.on_keyboard))
    }

    /// "Presets" of the strip; the place of the one on the keyboard, or -1. `layers` are lit now.
    fn sync_strip_presets(&self, head: &Head, layers: Vec<Layer>) -> i32 {
        let in_use = match &head.state {
            LookState::Preset { key } => Some(key.as_str()),
            _ => None,
        };
        let (cards, covers) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let looks: Vec<String> = s.session.looks().iter().map(|p| p.name.clone()).collect();
            if s.lighting.placed.is_empty() {
                s.lighting.placed = preset_list::strip(None)
                    .into_iter()
                    .filter_map(|key| {
                        let preset = preset_list::built_in(key)?;
                        Some((key, on_keyboard(&preset, s.layout.as_ref())))
                    })
                    .collect();
            }
            let mut keys = Vec::new();
            let mut cards = Vec::new();
            let mut covers = Vec::new();
            for key in preset_list::strip(in_use) {
                let listed = s.lighting.placed.iter().find(|(k, _)| *k == key);
                let (name, layers) = match listed {
                    Some((_, preset)) => (preset.name.as_str(), preset.layers.clone()),
                    // The one in use, from the Presets page.
                    None if in_use == Some(key) => (head.name.as_str(), layers.clone()),
                    None => continue,
                };
                // Saved to My looks: its card is there now.
                if in_use != Some(key) && looks.iter().any(|look| look == name) {
                    continue;
                }
                keys.push(key.to_owned());
                cards.push(LightingCard {
                    name: name.into(),
                    ..LightingCard::default()
                });
                covers.push(CoverSpec {
                    layout: None,
                    art: Art::Layers(layers),
                    framing: Framing::Full,
                });
            }
            s.lighting.keys = keys;
            (cards, covers)
        };
        sync_model(&self.state.borrow().lighting.presets, cards);
        self.set_covers(CoverGroup::StripPresets, covers);
        let keys = &self.state.borrow().lighting.keys;
        place_of(in_use.and_then(|key| keys.iter().position(|k| k == key)))
    }

    /// What the Presets page lists.
    fn preset_total(&self) -> usize {
        led_core::preset_builtin::BUILTIN_COUNT + self.state.borrow().presets.online.entries.len()
    }

    /// The sentence of the built-in preset that lights like `layers`.
    fn description(&self, layers: &[Layer]) -> Option<String> {
        let s = self.state.borrow();
        let [built_in, ..] = s.presets.local();
        built_in
            .iter()
            .filter_map(Entry::preset)
            .filter(|p| p.layers == layers)
            .find_map(|p| p.meta.description.clone())
    }

    /// A click on a look of the strip.
    fn strip_look(&self, i: i32) {
        let look = usize::try_from(i)
            .ok()
            .and_then(|i| self.my_looks().into_iter().nth(i));
        if let Some(look) = look.filter(|l| !l.on_keyboard) {
            self.use_look(&look.id);
        }
    }

    /// The key of preset `i` of the strip.
    pub(super) fn strip_key(&self, i: i32) -> Option<String> {
        let s = self.state.borrow();
        s.lighting.keys.get(usize::try_from(i).ok()?).cloned()
    }

    /// A click on a preset of the strip. The one in use from the Presets page is on the keyboard already.
    fn strip_preset(&self, i: i32) {
        let Some(key) = self.strip_key(i) else { return };
        if self.look_head().state == (LookState::Preset { key: key.clone() }) {
            return;
        }
        if let Some(preset) = preset_list::built_in(&key) {
            self.use_preset(&key, &preset);
        }
    }

    /// The one way out of the trouble the head tells.
    fn trouble_action(&self) {
        match self.look_head().trouble {
            Some(Trouble::NoKeyboard) => {
                if let Err(e) = self.host.open_url(brand::FORM) {
                    log::error!("cannot open {}: {e}", brand::FORM);
                    self.show_error("Couldn't open the link in your browser.");
                }
            }
            Some(Trouble::Unplugged) => self.go(Screen::Keyboard),
            Some(Trouble::LightOff) => self.switch_light(true),
            Some(Trouble::NoDriver { .. }) => {
                let device = self.state.borrow().selected.clone();
                if let Some(device) = device {
                    self.install_for_device(&device);
                }
            }
            Some(Trouble::Device(_)) => self.retry_devices(),
            Some(Trouble::Refused(_)) | None => {}
        }
    }
}

/// For Slint: -1 is none.
fn place_of(i: Option<usize>) -> i32 {
    i.map_or(-1, |i| i as i32)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec};

    use super::*;

    fn head(state: LookState, trouble: Option<Trouble>) -> Head {
        Head {
            id: None,
            name: "Desk".into(),
            state,
            first_run: false,
            trouble,
        }
    }

    #[test]
    fn the_first_thing_that_applies_is_the_line() {
        let layers =
            [EffectKind::Paint, EffectKind::Wave].map(|k| Layer::new(EffectSpec::default_for(k)));
        let preset = || LookState::Preset { key: "x".into() };
        let line = |state, trouble, text| sub_line(&head(state, trouble), &layers, text);
        let failed = |why: &str| Some(Trouble::Device(why.into()));

        assert_eq!(
            line(preset(), failed("It broke"), None),
            ("It broke.".into(), "Try again")
        );
        assert_eq!(
            line(LookState::Edited, failed(" "), None).0,
            "The keyboard stopped answering."
        );
        assert_eq!(
            line(LookState::Saved, Some(Trouble::NoKeyboard), None).1,
            "Tell us which one you have"
        );
        assert_eq!(
            line(LookState::Saved, Some(Trouble::Unplugged), None).1,
            "Keyboard setup"
        );
        assert_eq!(
            line(preset(), Some(Trouble::LightOff), None),
            ("The light is off.".into(), LIGHT_ON)
        );
        let driver = |offered| Some(Trouble::NoDriver { offered });
        assert_eq!(
            line(LookState::Saved, driver(true), None).1,
            "Install driver"
        );
        assert_eq!(line(LookState::Saved, driver(false), None).1, "");
        assert_eq!(
            line(preset(), None, Some("Pink.")).0,
            "It stays on your keyboard. Save it to keep it in My looks."
        );
        assert_eq!(
            line(LookState::Edited, None, Some("Pink.")).0,
            "Changed, not saved yet"
        );
        assert_eq!(
            line(LookState::Saved, None, Some("Pink.")),
            ("Pink.".into(), "")
        );
        assert_eq!(line(LookState::Saved, None, None).0, layer_names(&layers));
    }

    #[test]
    fn a_look_without_a_sentence_names_its_layers() {
        let mut layers = vec![Layer::new(EffectSpec::default_for(EffectKind::Wave)); 5];
        layers[0].name = "Desk glow".into();
        let wave = layer_view::title(&layers[1]);
        assert_eq!(layer_names(&layers[..1]), "Desk glow");
        assert_eq!(
            layer_names(&layers),
            format!("Desk glow, {wave}, {wave} and 2 more")
        );
        assert_eq!(layer_names(&[]), "");
    }
}
