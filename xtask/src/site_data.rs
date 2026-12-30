//! What the project site says about effects and presets, read from the app's own types: `site/gen/effects.json` (the
//! effects its Effects page offers beside the basics, and the settings of every effect) and
//! `site/gen/presets/index.json` (each preset with what it is made of). `presets/index.json`, which the app downloads,
//! stays as it is.

use std::{error::Error, fs, path::Path};

use led_core::{
    EffectKind, EffectSpec, Scene,
    dial::{Dial, Unit},
    effect::Role,
    preset::{ONLINE_PRESET_LIMIT, Preset},
};
use serde_json::{Map, Value, json};

use crate::layer_roles::roles;

type Res<T> = Result<T, Box<dyn Error>>;

/// Every effect of the app: the basics and the scenes.
pub fn effect_count() -> usize {
    EffectKind::ALL.len() + Scene::ALL.len()
}

/// `effects.json`: `effects`, the scenes with their words, their default effect and their settings; `basics`, the
/// settings of the other effects by type, whose words the page writes itself.
pub fn effects() -> Value {
    let list: Vec<Value> = Scene::ALL
        .iter()
        .map(|&scene| {
            json!({
                "id": scene,
                "name": scene.label(),
                "text": scene.description(),
                "role": role_name(scene.role()),
                "effect": EffectSpec::default_for(EffectKind::Scene(scene)),
                "settings": settings(EffectKind::Scene(scene)),
            })
        })
        .collect();
    let basics: Map<String, Value> = EffectKind::ALL
        .iter()
        .map(|&kind| {
            let spec = json!(EffectSpec::default_for(kind));
            let name = spec["type"].as_str().unwrap_or_default().to_string();
            (name, settings(kind).into())
        })
        .collect();
    json!({ "effects": list, "basics": basics })
}

/// What the page draws the controls of an effect from, in the order of the screen.
fn settings(kind: EffectKind) -> Vec<Value> {
    kind.dials().iter().map(setting).collect()
}

fn setting(dial: &Dial) -> Value {
    // as one would type it: 0.1, not the 0.10000000149 an f32 widens to
    let n = |v: f32| (f64::from(v) * 1000.0).round() / 1000.0;
    let (unit, choices) = match dial.unit {
        Unit::Percent => ("percent", None),
        Unit::Seconds => ("seconds", None),
        Unit::Keys => ("keys", None),
        Unit::Count => ("count", None),
        Unit::Choice(names) => ("choice", Some(names)),
    };
    json!({
        "id": dial.id,
        "label": dial.label,
        "unit": unit,
        "min": n(dial.min),
        "max": n(dial.max),
        "step": n(dial.step),
        "default": n(dial.default),
        "choices": choices,
        "above": dial.above.map(|(id, gap)| json!({ "id": id, "gap": n(gap) })),
    })
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Base => "base",
        Role::Animated => "animated",
        Role::Reactive => "reactive",
        Role::Painted => "painted",
    }
}

/// The index of `dir` as the site loads it: the fields the page shows, `made` (its group on the page) and `layers`
/// (the effect and the role of each, the top one first). An entry without a file keeps its words only.
pub fn preset_index(dir: &Path) -> Res<Value> {
    let index: Value = serde_json::from_str(&fs::read_to_string(dir.join("index.json"))?)?;
    let entries = index["presets"]
        .as_array()
        .ok_or("index.json: no presets")?;
    let mut list = Vec::with_capacity(entries.len());
    for entry in entries {
        let mut out = serde_json::Map::new();
        for field in [
            "id",
            "kind",
            "name",
            "author",
            "description",
            "tags",
            "layout",
        ] {
            if let Some(value) = entry.get(field) {
                out.insert(field.into(), value.clone());
            }
        }
        let id = entry["id"].as_str().unwrap_or_default();
        match made_of(dir, id) {
            Ok((made, layers)) => {
                out.insert("made".into(), made.into());
                out.insert("layers".into(), layers.into());
            }
            Err(e) => eprintln!("{id}: {e} (is the index old? run `cargo xtask presets index`)"),
        }
        list.push(Value::Object(out));
    }
    Ok(json!({ "presets": list }))
}

fn made_of(dir: &Path, id: &str) -> Res<(&'static str, Vec<Value>)> {
    // the id names a file: only `<folder>/<file>` of plain characters
    let plain = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !id
        .split_once('/')
        .is_some_and(|(kind, slug)| plain(kind) && plain(slug))
    {
        return Err("not a preset id".into());
    }
    let text = fs::read_to_string(dir.join(format!("{id}.json")))?;
    let preset = Preset::parse(&text, ONLINE_PRESET_LIMIT)?;
    let roles = roles(&preset.layers);
    let layers = preset
        .layers
        .iter()
        .zip(&roles)
        .map(|(l, role)| json!({ "effect": l.effect.kind().label(), "role": role }))
        .collect();
    Ok((made(&roles), layers))
}

/// The group a preset stands in: by what lies over its base. Painted keys tell the most about it, then an answer to typing.
fn made(roles: &[&str]) -> &'static str {
    if roles.contains(&"painted") {
        "painted"
    } else if roles.contains(&"reactive") {
        "reactive"
    } else if roles.len() > 1 || roles.contains(&"animated") {
        "animated"
    } else {
        "base"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_stands_in_one_group() {
        assert_eq!(made(&["base"]), "base");
        assert_eq!(made(&["animated", "base"]), "animated");
        assert_eq!(made(&["colour", "base"]), "animated");
        assert_eq!(made(&["reactive", "animated", "base"]), "reactive");
        assert_eq!(made(&["reactive", "painted", "base"]), "painted");
        assert_eq!(made(&["reactive"]), "reactive");
        // A shared preset without a base: one that only moves.
        assert_eq!(made(&["animated"]), "animated");
    }

    #[test]
    fn the_index_of_the_site_says_what_each_preset_is_made_of() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("profile")).unwrap();
        fs::write(
            dir.path().join("profile/tide.json"),
            r##"{"schema":4,"kind":"profile","name":"Tide","meta":{"author":"a","description":"d","tags":[],"app":"0.1.0"},
            "brightness":1.0,"layers":[{"effect":{"type":"ripple","colors":["#ffffff"]}},
            {"effect":{"type":"scene","scene":"galaxy","colors":["#ffffff"]}}]}"##,
        )
        .unwrap();
        fs::write(
            dir.path().join("index.json"),
            r#"{"schema":1,"presets":[{"id":"profile/tide","kind":"profile","name":"Tide","frame":"00","sha256":"x"},
            {"id":"profile/gone","kind":"profile","name":"Gone"},{"id":"../secret","kind":"profile","name":"Out"}]}"#,
        )
        .unwrap();
        let index = preset_index(dir.path()).unwrap();
        assert_eq!(
            index["presets"],
            json!([
                { "id": "profile/tide", "kind": "profile", "name": "Tide", "made": "reactive", "layers": [
                    { "effect": "Ripple", "role": "reactive" }, { "effect": "Galaxy", "role": "base" }] },
                { "id": "profile/gone", "kind": "profile", "name": "Gone" },
                { "id": "../secret", "kind": "profile", "name": "Out" },
            ])
        );
    }

    #[test]
    fn every_scene_is_offered_and_plays_as_a_preset() {
        let list = effects();
        let list = list["effects"].as_array().unwrap();
        assert_eq!(list.len() + EffectKind::ALL.len(), effect_count());
        for e in list {
            let spec: EffectSpec = serde_json::from_value(e["effect"].clone()).unwrap();
            assert_eq!(spec.kind().label(), e["name"]);
        }
    }

    #[test]
    fn every_effect_has_its_settings_for_the_page() {
        let json = effects();
        let list = json["effects"].as_array().unwrap();
        let of = |id: &str| list.iter().find(|e| e["id"] == id).unwrap();
        assert_eq!(
            of("tide")["settings"][3],
            json!({ "id": "high", "label": "Highest point", "unit": "percent", "min": 40.0, "max": 100.0,
                "step": 1.0, "default": 88.0, "choices": null, "above": { "id": "low", "gap": 20.0 } })
        );
        assert_eq!(
            json["basics"]["wave"][3]["choices"],
            json!(["Blend", "Bands"])
        );
        assert_eq!(
            json["basics"].as_object().unwrap().len(),
            EffectKind::ALL.len()
        );
        for (&scene, e) in Scene::ALL.iter().zip(list) {
            let dials = EffectKind::Scene(scene).dials();
            assert_eq!(e["settings"].as_array().unwrap().len(), dials.len());
        }
    }

    /// The page writes the basics itself: their names and roles must be the app's.
    #[test]
    fn the_effects_page_names_the_basics_as_the_app_does() {
        let site = Path::new(env!("CARGO_MANIFEST_DIR")).join("../site");
        let template = fs::read_to_string(site.join("template.html")).unwrap();
        for kind in EffectKind::ALL {
            let spec = serde_json::to_value(EffectSpec::default_for(kind)).unwrap();
            let radio = format!(
                "name=\"effect\" value=\"{}\"",
                spec["type"].as_str().unwrap()
            );
            let line = template
                .lines()
                .find(|l| l.contains(&radio))
                .unwrap_or_else(|| panic!("no {radio}"));
            assert!(
                line.contains(&format!("data-role=\"{}\"", role_name(kind.role()))),
                "{line}"
            );
            assert!(
                line.contains(&format!("<span>{}</span>", kind.label())),
                "{line}"
            );
        }
    }
}
