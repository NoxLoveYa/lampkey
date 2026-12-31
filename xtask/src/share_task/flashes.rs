//! A shared preset flashes no more than WCAG 2.3.1 allows before anyone is asked to approve it: a stranger's preset
//! must not flash a keyboard in a way that can trigger seizures. It is played as `effects::flash` does, on every
//! layout the app ships and the preset's own, with its painted keys and masks placed as the app places them.

use std::{collections::BTreeSet, time::Duration};

use effects::flash::{Flash, MOST, Rule, Scope, Verdict, check};
use led_core::{
    Layer, Layout,
    preset::{Preset, ResolveOptions, apply_map, resolve},
    preset_index::REFERENCE_LAYOUT,
};

/// How long one preset may be played: four cores of a GitHub runner play the shipped ones in seconds.
const LIMIT: Duration = Duration::from_secs(5 * 60);

/// The ids of the layouts the app ships, those of every brand.
fn shipped() -> impl Iterator<Item = String> {
    brands::BRANDS
        .iter()
        .flat_map(|b| brands::files(b.id))
        .map(|(id, _)| id.to_owned())
}

/// `preset` as the app shows it on `target`: see `gui::presets::mapped`.
fn placed(preset: &Preset, target: &Layout) -> Vec<Layer> {
    if !preset.needs_mapping() {
        return preset.layers.clone();
    }
    let made_on = preset.layout.as_ref().map(|l| l.id.as_str());
    let source = made_on.and_then(brands::layout).unwrap_or_else(|| Layout {
        keys: Vec::new(),
        ..target.clone()
    });
    let plan = resolve(
        &source,
        target,
        &preset.used_keys(),
        ResolveOptions::default(),
    );
    apply_map(&preset.layers, &plan.initial_map(), &BTreeSet::new())
        .unwrap_or_else(|_| preset.layers.clone())
}

/// The layouts `preset` is played on: its own first, then the one the thumbnails use, then all the others.
fn stages(preset: &Preset) -> Vec<(Layout, Vec<Layer>)> {
    let own = preset.layout.as_ref().map(|l| l.id.clone());
    let mut ids: Vec<String> = own
        .into_iter()
        .chain([REFERENCE_LAYOUT.to_owned()])
        .collect();
    ids.extend(shipped());
    let mut seen = BTreeSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    ids.iter()
        .filter_map(|id| brands::layout(id))
        .map(|layout| {
            let layers = placed(preset, &layout);
            (layout, layers)
        })
        .collect()
}

/// `Some` says why `preset` does not pass.
pub fn flashes(preset: &Preset) -> Option<String> {
    said(check(&stages(preset), Scope::SHARED, LIMIT))
}

fn said(verdict: Verdict) -> Option<String> {
    match verdict {
        Verdict::Passes => None,
        Verdict::Flashes(flash) => Some(in_words(&flash)),
        Verdict::TooLong => Some(format!(
            "It could not be checked for flashing within {} minutes: use fewer layers.",
            LIMIT.as_secs() / 60
        )),
    }
}

/// What the author of the preset is told: what flashes, when, how often, and what helps.
fn in_words(flash: &Flash) -> String {
    let Flash {
        layout,
        doing,
        at,
        rule,
        per_second,
        cm2,
        ..
    } = flash;
    let key = flash.key.as_deref().unwrap_or_default();
    let when = if flash.typing() {
        "while someone types"
    } else {
        "with nobody typing"
    };
    let area = |colour: &str| {
        format!(
            "keys around {key}, about {cm2:.0} cm² of them, flash {colour}about {per_second} times a second (the \
             guideline WCAG 2.3.1 allows {MOST} for more than a few keys)"
        )
    };
    let turns = |colour: &str| {
        format!(
            "parts of the keyboard around {key} take turns to flash {colour}about {per_second} times a second between \
             them (the guideline WCAG 2.3.1 allows {MOST})"
        )
    };
    let what = match rule {
        Rule::Brightness => format!(
            "the key {key} goes from dark to bright about {per_second} times a second (Lampkey allows {MOST})"
        ),
        Rule::General => area(""),
        Rule::GeneralInTurns => turns(""),
        Rule::Red => area("red "),
        Rule::RedInTurns => turns("red "),
        Rule::Jump => "the whole keyboard jumps from dark to bright at once".to_owned(),
    };
    let red = match rule {
        Rule::Red | Rule::RedInTurns => " A red that is less pure helps too.",
        _ => "",
    };
    format!(
        "It flashes, which can trigger seizures: {when}, {what}. Slower or dimmer changes help: lower the speed, or \
         bring the colours closer to each other in brightness, or take out the layer that flickers.{red} (Found on \
         {layout}, {doing}, {at:.1} s in.)"
    )
}

#[cfg(test)]
mod tests {
    use led_core::{EffectSpec, KeyId, Rgb, preset::ONLINE_PRESET_LIMIT};

    use super::*;

    fn preset(json: &str) -> Preset {
        Preset::parse(json, ONLINE_PRESET_LIMIT).unwrap()
    }

    #[test]
    fn every_shipped_layout_and_the_presets_own_are_played() {
        let painted = preset(
            r##"{"schema":2,"name":"x","brightness":1,"layout":{"id":"generic-3x3"},
                "layers":[{"effect":{"type":"paint","keys":{"Grid4":"#ffffff"}}}]}"##,
        );
        let ids: Vec<_> = stages(&painted).iter().map(|s| s.0.id.clone()).collect();
        assert_eq!(ids[0], "generic-3x3");
        for id in shipped() {
            assert!(ids.contains(&id), "{id}");
        }
        assert_eq!(ids.len(), shipped().count() + 1);
    }

    /// A mask on a key that another layout names differently still covers it there.
    #[test]
    fn masks_and_painted_keys_are_placed_as_the_app_places_them() {
        let painted = preset(
            r##"{"schema":2,"name":"x","brightness":1,"layout":{"id":"wooting/60he-ansi"},
                "layers":[{"mask":["Space"],"effect":{"type":"paint","keys":{"Space":"#ff0000"}}}]}"##,
        );
        let split = brands::layout("wooting/60he-v2-ansi-split").unwrap();
        let layers = placed(&painted, &split);
        let EffectSpec::Paint { keys } = &layers[0].effect else {
            panic!("paint")
        };
        assert_eq!(keys.get(&KeyId::SpaceLeft), Some(&Rgb::new(255, 0, 0)));
        assert!(
            layers[0]
                .mask
                .as_ref()
                .unwrap()
                .contains(&KeyId::SpaceRight)
        );
    }

    /// WCAG 2.3.1 with nobody typing, in every preset the app ships. What fast typing makes of them is not held here.
    ///
    /// It is a sample, to stay within seconds: the small, the middle and the largest board, and 70 s of the clock, with
    /// the moments at which two presets once failed. It does not see a flash on another layout alone, or one that
    /// comes at another moment: scenes never repeat, and one of those two failed for a second every few minutes.
    /// A preset that failed more rarely than that is also played at a moment of its own.
    #[test]
    fn no_shipped_preset_flashes_with_nobody_typing() {
        const IDLE: Scope = Scope {
            idle: 30,
            typing: 0,
            later: (&[195, 525], 20),
        };
        // It failed at 33 176.75 s, on the largest of the boards.
        const RAIN: Scope = Scope {
            later: (&[33_165], 20),
            ..IDLE
        };
        const BOARDS: [&str; 3] = ["wooting/60he-ansi", "wooting/80he-ansi", REFERENCE_LAYOUT];
        let mut failed = Vec::new();
        for (id, json) in led_core::preset::builtin() {
            let mut stages = stages(&preset(json));
            stages.retain(|s| BOARDS.contains(&s.0.id.as_str()));
            assert_eq!(stages.len(), BOARDS.len(), "{id}");
            let scope = match id.to_string().as_str() {
                "profile/rain-on-the-platform" => RAIN,
                _ => IDLE,
            };
            match check(&stages, scope, LIMIT) {
                Verdict::Passes => {}
                Verdict::Flashes(flash) => failed.push(format!("{id}: {flash}")),
                Verdict::TooLong => failed.push(format!("{id}: not played to the end")),
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    #[test]
    fn a_strobe_is_told_and_a_calm_preset_is_not() {
        let strobe = preset(
            r##"{"schema":2,"kind":"effect","name":"x","brightness":1,"layers":[{"effect":{"type":"spectrum","speed":4,
                "colors":["#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff",
                          "#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff"]}}]}"##,
        );
        let why = flashes(&strobe).unwrap();
        for said in ["seizures", "with nobody typing", "times a second", "dimmer"] {
            assert!(why.contains(said), "{said}: {why}");
        }
        let calm = preset(
            r##"{"schema":2,"kind":"effect","name":"y","brightness":1,
                "layers":[{"effect":{"type":"static","colors":["#10203f","#3f1020"]}}]}"##,
        );
        assert_eq!(flashes(&calm), None);
        assert!(said(Verdict::TooLong).unwrap().contains("fewer layers"));
    }
}
