//! What Choose keys shows: the session turned into its chips and lines.

use led_core::{EffectSpec, KeyId, Layer, Layout, Rgb, preset::MapError};
use slint::ComponentHandle;

use super::{
    Session, lines,
    state::{Fit, Status},
};
use crate::{
    KeyChip, MatchUi,
    app::{App, stage::to_color, sync_model},
    thumbs,
};

/// How a key is called in a sentence: its legend, or a short name where that is a sign.
fn key_name(layout: &Layout, key: KeyId) -> String {
    match key {
        KeyId::ArrowUp => "Up".to_owned(),
        KeyId::ArrowDown => "Down".to_owned(),
        KeyId::ArrowLeft => "Left".to_owned(),
        KeyId::ArrowRight => "Right".to_owned(),
        KeyId::Numpad0 => "Num 0".to_owned(),
        KeyId::Numpad1 => "Num 1".to_owned(),
        KeyId::Numpad2 => "Num 2".to_owned(),
        KeyId::Numpad3 => "Num 3".to_owned(),
        KeyId::Numpad4 => "Num 4".to_owned(),
        KeyId::Numpad5 => "Num 5".to_owned(),
        KeyId::Numpad6 => "Num 6".to_owned(),
        KeyId::Numpad7 => "Num 7".to_owned(),
        KeyId::Numpad8 => "Num 8".to_owned(),
        KeyId::Numpad9 => "Num 9".to_owned(),
        KeyId::NumpadDivide => "Num /".to_owned(),
        KeyId::NumpadMultiply => "Num *".to_owned(),
        KeyId::NumpadSubtract => "Num -".to_owned(),
        KeyId::NumpadAdd => "Num +".to_owned(),
        KeyId::NumpadEnter => "Num Enter".to_owned(),
        KeyId::NumpadDecimal => "Num .".to_owned(),
        _ => match layout.key(key) {
            Some(def) if !def.label.is_empty() => def.label.clone(),
            _ => key.to_string(),
        },
    }
}

/// The colour that `key` has in the preset: what is painted on it, else what its keyboard shows there.
fn color_of(layers: &[Layer], source: &Layout, shown: &[Rgb], key: KeyId) -> Rgb {
    let painted = layers.iter().rev().find_map(|l| match &l.effect {
        EffectSpec::Paint { keys } => keys.get(&key).copied(),
        _ => None,
    });
    painted.unwrap_or_else(|| {
        let at = source.keys.iter().position(|k| k.id == key);
        at.and_then(|i| shown.get(i).copied()).unwrap_or(Rgb::BLACK)
    })
}

fn chip(fit: &Fit, shown: &[Rgb], key: KeyId) -> KeyChip {
    let label = key_name(fit.source(), key);
    let note = match fit.status(key) {
        Status::Open => String::new(),
        Status::Dropped => "left out".to_owned(),
        Status::Suggested(to) | Status::Mapped(to) => {
            let names = to.iter().map(|&t| key_name(&fit.target().layout, t));
            format!("on {}", names.collect::<Vec<_>>().join(", "))
        }
    };
    let state = match note.as_str() {
        "" if fit.lacks(key) => ", without a place",
        "" => "",
        _ => ", ",
    };
    KeyChip {
        name: format!("{label}{state}{note}").into(),
        colour: to_color(color_of(fit.layers(), fit.source(), shown, key)),
        chosen: fit.selected() == Some(key),
        label: label.into(),
        note: note.into(),
    }
}

/// The lines around the chips.
#[derive(Debug, PartialEq, Eq)]
struct Lines {
    heading: String,
    hint: String,
    leave: String,
    use_tip: &'static str,
}

fn say(fit: &Fit, error: Option<&MapError>) -> Lines {
    let open = fit.open();
    let heading = match open {
        0 => "Every key has a place".to_owned(),
        1 => "1 key without a place".to_owned(),
        n => format!("{n} keys without a place"),
    };
    let chosen = fit.selected().map(|k| (k, key_name(fit.source(), k)));
    let hint = match (error, &chosen) {
        (Some(MapError::PaintKeys { .. } | MapError::MaskKeys { .. }), _) => {
            "Too many painted keys. Leave some out.".to_owned()
        }
        (Some(e), _) => e.to_string(),
        (None, Some((key, name))) if fit.targets_of(*key).is_empty() || fit.is_dropped(*key) => {
            format!("Click a key above to put {name} there.")
        }
        (None, Some((key, name))) if fit.lacks(*key) => {
            format!("Click another key above to move {name}.")
        }
        (None, Some((_, name))) => format!("Click a key above to put {name} there too."),
        (None, None) => "Choose a key here to change its place.".to_owned(),
    };
    let leave = match &chosen {
        Some((key, name)) if fit.is_dropped(*key) => format!("Take {name} back"),
        Some((key, name)) if fit.lacks(*key) => format!("Leave out {name}"),
        _ => String::new(),
    };
    Lines {
        heading,
        hint,
        leave,
        use_tip: match error {
            Some(_) => "Too many painted keys",
            None if open > 0 => "Keys without a place are left out",
            None => "",
        },
    }
}

/// "Made on a Wooting 80HE. 12 painted keys are not on your 60HE+."
fn sub(session: &Session) -> String {
    let fit = &session.fit;
    let made = match &session.made_on {
        Some(name) => format!("Made on a {name}. "),
        None => String::new(),
    };
    let board = &fit.target().name;
    match fit.lacking() {
        0 => format!("{made}Every painted key is on your {board}."),
        1 => format!("{made}1 painted key is not on your {board}."),
        n => format!("{made}{n} painted keys are not on your {board}."),
    }
}

impl App {
    /// Writes the session into the screen.
    pub(super) fn draw_match(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let mut s = self.state.borrow_mut();
        let Some(session) = s.mapping.as_mut() else {
            return;
        };
        let result = session.fit.result();
        let error = result.as_ref().err().cloned();
        if let Ok(layers) = result {
            session.good = layers;
        }
        session.keys = session.fit.keys();
        let fit = &session.fit;
        let shown = thumbs::still(fit.source(), fit.layers());
        let chips = session.keys.iter().map(|&k| chip(fit, &shown, k)).collect();
        let words = say(fit, error.as_ref());
        let blocked = error.is_some();

        let ui = window.global::<MatchUi<'_>>();
        ui.set_title(format!("Choose keys for {}", session.name).into());
        ui.set_sub(sub(session).into());
        ui.set_heading(words.heading.into());
        ui.set_hint(words.hint.into());
        ui.set_trouble(blocked);
        ui.set_leave(words.leave.into());
        ui.set_can_place(fit.can_place_rest());
        ui.set_can_leave_rest(fit.can_drop_open(blocked));
        ui.set_can_reset(fit.is_changed());
        ui.set_can_use(!blocked);
        ui.set_use_tip(words.use_tip.into());
        ui.set_fill_shown(fit.has_new_keys());
        ui.set_fill(fit.fill_new_keys());
        drop(s);
        sync_model(&self.preset_models.matching.chips, chips);
        self.place_chips();
    }

    /// Puts the chips into lines, from the widths they told.
    pub(super) fn place_chips(&self) {
        let models = &self.preset_models.matching;
        let (spots, height) = {
            let room = models.room.borrow();
            let count = slint::Model::row_count(&*models.chips);
            let mut widths = room.widths.clone();
            widths.resize(count, 0.0);
            lines(&widths, room.width, room.line)
        };
        sync_model(&models.spots, spots);
        if let Some(window) = self.window.upgrade() {
            window.global::<MatchUi>().set_chips_height(height);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::state::Target, *};

    fn board(id: &str) -> Layout {
        crate::reference_layout::load(id).unwrap()
    }

    fn fit() -> Fit {
        let keys = [KeyId::F5, KeyId::ArrowUp, KeyId::KeyW].map(|k| (k, Rgb::WHITE));
        let layers = vec![Layer::new(EffectSpec::Paint { keys: keys.into() })];
        let layout = board("wooting/60he-ansi");
        let target = Target {
            name: "60HE".into(),
            layout,
        };
        Fit::new(layers, board("wooting/two-he-iso"), vec![target], 0)
    }

    #[test]
    fn the_lines_follow_the_chosen_key() {
        let mut f = fit();
        let words = say(&f, None);
        assert_eq!(words.heading, "2 keys without a place");
        assert_eq!(
            (words.hint.as_str(), words.leave.as_str()),
            ("Choose a key here to change its place.", "")
        );
        assert_eq!(words.use_tip, "Keys without a place are left out");
        f.select_next();
        let words = say(&f, None);
        assert_eq!(words.hint, "Click a key above to put F5 there.");
        assert_eq!(words.leave, "Leave out F5");
        assert!(f.put(KeyId::Digit5));
        assert_eq!(say(&f, None).hint, "Click another key above to move F5.");
        assert_eq!(say(&f, None).heading, "1 key without a place");
        f.select_next();
        assert!(f.toggle_drop_selected());
        let words = say(&f, None);
        assert_eq!(words.leave, "Take Up back");
        assert_eq!(
            (words.heading.as_str(), words.use_tip),
            ("Every key has a place", "")
        );
        assert!(f.choose(KeyId::KeyW));
        let words = say(&f, None);
        assert_eq!(
            (words.hint.as_str(), words.leave.as_str()),
            ("Click a key above to put W there.", "")
        );
        let blocked = say(&f, Some(&MapError::PaintKeys { layer: 0 }));
        assert_eq!(blocked.hint, "Too many painted keys. Leave some out.");
    }

    #[test]
    fn a_chip_says_where_its_key_went() {
        let mut f = fit();
        let shown = thumbs::still(f.source(), f.layers());
        assert_eq!(chip(&f, &shown, KeyId::F5).name, "F5, without a place");
        f.choose(KeyId::F5);
        f.put(KeyId::Digit5);
        let c = chip(&f, &shown, KeyId::F5);
        assert_eq!(
            (c.name.as_str(), c.note.as_str(), c.chosen),
            ("F5, on 5", "on 5", true)
        );
        assert_eq!(c.colour, to_color(Rgb::WHITE));
        f.toggle_drop_selected();
        assert_eq!(chip(&f, &shown, KeyId::F5).name, "F5, left out");
    }
}
