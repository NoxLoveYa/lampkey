//! A shared preset is held to WCAG 2.3.1 before anyone is asked to approve it: a stranger's preset must not flash a
//! keyboard in a way that can trigger seizures. It is played as `effects::flash` does, on every layout the app ships
//! and the preset's own, with its painted keys and masks placed as the app places them. One that flashes with nobody
//! typing, or from one key on a board at rest, is refused; one that needs more typing for it gets a warning in the
//! review, and the owner decides.
//!
//! Each layer is also played on its own, at full brightness and strength, and a masked one without its mask too: it,
//! or its effect, can be taken out of the preset.

use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

use effects::flash::{Flash, Hands, MOST, Rule, Scope, Verdict, check};
use led_core::{
    Layer, Layout,
    preset::{Preset, ResolveOptions, apply_map, resolve},
    preset_index::REFERENCE_LAYOUT,
};

/// How long one preset may be played: four cores of a GitHub runner play the shipped ones in seconds.
const LIMIT: Duration = Duration::from_secs(5 * 60);

/// The layouts that stand for all, for a layer on its own: a full-size board, a 60 % one, one with a split space bar
/// and a small pad.
const FEW: [&str; 4] = [
    REFERENCE_LAYOUT,
    "wooting/60he-ansi",
    "wooting/60he-v2-ansi-split",
    "wooting/uwu-ansi",
];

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

/// Layer `index` of `preset` alone at full brightness and strength, on its own layout and [`FEW`], on the keys of its
/// mask when `masked`, else on all.
fn alone(preset: &Preset, index: usize, masked: bool) -> Vec<(Layout, Vec<Layer>)> {
    let own = preset.layout.as_ref().map(|l| l.id.as_str());
    own.into_iter()
        .chain(FEW)
        .filter_map(brands::layout)
        .map(|layout| {
            let mut layer = Layer {
                opacity: 1.0,
                brightness: 1.0,
                ..placed(preset, &layout).swap_remove(index)
            };
            layer.mask = layer.mask.filter(|_| masked);
            (layout, vec![layer])
        })
        .collect()
}

/// `Err` says why `preset` does not pass; `Some` is the warning its review carries, in Markdown.
pub fn flashes(preset: &Preset) -> Result<Option<String>, String> {
    let end = Instant::now() + LIMIT;
    let left = || end.saturating_duration_since(Instant::now());
    let whole = Scope {
        light: preset.brightness,
        ..Scope::SHARED
    };
    let warning = said(check(&stages(preset), whole, left()))?;
    // Nobody typing: no key is pressed on a layer alone.
    let idle = Scope {
        typing: 0,
        ..Scope::SHARED
    };
    for (index, layer) in preset.layers.iter().enumerate() {
        // A layer is taken with its mask, or its effect alone, which then lies on all keys. Neither run holds the
        // other: areas in turns count what brightens less what darkens, so a mask can take away what evened it out.
        let masks: &[bool] = match layer.mask {
            Some(_) => &[true, false],
            None => &[false],
        };
        for &masked in masks {
            said(check(&alone(preset, index, masked), idle, left())).map_err(|why| {
                let without = match (&layer.mask, masked) {
                    (Some(_), false) => ", without its mask",
                    _ => "",
                };
                format!(
                    "Layer {} on its own, at full brightness and strength{without}, does not pass: a layer or its \
                     effect can be taken out of a preset. {why}",
                    index + 1
                )
            })?;
        }
    }
    Ok(warning)
}

fn said(verdict: Verdict) -> Result<Option<String>, String> {
    match verdict {
        Verdict::Passes => Ok(None),
        Verdict::WhileTyping(flash) => Ok(Some(warning(&flash))),
        Verdict::Flashes(flash) => Err(in_words(&flash)),
        Verdict::TooLong => Err(format!(
            "It could not be checked for flashing within {} minutes: use fewer layers.",
            LIMIT.as_secs() / 60
        )),
    }
}

/// The key `id` as its cap reads, or by its id where the cap has a sign: nothing here may be read as Markdown.
fn key_name(layout: &str, id: &str) -> String {
    brands::layout(layout)
        .and_then(|l| l.keys.into_iter().find(|k| k.id.to_string() == id))
        .map(|k| k.label)
        .filter(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| id.to_owned())
}

/// What the owner, and the author who reads along, are told of a preset that flashes only while someone types.
fn warning(flash: &Flash) -> String {
    let Flash {
        layout,
        hands,
        rule,
        per_second,
        cm2,
        ..
    } = flash;
    let when = match hands {
        Hands::InTurn => "When someone presses one key after another, seconds apart",
        Hands::Tapping => "When someone taps one key 3 times a second",
        Hands::Holding => "When someone holds a key down right after typing",
        Hands::Palm => "When someone holds eight keys down at once",
        _ => "When someone types fast (10 keys a second)",
    };
    let key = key_name(layout, flash.key.as_deref().unwrap_or_default());
    let keys = match flash.keys() {
        1 => "1 key".to_owned(),
        n => format!("{n} keys"),
    };
    let size = format!("{keys} ({cm2:.0} cm²)");
    let guideline = format!("the web guideline (WCAG 2.3.1) allows {MOST}");
    let area = |red: &str| {
        format!("about {size} near {key} flash {red}about {per_second} times a second; {guideline}")
    };
    let turns = |red: &str| {
        format!(
            "parts of the keyboard near {key}, about {size}, take turns to flash {red}about {per_second} times a \
             second between them; {guideline}"
        )
    };
    let what = match rule {
        Rule::General => area(""),
        Rule::GeneralInTurns => turns(""),
        Rule::Red => area("red "),
        Rule::RedInTurns => turns("red "),
        Rule::Brightness => format!(
            "the key {key} ({cm2:.0} cm²) goes from dark to bright about {per_second} times a second; Lampkey allows \
             {MOST}"
        ),
        Rule::Jump => {
            "the whole keyboard jumps from dark to bright at once, which Lampkey does not allow"
                .to_owned()
        }
    };
    // One key is under the area WCAG counts: only Lampkey's own rule is broken, and it says no more than that.
    let risk = match rule {
        Rule::Brightness | Rule::Jump => "",
        _ => " That can trigger seizures in people with photosensitive epilepsy.",
    };
    format!(
        "**Flashes while typing.** {when}, {what}.{risk} It does not flash when nobody types, or from one key pressed \
         or held on a board at rest. (The worst found, on `{layout}`.)\n\nFor the author: slower or dimmer changes \
         would take it away. This is optional."
    )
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
    let when = match flash.hands {
        Hands::Off => "with nobody typing",
        _ => "from one key pressed or held on a board at rest",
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

    /// WCAG 2.3.1 with nobody typing, and from the space bar and H, each pressed once and held on a board at rest, in
    /// every preset the app ships. What typing makes of them is not held here.
    ///
    /// It is a sample, to stay within seconds: the small, the middle and the largest board, and 70 s of the clock, with
    /// the moments at which two presets once failed. It does not see a flash on another layout alone, from another key,
    /// or one that comes at another moment: scenes never repeat, sparks fly another way at each press, and one of those
    /// two failed for a second every few minutes. A preset that failed more rarely than that is also played at a
    /// moment of its own. The whole check is `cargo xtask share`.
    #[test]
    fn no_shipped_preset_flashes_with_nobody_typing_or_from_one_key() {
        const IDLE: Scope = Scope {
            idle: 30,
            typing: 0,
            alone: &[KeyId::Space, KeyId::KeyH],
            later: (&[195, 525], 20),
            light: 1.0,
        };
        // It failed at 33 176.75 s, on the largest of the boards.
        const RAIN: Scope = Scope {
            later: (&[33_165], 20),
            ..IDLE
        };
        const BOARDS: [&str; 3] = ["wooting/60he-ansi", "wooting/80he-ansi", REFERENCE_LAYOUT];
        let mut failed = Vec::new();
        for (id, json) in led_core::preset::builtin() {
            let preset = preset(json);
            let mut stages = stages(&preset);
            stages.retain(|s| BOARDS.contains(&s.0.id.as_str()));
            assert_eq!(stages.len(), BOARDS.len(), "{id}");
            let scope = match id.to_string().as_str() {
                "profile/rain-on-the-platform" => RAIN,
                _ => IDLE,
            };
            let shown = Scope {
                light: preset.brightness,
                ..scope
            };
            match check(&stages, shown, LIMIT) {
                Verdict::Passes => {}
                Verdict::Flashes(flash) | Verdict::WhileTyping(flash) => {
                    failed.push(format!("{id}: {flash}"))
                }
                Verdict::TooLong => failed.push(format!("{id}: not played to the end")),
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    #[test]
    fn what_several_presses_build_up_warns_and_dimming_adds_no_flash_of_its_own() {
        let shipped = |name: &str| {
            let (_, text) = led_core::preset::builtin()
                .into_iter()
                .find(|(id, _)| id.to_string() == format!("profile/{name}"))
                .unwrap();
            flashes(&preset(text))
        };
        let warning = shipped("constellation-city").unwrap().unwrap();
        assert!(warning.contains("seconds apart"), "{warning}");
        assert_eq!(shipped("rain-on-the-platform"), Ok(None));
    }

    /// So dim in the preset that it passes there, and a strobe for whoever takes the layer out of it.
    #[test]
    fn a_layer_is_also_checked_on_its_own_at_full_light() {
        let dim = preset(
            r##"{"schema":2,"kind":"effect","name":"Faint","brightness":1.0,"layers":[{"brightness":0.1,"effect":
                {"type":"spectrum","speed":4,"colors":["#000000","#ffffff","#000000","#ffffff","#000000","#ffffff",
                "#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000",
                "#ffffff"]}}]}"##,
        );
        let why = flashes(&dim).unwrap_err();
        assert!(why.starts_with("Layer 1 on its own"), "{why}");
    }

    /// One key may blink as this does; the effect taken off its mask is the whole board blinking.
    #[test]
    fn a_masked_layer_is_also_checked_without_its_mask() {
        let one_key = preset(
            r##"{"schema":2,"kind":"effect","name":"Blip","brightness":1.0,"layout":{"id":"wooting/60he-ansi"},
                "layers":[{"mask":["KeyA"],"effect":{"type":"spectrum","speed":4,"colors":["#000000","#646464",
                "#000000","#646464","#000000","#646464","#000000","#646464","#000000","#646464","#000000","#646464",
                "#000000","#646464","#000000","#646464"]}}]}"##,
        );
        let why = flashes(&one_key).unwrap_err();
        assert!(why.contains("without its mask"), "{why}");
    }

    #[test]
    fn a_strobe_is_told_and_a_calm_preset_is_not() {
        let strobe = preset(
            r##"{"schema":2,"kind":"effect","name":"x","brightness":1,"layers":[{"effect":{"type":"spectrum","speed":4,
                "colors":["#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff",
                          "#000000","#ffffff","#000000","#ffffff","#000000","#ffffff","#000000","#ffffff"]}}]}"##,
        );
        let why = flashes(&strobe).unwrap_err();
        for said in ["seizures", "with nobody typing", "times a second", "dimmer"] {
            assert!(why.contains(said), "{said}: {why}");
        }
        let calm = preset(
            r##"{"schema":2,"kind":"effect","name":"y","brightness":1,
                "layers":[{"effect":{"type":"static","colors":["#10203f","#3f1020"]}}]}"##,
        );
        assert_eq!(flashes(&calm), Ok(None));
        assert!(said(Verdict::TooLong).unwrap_err().contains("fewer layers"));
    }

    /// The shipped `bass-cut`: calm until someone types, then rings cut dark holes into its wave.
    #[test]
    fn a_shipped_preset_that_flashes_only_in_typing_is_warned_of_in_plain_words() {
        let bass_cut = preset(include_str!("../../../presets/profile/bass-cut.json"));
        let warned = flashes(&bass_cut).unwrap().expect("a warning");
        for said in [
            "**Flashes while typing.** When someone types fast (10 keys a second), ",
            " keys (",
            " cm²) ",
            " times a second",
            "allows 3",
            "photosensitive epilepsy",
            "It does not flash when nobody types",
            "on `",
            "For the author: ",
        ] {
            assert!(warned.contains(said), "{said}: {warned}");
        }
    }

    #[test]
    fn a_red_flash_and_a_single_key_are_named_as_what_they_are() {
        let flash = |rule, key: &str, cm2| Flash {
            layout: "wooting/60he-ansi".into(),
            doing: "one key tapped",
            hands: Hands::Tapping,
            at: 1.0,
            key: Some(key.into()),
            rule,
            per_second: 6,
            cm2,
        };
        let red = warning(&flash(Rule::Red, "KeyG", 22.0));
        for said in [
            "6 keys (22 cm²) near G flash red about 6",
            "3 times a second",
        ] {
            assert!(red.contains(said), "{said}: {red}");
        }
        // A cap with a sign is named by the id of its key: nothing of it can be read as Markdown.
        let one = warning(&flash(Rule::Brightness, "BracketLeft", 4.0));
        assert!(one.contains("the key BracketLeft (4 cm²)"), "{one}");
        assert!(!one.contains("seizures"), "{one}");
    }
}
