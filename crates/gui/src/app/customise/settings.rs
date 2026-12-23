//! "More settings": the settings an effect has of its own (`led_core::dial`), over the colours and the motion. The rows
//! come from what the effect declares, so nothing here knows an effect.

use led_core::{Dial, Dials, EffectSpec, Layer, Unit};
use slint::{ComponentHandle as _, SharedString};

use super::App;
use crate::{
    Choice, CustomiseSetting, CustomiseSettingNow, CustomiseUi, app::sync_model, draft::Draft,
    layer_view,
};

/// The settings on show. One still colour has none, as it has no direction: they say how colours meet.
fn dials_of(layer: &Layer) -> &'static [Dial] {
    match &layer.effect {
        EffectSpec::Static { colors, .. } if colors.len() < 2 => &[],
        effect => effect.kind().dials(),
    }
}

/// As many decimals as the steps of the dial have.
fn decimals(dial: &Dial) -> usize {
    match dial.step {
        s if s >= 1.0 => 0,
        s if s >= 0.1 => 1,
        _ => 2,
    }
}

/// "88%", "3.0 s", "2.6 keys", "4", "Bands". The decimals stay, so that the text does not jump under a slider.
fn text(dial: &Dial, value: f32) -> String {
    let number = format!("{value:.*}", decimals(dial));
    match dial.unit {
        Unit::Percent => format!("{number}%"),
        Unit::Seconds if value == 0.0 => "0 s".to_owned(),
        Unit::Seconds => format!("{number} s"),
        Unit::Keys => format!("{number} keys"),
        Unit::Count => number,
        Unit::Choice(names) => names[value as usize].to_owned(),
    }
}

/// The value as a screen reader says it: "88 percent", "3 seconds", "1 key".
fn said(dial: &Dial, value: f32) -> String {
    let places = 10_f32.powi(decimals(dial) as i32);
    let value = (value * places).round() / places;
    let one = if value == 1.0 { "" } else { "s" };
    match dial.unit {
        Unit::Percent => format!("{value} percent"),
        Unit::Seconds => format!("{value} second{one}"),
        Unit::Keys => format!("{value} key{one}"),
        Unit::Count | Unit::Choice(_) => text(dial, value),
    }
}

fn row(dial: &Dial) -> CustomiseSetting {
    let choices: Vec<Choice> = match dial.unit {
        Unit::Choice(names) => {
            let choice = |&name: &&str| Choice {
                text: name.into(),
                ..Choice::default()
            };
            names.iter().map(choice).collect()
        }
        _ => Vec::new(),
    };
    CustomiseSetting {
        name: dial.label.into(),
        minimum: dial.min,
        maximum: dial.max,
        step: dial.step,
        choices: choices.as_slice().into(),
    }
}

fn row_now(dial: &Dial, held: &Dials) -> CustomiseSettingNow {
    let value = held.get(dial);
    CustomiseSettingNow {
        value,
        text: text(dial, value).into(),
        said: said(dial, value).into(),
        differs: value != dial.default,
        back: SharedString::from(format!("Back to {}", text(dial, dial.default))),
    }
}

impl App {
    /// False: they were not open.
    pub(super) fn close_settings(&self) -> bool {
        let Some(window) = self.window.upgrade() else {
            return false;
        };
        let ui = window.global::<CustomiseUi<'_>>();
        let open = ui.get_settings_open();
        ui.set_settings_open(false);
        open
    }

    /// Writes the settings of the selected layer.
    pub(super) fn sync_settings(&self, ui: &CustomiseUi<'_>) {
        let mut s = self.state.borrow_mut();
        let s = &mut *s;
        let Some(layer) = s.draft.as_ref().and_then(Draft::selected_layer) else {
            return;
        };
        let dials = dials_of(layer);
        // Only for another effect: new rows would take the focus from the old ones.
        if s.customise.dials != dials {
            s.customise.dials = dials;
            let rows: Vec<CustomiseSetting> = dials.iter().map(row).collect();
            ui.set_settings(rows.as_slice().into());
        }
        let now: Vec<_> = match layer.effect.settings() {
            Some(held) => dials.iter().map(|d| row_now(d, held)).collect(),
            None => Vec::new(),
        };
        ui.set_settings_differ(now.iter().any(|row| row.differs));
        sync_model(&s.customise.settings_now, now);
        if dials.is_empty() {
            ui.set_settings_open(false);
        }
    }

    /// Edits the settings of the selected layer. `sliders` is false while one is dragged.
    fn edit_settings(&self, sliders: bool, edit: impl FnOnce(&[Dial], &mut Dials)) {
        self.edit_selected(sliders, |layer| {
            let dials = dials_of(layer);
            if let Some(held) = layer.effect.settings_mut() {
                edit(dials, held);
            }
        });
    }

    pub(super) fn set_setting(&self, i: usize, value: f32) {
        self.edit_settings(false, |dials, held| {
            if let Some(dial) = dials.get(i) {
                held.set(dials, dial.id, value);
            }
        });
    }

    pub(super) fn reset_setting(&self, i: usize) {
        self.edit_settings(true, |dials, held| {
            if let Some(dial) = dials.get(i) {
                held.set(dials, dial.id, dial.default);
            }
        });
    }

    pub(super) fn reset_settings(&self) {
        let name = self
            .with_draft(|d| d.selected_layer().map(layer_view::effect_name))
            .flatten();
        let Some(name) = name else { return };
        self.edit_with_undo(&format!("Settings of {name} are back to normal"), |a| {
            a.edit_settings(true, |_, held| *held = Dials::default());
        });
    }
}

#[cfg(test)]
mod tests {
    use led_core::dial::{choice, count, keys, percent, seconds};

    use super::*;

    #[test]
    fn values_as_they_are_read_and_said() {
        let rest = seconds("rest", "Rest", 10.0);
        let size = keys("size", "Size", 1.0, 2.6, 14.0);
        let cases = [
            (
                percent("a", "A", 0.0, 88.0, 100.0),
                88.0,
                "88%",
                "88 percent",
            ),
            (
                percent("a", "A", -100.0, 0.0, 100.0),
                -20.0,
                "-20%",
                "-20 percent",
            ),
            (rest, 0.0, "0 s", "0 seconds"),
            (rest, 1.0, "1.0 s", "1 second"),
            (rest, 3.5, "3.5 s", "3.5 seconds"),
            (size, 1.0, "1.0 keys", "1 key"),
            (size, 2.6, "2.6 keys", "2.6 keys"),
            (size.step(0.05), 1.75, "1.75 keys", "1.75 keys"),
            (count("n", "N", 1.0, 2.0, 4.0), 4.0, "4", "4"),
            (choice("c", "C", &["Blend", "Bands"]), 1.0, "Bands", "Bands"),
        ];
        for (dial, value, read, heard) in cases {
            assert_eq!(
                (text(&dial, value).as_str(), said(&dial, value).as_str()),
                (read, heard)
            );
        }
    }

    /// A file may have a value between two steps.
    #[test]
    fn a_value_off_the_step_is_read_short() {
        let size = keys("size", "Size", 1.0, 2.6, 14.0);
        assert_eq!(
            (text(&size, 3.1416), said(&size, 3.1416)),
            ("3.1 keys".into(), "3.1 keys".into())
        );
    }
}
