//! Files of the store: `profiles\<id>.json` ([`ProfileFile`]) and `settings.json` ([`SettingsFile`]).
//! The daemon is the only writer (atomic: `<file>.tmp`, then rename). Export and import use the
//! same JSON as a profile file; the file name carries the id, so the JSON has none.
//!
//! Reading checks the schema first, so a newer file that changed shape is `UnknownSchema` (skipped,
//! never overwritten), not a parse error (quarantined as `.bad`).

use serde::{Deserialize, Serialize};

use crate::{
    dial::sparks,
    effect::{EffectSpec, Layer},
    index_file::schema_of,
    preset::used_keys,
    profile::{PROFILE_JSON_LIMIT, Profile, ProfileError, ProfileId},
    scene::Scene,
    settings::{IDLE_CHOICES, Settings, SettingsError},
};

/// The newest profile schema this build reads. 6: a layer has a setting added after 1.2.0 ([`DIALS_OF_6`]), which an
/// older build refuses. 5: a layer has `settings`, or a scene added after 1.0.0 ([`SCENES_OF_5`]). 2: effects take a
/// colors list (1 had one color, and the Wave a palette). 3: a paint key or mask names a `Space.n`. 4: a layer is a
/// scene or names a mix mode. An older build cannot parse the first two and would drop the mode, so the number makes
/// it skip the file instead of quarantining or rewriting it; see [`schema_for`].
/// A scene or a setting added after a release that shipped some needs a new number, for the same reason.
pub const PROFILE_SCHEMA: u32 = 6;
/// The settings added after 1.2.0: the scene, and the name in files.
const DIALS_OF_6: &[(Scene, &str)] = &[(Scene::Sparks, sparks::HELD.id)];
/// Schema of a profile with `settings` of 1.1.0, or one of its scenes.
pub const PROFILE_SCHEMA_SETTINGS: u32 = 5;
/// Schema of a profile with a scene of 1.0.0 or a mix mode, and no `settings`.
pub const PROFILE_SCHEMA_SCENE: u32 = 4;
/// The scenes added after 1.0.0: an older build cannot parse their names.
const SCENES_OF_5: &[Scene] = &[
    Scene::Dunes,
    Scene::Marble,
    Scene::Weave,
    Scene::Daybreak,
    Scene::SilkRibbon,
    Scene::Koi,
    Scene::Butterflies,
    Scene::Pendulum,
    Scene::Eclipse,
    Scene::Searchlights,
    Scene::Equaliser,
    Scene::NightTrain,
    Scene::Zip,
    Scene::FallingBlocks,
    Scene::PaperFan,
    Scene::TugOfWar,
];
/// Schema of a profile that names a `Space.n` and holds no scene.
pub const PROFILE_SCHEMA_SPACE: u32 = 3;
/// Schema of a profile that names no `Space.n`: written as 2, so older builds keep reading it.
pub const PROFILE_SCHEMA_PLAIN: u32 = 2;
pub const SETTINGS_SCHEMA: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not valid JSON for this file: {0}")]
    Json(#[from] serde_json::Error),
    /// Newer than this build understands: skip the file, log it, show a warning, never overwrite it.
    #[error("file has schema {found}, this build reads {supported}")]
    UnknownSchema { found: u32, supported: u32 },
    #[error("look JSON of {0} bytes is over the {PROFILE_JSON_LIMIT} byte limit")]
    TooLarge(usize),
    #[error("invalid look: {0}")]
    InvalidProfile(#[from] ProfileError),
    #[error("invalid settings: {0}")]
    InvalidSettings(#[from] SettingsError),
}

/// The schema to write for `layers`, the lowest that can hold them: [`PROFILE_SCHEMA`] with a setting of
/// [`DIALS_OF_6`], else [`PROFILE_SCHEMA_SETTINGS`] with any `settings` or a scene of [`SCENES_OF_5`], else
/// [`PROFILE_SCHEMA_SCENE`] with a scene or a layer whose mix mode is not the default, else [`PROFILE_SCHEMA_SPACE`]
/// when a paint key or a mask names a `Space.n`, else [`PROFILE_SCHEMA_PLAIN`].
pub fn schema_for(layers: &[Layer]) -> u32 {
    let needs_6 = |effect: &EffectSpec| match effect {
        EffectSpec::Scene {
            scene, settings, ..
        } => DIALS_OF_6
            .iter()
            .any(|(of, id)| of == scene && settings.has(id)),
        _ => false,
    };
    let needs_5 = |effect: &EffectSpec| {
        effect.settings().is_some_and(|s| !s.is_empty())
            || matches!(effect, EffectSpec::Scene { scene, .. } if SCENES_OF_5.contains(scene))
    };
    if layers.iter().any(|l| needs_6(&l.effect)) {
        PROFILE_SCHEMA
    } else if layers.iter().any(|l| needs_5(&l.effect)) {
        PROFILE_SCHEMA_SETTINGS
    } else if layers
        .iter()
        .any(|l| matches!(l.effect, EffectSpec::Scene { .. }) || !l.blend.is_default())
    {
        PROFILE_SCHEMA_SCENE
    } else if used_keys(layers).iter().any(|k| k.is_space_led()) {
        PROFILE_SCHEMA_SPACE
    } else {
        PROFILE_SCHEMA_PLAIN
    }
}

/// Reads only `schema` first, then the whole file.
fn parse_checked<T: for<'de> Deserialize<'de>>(
    json: &str,
    supported: u32,
) -> Result<T, StoreError> {
    let found = schema_of(json)?;
    if found != supported {
        return Err(StoreError::UnknownSchema { found, supported });
    }
    Ok(serde_json::from_str(json)?)
}

/// Schema 1 to 2: an effect's `color` becomes `colors: [color]` and the Wave's `palette` becomes
/// `colors`, so a stored profile looks as it did. Anything else is left for the parser to judge.
fn migrate_v1(file: &mut serde_json::Value) {
    use serde_json::Value;
    let Some(layers) = file.get_mut("layers").and_then(Value::as_array_mut) else {
        return;
    };
    for effect in layers.iter_mut().filter_map(|l| l.get_mut("effect")) {
        let Some(effect) = effect.as_object_mut() else {
            continue;
        };
        if effect.contains_key("colors") {
            continue;
        }
        if let Some(colors) = effect.remove("palette") {
            effect.insert("colors".into(), colors);
        } else if let Some(color) = effect.remove("color") {
            effect.insert("colors".into(), Value::Array(vec![color]));
        }
    }
    file["schema"] = PROFILE_SCHEMA_PLAIN.into();
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileFile {
    pub schema: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<u8>,
    pub brightness: f32,
    pub layers: Vec<Layer>,
}

impl ProfileFile {
    pub fn from_profile(profile: &Profile) -> Self {
        Self {
            schema: schema_for(&profile.layers),
            name: profile.name.clone(),
            fps: profile.fps,
            brightness: profile.brightness,
            layers: profile.layers.clone(),
        }
    }

    pub fn into_profile(self, id: ProfileId) -> Result<Profile, StoreError> {
        let profile = Profile {
            id,
            name: self.name,
            layers: self.layers,
            fps: self.fps,
            brightness: self.brightness,
        };
        profile.validate()?;
        Ok(profile)
    }

    /// Size limit, schema, parse. Does not validate: [`ProfileFile::into_profile`] does.
    pub fn from_json(json: &str) -> Result<Self, StoreError> {
        if json.len() > PROFILE_JSON_LIMIT {
            return Err(StoreError::TooLarge(json.len()));
        }
        let found = schema_of(json)?;
        if found == 1 {
            let mut value: serde_json::Value = serde_json::from_str(json)?;
            migrate_v1(&mut value);
            return Ok(serde_json::from_value(value)?);
        }
        // 2 to 6 have one shape; 3 to 6 only mark what an older build cannot parse or would drop.
        if !(PROFILE_SCHEMA_PLAIN..=PROFILE_SCHEMA).contains(&found) {
            return Err(StoreError::UnknownSchema {
                found,
                supported: PROFILE_SCHEMA,
            });
        }
        Ok(serde_json::from_str(json)?)
    }

    /// Parse and validate in one step: a stored file (`id` from the file name) or an import (a fresh `id`).
    pub fn parse(id: ProfileId, json: &str) -> Result<Profile, StoreError> {
        Self::from_json(json)?.into_profile(id)
    }

    pub fn to_json(&self) -> Result<String, StoreError> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}

/// `settings.json`: the Settings screen plus which profile is active.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsFile {
    pub schema: u32,
    /// `None` until the first start picks one; an id with no file falls back to the first profile.
    #[serde(default)]
    pub active_profile: Option<ProfileId>,
    #[serde(default)]
    pub settings: Settings,
}

impl Default for SettingsFile {
    fn default() -> Self {
        Self {
            schema: SETTINGS_SCHEMA,
            active_profile: None,
            settings: Settings::default(),
        }
    }
}

impl SettingsFile {
    /// Schema, parse, validate.
    pub fn from_json(json: &str) -> Result<Self, StoreError> {
        let file: Self = parse_checked(json, SETTINGS_SCHEMA)?;
        file.settings.validate()?;
        Ok(file)
    }

    /// [`Self::from_json`] for the file on disk, which may have been edited by hand: an idle time that is not one of
    /// [`IDLE_CHOICES`] takes its default instead of costing the whole file. Also the names of those put back.
    pub fn from_disk(json: &str) -> Result<(Self, Vec<&'static str>), StoreError> {
        let mut file: serde_json::Value = serde_json::from_str(json)?;
        let mut put_back = Vec::new();
        let settings = file.get_mut("settings").and_then(|s| s.as_object_mut());
        if let Some(settings) = settings {
            for field in ["dim_after", "off_after"] {
                let chosen = |v: &serde_json::Value| {
                    let minutes = v.as_u64().and_then(|v| u8::try_from(v).ok());
                    minutes.is_some_and(|v| IDLE_CHOICES.contains(&v))
                };
                if settings.get(field).is_some_and(|v| !chosen(v)) {
                    settings.remove(field);
                    put_back.push(field);
                }
            }
        }
        let read = if put_back.is_empty() {
            Self::from_json(json)?
        } else {
            Self::from_json(&file.to_string())?
        };
        Ok((read, put_back))
    }

    pub fn to_json(&self) -> Result<String, StoreError> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        color::Rgb,
        effect::{BlendMode, Direction, EffectKind, spectrum_palette},
        key::KeyId,
        settings::{OnExit, Theme},
    };

    fn id(s: &str) -> ProfileId {
        ProfileId::new(s).unwrap()
    }

    fn gaming() -> Profile {
        let mut p = Profile::new(id("p1"), "Gaming");
        p.fps = Some(30);
        p.brightness = 0.5;
        p.layers = vec![
            Layer {
                opacity: 0.8,
                mask: Some([KeyId::KeyW, KeyId::KeyA].into()),
                ..Layer::new(EffectSpec::Ripple {
                    colors: vec![Rgb::WHITE],
                    speed: 2.0,
                    settings: Default::default(),
                })
            },
            Layer::new(EffectSpec::Paint {
                keys: [(KeyId::KeyW, Rgb::new(0, 255, 0))].into(),
            }),
            Layer {
                name: "Back".into(),
                ..Layer::new(EffectSpec::Wave {
                    speed: 1.0,
                    direction: Direction::Left,
                    colors: vec![Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)],
                    settings: Default::default(),
                })
            },
        ];
        p
    }

    #[test]
    fn profile_file_roundtrip_has_no_id_and_gets_the_given_one() {
        let p = gaming();
        let json = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(!json.contains("\"id\""), "the file name is the id");
        assert!(json.contains("\"schema\": 2"));
        assert_eq!(ProfileFile::parse(id("p1"), &json).unwrap(), p);
        let other = ProfileFile::parse(id("copy"), &json).unwrap();
        assert_eq!(other.id, id("copy"));
        assert_eq!(other.layers, p.layers);
    }

    #[test]
    fn a_space_segment_key_makes_a_schema_3_file_and_only_then() {
        let schema = |p: &Profile| {
            let json = ProfileFile::from_profile(p).to_json().unwrap();
            serde_json::from_str::<serde_json::Value>(&json).unwrap()["schema"]
                .as_u64()
                .unwrap()
        };
        let mut p = gaming();
        assert_eq!(schema(&p), 2);
        // The whole `Space` key is an old key: still schema 2.
        p.layers[1] = Layer::new(EffectSpec::Paint {
            keys: [(KeyId::Space, Rgb::WHITE)].into(),
        });
        p.layers[0].mask = Some([KeyId::Space].into());
        assert_eq!(schema(&p), 2);
        // A paint key `Space.2`, or a mask naming one, makes it 3.
        p.layers[1] = Layer::new(EffectSpec::Paint {
            keys: [(KeyId::SpaceLed(2), Rgb::WHITE)].into(),
        });
        assert_eq!(schema(&p), 3);
        p.layers[1] = Layer::new(EffectSpec::Paint {
            keys: Default::default(),
        });
        p.layers[0].mask = Some([KeyId::SpaceLed(5)].into());
        assert_eq!(schema(&p), 3);

        // Schema 3 reads back, and so does a schema 2 file that names a segment.
        let json = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(json.contains("\"schema\": 3") && json.contains("\"Space.5\""));
        assert_eq!(ProfileFile::parse(id("p1"), &json).unwrap(), p);
        let as_2 = json.replace("\"schema\": 3", "\"schema\": 2");
        assert_eq!(ProfileFile::parse(id("p1"), &as_2).unwrap(), p);
        // An old file with `Space` loads as it is.
        let old = r##"{ "schema": 2, "name": "Old", "brightness": 1.0, "layers": [
            { "mask": ["Space"], "effect": { "type": "paint", "keys": { "Space": "#ff0000" } } }] }"##;
        let p = ProfileFile::parse(id("old"), old).unwrap();
        assert_eq!(p.layers[0].mask, Some([KeyId::Space].into()));
    }

    #[test]
    fn architecture_example_file_loads() {
        let json = r##"{ "schema": 1, "name": "Gaming", "fps": 30, "brightness": 0.8,
          "layers": [
            { "effect": { "type": "wave", "speed": 1.0, "direction": "right",
                          "palette": ["#ff0000", "#0000ff"] }, "opacity": 1.0 },
            { "effect": { "type": "paint", "keys": { "KeyW": "#00ff00", "KeyA": "#00ff00" } } },
            { "effect": { "type": "ripple", "color": "#ffffff", "speed": 2.0 }, "opacity": 0.8 }
          ] }"##;
        let p = ProfileFile::parse(id("x"), json).unwrap();
        assert_eq!(
            (p.name.as_str(), p.fps, p.layers.len()),
            ("Gaming", Some(30), 3)
        );
        assert!(p.needs_input());
    }

    #[test]
    fn schema_1_files_load_with_the_same_look() {
        let orange = Rgb::new(255, 138, 61);
        let json = r##"{ "schema": 1, "name": "Old", "brightness": 1.0, "layers": [
            { "effect": { "type": "static", "color": "#ff8a3d" } },
            { "effect": { "type": "breathing", "color": "#ff8a3d", "speed": 2.0 } },
            { "effect": { "type": "wave", "speed": 1.5, "direction": "up",
                          "palette": ["#ff0000", "#0000ff"] } },
            { "effect": { "type": "wave" } },
            { "effect": { "type": "spectrum", "speed": 3.0 } },
            { "effect": { "type": "ripple", "color": "#ff8a3d" } },
            { "effect": { "type": "fade", "color": "#ff8a3d", "speed": 0.5 } },
            { "effect": { "type": "paint", "keys": { "KeyW": "#00ff00" } } }
          ] }"##;
        let p = ProfileFile::parse(id("old"), json).unwrap();
        let specs: Vec<_> = p.layers.iter().map(|l| l.effect.clone()).collect();
        assert_eq!(
            specs,
            [
                EffectSpec::Static {
                    colors: vec![orange],
                    direction: Direction::Right,
                    settings: Default::default()
                },
                EffectSpec::Breathing {
                    colors: vec![orange],
                    speed: 2.0,
                    settings: Default::default()
                },
                EffectSpec::Wave {
                    speed: 1.5,
                    direction: Direction::Up,
                    colors: vec![Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)],
                    settings: Default::default()
                },
                EffectSpec::default_for(EffectKind::Wave),
                EffectSpec::Spectrum {
                    speed: 3.0,
                    colors: spectrum_palette(),
                    settings: Default::default()
                },
                EffectSpec::Ripple {
                    colors: vec![orange],
                    speed: 1.0,
                    settings: Default::default()
                },
                EffectSpec::Fade {
                    colors: vec![orange],
                    speed: 0.5,
                    settings: Default::default()
                },
                EffectSpec::Paint {
                    keys: [(KeyId::KeyW, Rgb::new(0, 255, 0))].into()
                },
            ]
        );
        // Saved again, it is a schema 2 file.
        let saved = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(saved.contains("\"schema\": 2") && !saved.contains("\"color\""));
        assert_eq!(ProfileFile::parse(id("old"), &saved).unwrap(), p);
    }

    #[test]
    fn schema_1_with_bad_shape_is_still_a_json_error_and_bad_counts_are_refused() {
        let bad = r#"{"schema":1,"name":"x","brightness":1,"layers":[{"effect":"static"}]}"#;
        assert!(matches!(
            ProfileFile::from_json(bad),
            Err(StoreError::Json(_))
        ));
        let empty = r#"{"schema":2,"name":"x","brightness":1,"layers":[
            {"effect":{"type":"ripple","colors":[]}}]}"#;
        assert!(matches!(
            ProfileFile::parse(id("x"), empty),
            Err(StoreError::InvalidProfile(ProfileError::Layer { .. }))
        ));
    }

    #[test]
    fn a_scene_makes_a_schema_4_file() {
        let mut p = gaming();
        p.layers[1] = Layer::new(EffectSpec::default_for(EffectKind::Scene(
            crate::Scene::Nebula,
        )));
        let file = ProfileFile::from_profile(&p);
        assert_eq!(file.schema, 4);
        assert_eq!(
            ProfileFile::parse(id("p1"), &file.to_json().unwrap()).unwrap(),
            p
        );
        // It wins over the `Space.n` rule: 4 covers both.
        p.layers[0].mask = Some([KeyId::SpaceLed(2)].into());
        assert_eq!(schema_for(&p.layers), 4);
    }

    #[test]
    fn a_mix_mode_is_written_only_when_it_is_not_the_default_and_makes_a_schema_4_file() {
        let mut p = gaming();
        let json = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(json.contains("\"schema\": 2") && !json.contains("\"blend\""));
        assert!(
            ProfileFile::parse(id("p1"), &json)
                .unwrap()
                .layers
                .iter()
                .all(|l| l.blend == BlendMode::Blend)
        );
        for mode in BlendMode::ALL.into_iter().filter(|m| !m.is_default()) {
            p.layers[0].blend = mode;
            let file = ProfileFile::from_profile(&p);
            assert_eq!(file.schema, 4, "{mode:?}");
            let json = file.to_json().unwrap();
            assert!(json.contains("\"blend\""), "{mode:?}");
            assert_eq!(ProfileFile::parse(id("p1"), &json).unwrap(), p);
        }
        p.layers[0].blend = BlendMode::CutOut;
        let json = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(json.contains("\"cut_out\""));
        // A mode this build does not know is a broken file, like an unknown effect.
        let unknown = json.replace("\"cut_out\"", "\"melt\"");
        assert!(matches!(
            ProfileFile::from_json(&unknown),
            Err(StoreError::Json(_))
        ));
    }

    #[test]
    fn a_setting_makes_a_schema_5_file_and_the_default_takes_it_back() {
        let tide = EffectKind::Scene(crate::Scene::Tide);
        let mut p = gaming();
        p.layers[1] = Layer::new(EffectSpec::default_for(tide));
        let plain = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(plain.contains("\"schema\": 4") && !plain.contains("settings"));

        let settings = p.layers[1].effect.settings_mut().unwrap();
        settings.set(tide.dials(), "rest_low", 3.0);
        let file = ProfileFile::from_profile(&p);
        assert_eq!(file.schema, 5);
        let json = file.to_json().unwrap();
        assert!(json.contains("\"rest_low\": 3.0"), "{json}");
        assert_eq!(ProfileFile::parse(id("p1"), &json).unwrap(), p);
        // A value out of range is refused, not clamped.
        let out = json.replace("\"rest_low\": 3.0", "\"rest_low\": 11.0");
        assert!(matches!(
            ProfileFile::parse(id("p1"), &out),
            Err(StoreError::InvalidProfile(_))
        ));

        let settings = p.layers[1].effect.settings_mut().unwrap();
        settings.set(tide.dials(), "rest_low", 0.0);
        assert_eq!(ProfileFile::from_profile(&p).to_json().unwrap(), plain);
    }

    /// 1.2.0 reads schema 5 and refuses a setting it does not know: the look would be set aside as broken.
    #[test]
    fn a_setting_added_after_1_2_0_makes_a_schema_6_file_and_no_other_does() {
        let kind = EffectKind::Scene(crate::Scene::Sparks);
        let mut p = gaming();
        p.layers[1] = Layer::new(EffectSpec::default_for(kind));
        let mut set = |id: &str, value: f32| {
            let settings = p.layers[1].effect.settings_mut().unwrap();
            settings.set(kind.dials(), id, value);
            schema_for(&p.layers)
        };
        assert_eq!(set("tail", 50.0), 5);
        assert_eq!(set("held", 10.0), 6);
        assert_eq!(set("tail", 100.0), 6);
        assert_eq!(set("held", 100.0), 4);
        set("held", 0.0);
        let json = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(json.contains("\"schema\": 6") && json.contains("\"held\": 0.0"));
        assert_eq!(ProfileFile::parse(id("p1"), &json).unwrap(), p);
    }

    #[test]
    fn newer_schema_is_not_a_parse_error() {
        assert!(matches!(
            ProfileFile::from_json(r#"{"schema": 7, "name": "x"}"#),
            Err(StoreError::UnknownSchema {
                found: 7,
                supported: 6
            })
        ));
        // A newer file may have changed shape: still a schema error, so the daemon keeps it.
        assert!(matches!(
            ProfileFile::from_json(r#"{"schema": 99, "layers": "changed-shape"}"#),
            Err(StoreError::UnknownSchema { found: 99, .. })
        ));
        assert!(matches!(
            SettingsFile::from_json(r#"{"schema": 7, "settings": 3}"#),
            Err(StoreError::UnknownSchema { found: 7, .. })
        ));
    }

    #[test]
    fn corrupt_files_are_json_errors() {
        for bad in ["", "{", "{}", r#"{"schema":"1"}"#, "[]"] {
            assert!(
                matches!(ProfileFile::from_json(bad), Err(StoreError::Json(_))),
                "{bad:?}"
            );
            assert!(
                matches!(SettingsFile::from_json(bad), Err(StoreError::Json(_))),
                "{bad:?}"
            );
        }
        // Right schema, wrong shape.
        assert!(matches!(
            ProfileFile::from_json(
                r#"{"schema":1,"name":"x","brightness":1,"layers":[{"effect":{"type":"laser"}}]}"#
            ),
            Err(StoreError::Json(_))
        ));
    }

    #[test]
    fn invalid_content_is_refused_by_into_profile() {
        let mut file = ProfileFile::from_profile(&gaming());
        file.fps = Some(17);
        let json = file.to_json().unwrap();
        // Parses (a hand-edited file), but is not accepted.
        assert!(ProfileFile::from_json(&json).is_ok());
        assert!(matches!(
            ProfileFile::parse(id("p1"), &json),
            Err(StoreError::InvalidProfile(ProfileError::Fps(17)))
        ));
    }

    #[test]
    fn oversized_json_is_refused_before_parsing() {
        let json = format!(
            r#"{{"schema":1,"pad":"{}"}}"#,
            "x".repeat(PROFILE_JSON_LIMIT)
        );
        assert!(matches!(
            ProfileFile::from_json(&json),
            Err(StoreError::TooLarge(n)) if n == json.len()
        ));
    }

    #[test]
    fn the_largest_valid_profile_fits_the_limits() {
        use crate::{
            effect::{MAX_LAYERS, MAX_MASK_KEYS, MAX_PAINT_KEYS},
            ipc::{MAX_FRAME, Request, write_frame},
        };
        let paint = EffectSpec::Paint {
            keys: (0..MAX_PAINT_KEYS as u16)
                .map(|i| (KeyId::Grid(i), Rgb::new(255, 255, 255)))
                .collect(),
        };
        let mut p = Profile::new(id("big"), "n".repeat(64));
        p.layers = (0..MAX_LAYERS)
            .map(|_| Layer {
                name: "n".repeat(64),
                mask: Some((0..MAX_MASK_KEYS as u16).map(KeyId::Grid).collect()),
                ..Layer::new(paint.clone())
            })
            .collect();
        p.validate().unwrap();
        let json = ProfileFile::from_profile(&p).to_json().unwrap();
        assert!(json.len() < PROFILE_JSON_LIMIT, "{} bytes", json.len());
        assert!(ProfileFile::parse(id("big"), &json).is_ok());
        // Over IPC: as a draft, and as an import (JSON text inside JSON).
        for req in [Request::PreviewProfile(p), Request::ImportProfile { json }] {
            let mut out = Vec::new();
            write_frame(&mut out, &req).unwrap();
            assert!(out.len() < MAX_FRAME as usize);
        }
    }

    #[test]
    fn settings_file_roundtrip_and_defaults() {
        let mut f = SettingsFile::default();
        assert_eq!(SettingsFile::from_json(&f.to_json().unwrap()).unwrap(), f);
        f.active_profile = Some(id("p1"));
        f.settings.theme = Theme::Light;
        f.settings.on_exit = OnExit::Keep;
        f.settings.fps_cap = 60;
        assert_eq!(SettingsFile::from_json(&f.to_json().unwrap()).unwrap(), f);
        // Only the schema: everything else defaults.
        assert_eq!(
            SettingsFile::from_json(r#"{"schema":1}"#).unwrap(),
            SettingsFile::default()
        );
    }

    #[test]
    fn a_wrong_idle_time_from_disk_takes_its_default_and_no_other_value_does() {
        for bad in ["7", "300", "-1", "\"10\"", "null"] {
            let json = format!(
                r#"{{"schema":1,"settings":{{"dim_after":{bad},"off_after":30,"fps_cap":60}}}}"#
            );
            let (file, put_back) = SettingsFile::from_disk(&json).unwrap();
            assert_eq!(put_back, ["dim_after"], "{bad}");
            let s = file.settings;
            assert_eq!((s.dim_after, s.off_after, s.fps_cap), (5, 30, 60), "{bad}");
        }
        assert!(matches!(
            SettingsFile::from_disk(r#"{"schema":1,"settings":{"dim_after":7,"fps_cap":17}}"#),
            Err(StoreError::InvalidSettings(SettingsError::FpsCap(17)))
        ));
        assert!(matches!(
            SettingsFile::from_disk(r#"{"schema":7,"settings":{"dim_after":7}}"#),
            Err(StoreError::UnknownSchema { found: 7, .. })
        ));
    }

    #[test]
    fn settings_file_with_bad_values_is_invalid() {
        assert!(matches!(
            SettingsFile::from_json(r#"{"schema":1,"settings":{"fps_cap":17}}"#),
            Err(StoreError::InvalidSettings(SettingsError::FpsCap(17)))
        ));
        assert!(matches!(
            SettingsFile::from_json(r#"{"schema":1,"active_profile":"../x"}"#),
            Err(StoreError::Json(_))
        ));
    }
}
