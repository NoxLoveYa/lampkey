//! Presets: ready-made lighting that users browse, add, save and share (`docs/PRESETS.md`).
//!
//! A preset file is a [`ProfileFile`] (schema 2) plus three fields: `kind`, `meta` and `layout`.
//! Builds that predate presets ignore those fields, so they import any preset as a plain profile;
//! a file without `kind` is a plain profile file and loads as a profile preset with no metadata.
//! One parser reads both: [`Preset::parse`].
//!
//! A preset is data only: values are checked with the profile limits (`Profile::validate`,
//! `Layer::validate`) plus the limits below, and a preset that fails is rejected whole. The
//! mapping of painted keys to another keyboard is in [`crate::preset_map`] (re-exported here as
//! [`resolve`] and [`apply_map`]); the online index is in [`crate::preset_index`].

use std::{collections::BTreeSet, fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    effect::{EffectKind, EffectSpec, Layer, MAX_NAME_CHARS},
    key::KeyId,
    profile::{PROFILE_JSON_LIMIT, Profile, ProfileError, ProfileId},
    profile_file::{ProfileFile, StoreError, schema_for},
    scene::Scene,
    text::{is_invisible, valid_text},
};

pub use crate::preset_builtin::{BUILTIN_LIMIT, builtin, builtin_added};
pub use crate::preset_map::{KeyMap, MapError, Resolution, ResolveOptions, apply_map, resolve};
pub use crate::preset_motion::{Motion, motion};
pub use crate::preset_share::{
    LOGIN_LINK_LIMIT, SHARE_FORM_URL, ShareLink, for_sharing, hidden_text, is_reserved_author,
    same_look, share_link,
};

/// Largest preset file the app downloads (the index entry's `size` may lower it).
pub const ONLINE_PRESET_LIMIT: usize = 64 * 1024;
pub const MAX_AUTHOR_CHARS: usize = 64;
pub const MAX_DESCRIPTION_CHARS: usize = 280;
pub const MAX_TAGS: usize = 8;
pub const MAX_TAG_CHARS: usize = 24;
/// `meta.app` is shown in "Needs Lampkey X", so it is short and plain.
pub const MAX_APP_CHARS: usize = 32;
pub const MAX_SLUG_CHARS: usize = 48;
pub const MAX_LAYOUT_ID_CHARS: usize = 64;

/// What a preset holds. Also the folder name in the repo (`presets/profile/`, `presets/effect/`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A whole layer stack.
    Profile,
    /// One layer.
    Effect,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Profile, Kind::Effect];

    /// `profile` or `effect`: the JSON value, the id prefix and the folder name.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Profile => "profile",
            Kind::Effect => "effect",
        }
    }
}

/// Information about a preset for people. Unknown fields of a newer build are ignored.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// At most [`MAX_AUTHOR_CHARS`] characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// Plain text, at most [`MAX_DESCRIPTION_CHARS`] characters; line breaks allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// At most [`MAX_TAGS`] tags of `[a-z0-9-]{1,24}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The Lampkey version that wrote the file. Informational only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

impl Meta {
    pub fn validate(&self) -> Result<(), PresetError> {
        if let Some(author) = &self.author
            && !valid_text(author, 1, MAX_AUTHOR_CHARS)
        {
            return Err(PresetError::Author);
        }
        if let Some(text) = &self.description
            && !(text.chars().count() <= MAX_DESCRIPTION_CHARS
                && !text
                    .chars()
                    .any(|c| (c.is_control() && c != '\n') || is_invisible(c)))
        {
            return Err(PresetError::Description);
        }
        if self.tags.len() > MAX_TAGS {
            return Err(PresetError::TooManyTags(self.tags.len()));
        }
        if let Some(tag) = self.tags.iter().find(|t| !valid_slug(t, MAX_TAG_CHARS)) {
            return Err(PresetError::Tag(
                tag.chars().take(MAX_TAG_CHARS + 1).collect(),
            ));
        }
        if let Some(app) = &self.app
            && !valid_app(app)
        {
            return Err(PresetError::App);
        }
        Ok(())
    }
}

/// The keyboard layout a preset's Paint keys and masks were made on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutRef {
    /// A layout id (`wooting/60he-ansi`, `generic-6x21`); see [`valid_layout_id`].
    pub id: String,
    /// For display when the id is unknown to this build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl LayoutRef {
    fn validate(&self) -> Result<(), PresetError> {
        if !valid_layout_id(&self.id) {
            return Err(PresetError::LayoutId(self.id.chars().take(16).collect()));
        }
        if let Some(name) = &self.name
            && !valid_text(name, 1, MAX_NAME_CHARS)
        {
            return Err(PresetError::LayoutName);
        }
        Ok(())
    }
}

/// `<kind>/<slug>`: the preset's id in the index and its path under `presets/`. The slug is
/// `[a-z0-9-]{1,48}` and equals the file name without `.json`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PresetId {
    kind: Kind,
    slug: String,
}

/// Orders like the text `<kind>/<slug>` (`effect/…` before `profile/…`), as a folder listing does.
impl Ord for PresetId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.kind.as_str(), &self.slug).cmp(&(other.kind.as_str(), &other.slug))
    }
}

impl PartialOrd for PresetId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "a preset id is `profile/<slug>` or `effect/<slug>`, the slug of 1 to 48 characters of a-z, 0-9 and '-', got {0:?}"
)]
pub struct PresetIdError(String);

impl PresetId {
    pub fn new(kind: Kind, slug: impl Into<String>) -> Result<Self, PresetIdError> {
        let slug = slug.into();
        if valid_slug(&slug, MAX_SLUG_CHARS) {
            Ok(Self { kind, slug })
        } else {
            Err(PresetIdError(slug.chars().take(16).collect()))
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }
}

impl fmt::Display for PresetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.kind.as_str(), self.slug)
    }
}

impl FromStr for PresetId {
    type Err = PresetIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (kind, slug) = s
            .split_once('/')
            .ok_or_else(|| PresetIdError(s.chars().take(16).collect()))?;
        let kind = Kind::ALL
            .into_iter()
            .find(|k| k.as_str() == kind)
            .ok_or_else(|| PresetIdError(s.chars().take(16).collect()))?;
        Self::new(kind, slug)
    }
}

impl Serialize for PresetId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PresetId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// Why a preset was refused. The messages are plain words for the first error found.
#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    #[error("the file is {size} bytes, over the {limit} byte limit")]
    TooLarge { size: usize, limit: usize },
    #[error("not a valid preset file: {0}")]
    Json(#[from] serde_json::Error),
    /// A newer `schema`, or an effect type this build does not know. Listed greyed, never added.
    #[error("this preset needs a newer Lampkey{}", .app.as_deref().map(|a| format!(" ({a})")).unwrap_or_default())]
    Newer { app: Option<String> },
    #[error(
        "the name must have 1 to {} characters and no control characters",
        crate::effect::MAX_NAME_CHARS
    )]
    Name,
    #[error("a preset has at least one layer")]
    NoLayers,
    #[error("an effect preset has exactly one layer, got {0}")]
    EffectLayers(usize),
    #[error("not an effect preset")]
    NotAnEffect,
    #[error("the author is blank, over {MAX_AUTHOR_CHARS} characters or has control characters")]
    Author,
    #[error("the description is over {MAX_DESCRIPTION_CHARS} characters or has control characters")]
    Description,
    /// Only for sharing: see [`is_reserved_author`].
    #[error("the author \"Lampkey\" is kept for the presets that come with the app")]
    ReservedAuthor,
    /// Only for sharing: see [`for_sharing`].
    #[error("every layer is switched off or has no strength, so there is nothing to share")]
    NothingShown,
    /// Only for sharing: see [`hidden_text`].
    #[error("the {0} holds a character that cannot be seen (U+{1:04X}): take it out")]
    HiddenText(&'static str, u32),
    #[error("a preset has at most {MAX_TAGS} tags, got {0}")]
    TooManyTags(usize),
    #[error("the tag {0:?} must be 1 to {MAX_TAG_CHARS} characters of a-z, 0-9 and '-'")]
    Tag(String),
    #[error(
        "the app version must be 1 to {MAX_APP_CHARS} characters of letters, digits, '.', '+' and '-'"
    )]
    App,
    #[error(
        "{0:?} is not a layout id: use a-z, 0-9, '-' and '/', at most {MAX_LAYOUT_ID_CHARS} characters"
    )]
    LayoutId(String),
    #[error(
        "the layout name must have 1 to {} characters and no control characters",
        crate::effect::MAX_NAME_CHARS
    )]
    LayoutName,
    #[error("this preset paints or masks keys, so it must name the layout it was made on")]
    LayoutMissing,
    #[error("this preset paints and masks no keys, so it must not name a layout")]
    LayoutUnused,
    #[error("{0}")]
    Profile(ProfileError),
    #[error("{0}")]
    Store(StoreError),
}

impl From<ProfileError> for PresetError {
    fn from(e: ProfileError) -> Self {
        match e {
            ProfileError::Name => PresetError::Name,
            e => PresetError::Profile(e),
        }
    }
}

/// A preset in memory: the profile file's content plus [`Kind`], [`Meta`] and [`LayoutRef`].
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub kind: Kind,
    pub name: String,
    pub meta: Meta,
    /// The layout of the Paint keys and masks. `None`: nothing to map (see [`Preset::validate_for_sharing`]).
    pub layout: Option<LayoutRef>,
    /// Always `None` for an effect preset (an import drops it).
    pub fps: Option<u8>,
    pub brightness: f32,
    /// Top layer first, as a profile. An effect preset has exactly one.
    pub layers: Vec<Layer>,
}

/// The fields a plain profile file lacks. All optional, so a plain profile file reads as a profile preset.
#[derive(Deserialize)]
struct Extras {
    #[serde(default)]
    kind: Option<Kind>,
    #[serde(default)]
    meta: Meta,
    #[serde(default)]
    layout: Option<LayoutRef>,
}

/// The preset file as written: the field order of `docs/PRESETS.md` §2.
#[derive(Serialize)]
struct FileOut<'a> {
    schema: u32,
    kind: Kind,
    name: &'a str,
    meta: &'a Meta,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<&'a LayoutRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fps: Option<u8>,
    brightness: f32,
    layers: &'a [Layer],
}

impl Preset {
    /// A profile preset from a profile (its id is dropped). `layout` is kept only when the profile
    /// paints or masks keys, so the result passes [`Preset::validate_for_sharing`] when the rest is valid.
    pub fn from_profile(profile: &Profile, meta: Meta, layout: Option<LayoutRef>) -> Self {
        let mut preset = Self {
            kind: Kind::Profile,
            name: profile.name.clone(),
            meta,
            layout,
            fps: profile.fps,
            brightness: profile.brightness,
            layers: profile.layers.clone(),
        };
        preset.drop_unused_layout();
        preset
    }

    /// An effect preset from one layer (kept as it is: name, opacity, mask). See [`Preset::from_profile`] for `layout`.
    pub fn from_layer(
        layer: &Layer,
        name: impl Into<String>,
        meta: Meta,
        layout: Option<LayoutRef>,
    ) -> Self {
        let mut preset = Self {
            kind: Kind::Effect,
            name: name.into(),
            meta,
            layout,
            fps: None,
            brightness: 1.0,
            layers: vec![layer.clone()],
        };
        preset.drop_unused_layout();
        preset
    }

    fn drop_unused_layout(&mut self) {
        if self.used_keys().is_empty() {
            self.layout = None;
        }
    }

    /// Size limit, schema, parse and [`Preset::validate`] in one step.
    ///
    /// `limit` is [`PROFILE_JSON_LIMIT`] for a local file and [`ONLINE_PRESET_LIMIT`] (or the index
    /// entry's `size`, if lower) for a download; it is checked before parsing and never raised above
    /// [`PROFILE_JSON_LIMIT`]. A schema 1 file is migrated, as for a profile.
    ///
    /// A `schema` above [`crate::profile_file::PROFILE_SCHEMA`], or an effect `type` this build does not know, gives
    /// [`PresetError::Newer`] with `meta.app` (when it is plain text), not a parse error.
    pub fn parse(json: &str, limit: usize) -> Result<Self, PresetError> {
        let limit = limit.min(PROFILE_JSON_LIMIT);
        if json.len() > limit {
            return Err(PresetError::TooLarge {
                size: json.len(),
                limit,
            });
        }
        let file = match ProfileFile::from_json(json) {
            Ok(file) => file,
            Err(StoreError::UnknownSchema { .. }) => return Err(newer(json)),
            Err(StoreError::Json(_)) if has_newer_content(json) => return Err(newer(json)),
            Err(StoreError::Json(e)) => return Err(PresetError::Json(e)),
            Err(e) => return Err(PresetError::Store(e)),
        };
        let extras: Extras = serde_json::from_str(json)?;
        let mut preset = Self {
            kind: extras.kind.unwrap_or(Kind::Profile),
            name: file.name,
            meta: extras.meta,
            layout: extras.layout,
            fps: file.fps,
            brightness: file.brightness,
            layers: file.layers,
        };
        // An effect preset has no fps (the layer plays at the target's); drop it before it is checked.
        if preset.kind == Kind::Effect {
            preset.fps = None;
        }
        preset.validate()?;
        Ok(preset)
    }

    /// The preset file (pretty JSON), which is also a valid profile file. Does not validate.
    pub fn to_json(&self) -> Result<String, PresetError> {
        let out = FileOut {
            schema: schema_for(&self.layers),
            kind: self.kind,
            name: &self.name,
            meta: &self.meta,
            layout: self.layout.as_ref(),
            fps: self.fps,
            brightness: self.brightness,
            layers: &self.layers,
        };
        Ok(serde_json::to_string_pretty(&out)?)
    }

    /// What an import accepts: every profile and layer limit, at least one layer, exactly one for an
    /// effect preset, the meta limits, and a well-formed `layout` when present.
    ///
    /// A missing `layout` on a preset with painted keys is accepted: an old profile export has none.
    /// Such a preset never maps ([`Preset::needs_mapping`]). [`Preset::validate_for_sharing`] is stricter.
    pub fn validate(&self) -> Result<(), PresetError> {
        self.profile(placeholder_id()).validate()?;
        if self.layers.is_empty() {
            return Err(PresetError::NoLayers);
        }
        if self.kind == Kind::Effect && self.layers.len() != 1 {
            return Err(PresetError::EffectLayers(self.layers.len()));
        }
        self.meta.validate()?;
        if let Some(layout) = &self.layout {
            layout.validate()?;
        }
        Ok(())
    }

    /// [`Preset::validate`] plus the rule for files that get shared (Save, Export, the `presets/`
    /// check): `layout` is present exactly when the preset paints or masks keys.
    pub fn validate_for_sharing(&self) -> Result<(), PresetError> {
        self.validate()?;
        match (self.used_keys().is_empty(), &self.layout) {
            (false, None) => Err(PresetError::LayoutMissing),
            (true, Some(_)) => Err(PresetError::LayoutUnused),
            _ => Ok(()),
        }
    }

    /// Paint keys and mask keys of all layers (enabled or not): the keys that name a place on a keyboard.
    pub fn used_keys(&self) -> BTreeSet<KeyId> {
        used_keys(&self.layers)
    }

    /// True when the preset has a layout and names keys: only then can a target keyboard lack some
    /// (compare [`Preset::used_keys`] with the target layout, or call [`resolve`]).
    pub fn needs_mapping(&self) -> bool {
        self.layout.is_some() && !self.used_keys().is_empty()
    }

    /// Still, moves or reacts to typing: see [`motion`].
    pub fn motion(&self) -> Motion {
        motion(&self.layers)
    }

    /// The effect type of an effect preset (`wave`, `paint`, ...), as the index lists it.
    pub fn effect_type(&self) -> Option<&'static str> {
        match (self.kind, self.layers.as_slice()) {
            (Kind::Effect, [layer]) => Some(effect_type_name(layer.effect.kind())),
            _ => None,
        }
    }

    /// As a profile with the given id (a fresh one for an import). Does not validate. An effect
    /// preset becomes a profile of its one layer.
    pub fn profile(&self, id: ProfileId) -> Profile {
        Profile {
            id,
            name: self.name.clone(),
            layers: self.layers.clone(),
            fps: self.fps,
            brightness: self.brightness,
        }
    }

    /// [`Preset::profile`], validated. Use it after mapping, when `layers` hold the target's keys.
    pub fn into_profile(self, id: ProfileId) -> Result<Profile, PresetError> {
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

    /// The plain profile file (no `kind`, `meta` or `layout`): the JSON for `ImportProfile` once the
    /// layers are mapped to the target keyboard.
    pub fn to_profile_file(&self) -> ProfileFile {
        ProfileFile {
            schema: schema_for(&self.layers),
            name: self.name.clone(),
            fps: self.fps,
            brightness: self.brightness,
            layers: self.layers.clone(),
        }
    }

    /// The one layer of an effect preset.
    pub fn into_layer(self) -> Result<Layer, PresetError> {
        match (self.kind, <[Layer; 1]>::try_from(self.layers)) {
            (Kind::Effect, Ok([layer])) => Ok(layer),
            _ => Err(PresetError::NotAnEffect),
        }
    }
}

/// An id for the profile view of a preset that is only read or checked, never stored.
pub(crate) fn placeholder_id() -> ProfileId {
    ProfileId::new("preset").expect("a fixed valid id")
}

/// Paint keys and mask keys of `layers`.
pub fn used_keys(layers: &[Layer]) -> BTreeSet<KeyId> {
    let mut keys = BTreeSet::new();
    for layer in layers {
        if let EffectSpec::Paint { keys: paint } = &layer.effect {
            keys.extend(paint.keys().copied());
        }
        keys.extend(layer.mask.iter().flatten().copied());
    }
    keys
}

/// A layout id: 1 to [`MAX_LAYOUT_ID_CHARS`] characters of `a-z 0-9 -`, in one or more `/`-separated
/// parts that are not empty. Covers `wooting/60he-ansi` and `generic-6x21`, never a path.
pub fn valid_layout_id(id: &str) -> bool {
    id.len() <= MAX_LAYOUT_ID_CHARS
        && id.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// `[a-z0-9-]{1,max}`: slugs and tags.
pub(crate) fn valid_slug(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_app(app: &str) -> bool {
    (1..=MAX_APP_CHARS).contains(&app.len())
        && app
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
}

/// The JSON type name of an effect kind (`wave`, `paint`, ...), as in `"effect": { "type": ... }`.
fn effect_type_name(kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::Static => "static",
        EffectKind::Paint => "paint",
        EffectKind::Breathing => "breathing",
        EffectKind::Wave => "wave",
        EffectKind::Spectrum => "spectrum",
        EffectKind::Ripple => "ripple",
        EffectKind::Fade => "fade",
        EffectKind::Scene(_) => "scene",
    }
}

/// The effect of that JSON type name, when this build has it. `None` for `scene`: the type alone does not say which.
pub fn effect_kind_of_type(name: &str) -> Option<EffectKind> {
    EffectKind::ALL
        .into_iter()
        .find(|&k| effect_type_name(k) == name)
}

/// True when this build has an effect of that JSON type name.
pub fn is_known_effect_type(name: &str) -> bool {
    name == "scene" || effect_kind_of_type(name).is_some()
}

/// A file with a layer effect `type`, a scene, or a Paint or mask key name, that this build lacks:
/// written by a newer Lampkey.
fn has_newer_content(json: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return false;
    };
    let unknown_key = |name: &str| name.parse::<KeyId>().is_err();
    value
        .get("layers")
        .and_then(|l| l.as_array())
        .into_iter()
        .flatten()
        .any(|layer| {
            let unknown_type = layer
                .pointer("/effect/type")
                .and_then(|t| t.as_str())
                .is_some_and(|t| !is_known_effect_type(t));
            let unknown_paint = layer
                .pointer("/effect/keys")
                .and_then(|k| k.as_object())
                .is_some_and(|keys| keys.keys().any(|k| unknown_key(k)));
            let unknown_mask = layer
                .get("mask")
                .and_then(|m| m.as_array())
                .is_some_and(|mask| mask.iter().filter_map(|k| k.as_str()).any(unknown_key));
            let unknown_scene = layer
                .pointer("/effect/scene")
                .is_some_and(|s| Scene::deserialize(s).is_err());
            unknown_type || unknown_scene || unknown_paint || unknown_mask
        })
}

fn newer(json: &str) -> PresetError {
    let app = serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|v| Some(v.pointer("/meta/app")?.as_str()?.to_owned()))
        .filter(|a| valid_app(a));
    PresetError::Newer { app }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        color::Rgb,
        effect::{Direction, MAX_LAYERS, MAX_PAINT_KEYS},
    };

    fn id(s: &str) -> ProfileId {
        ProfileId::new(s).unwrap()
    }

    fn paint(keys: &[(KeyId, Rgb)]) -> Layer {
        Layer::new(EffectSpec::Paint {
            keys: keys.iter().copied().collect(),
        })
    }

    fn static_layer() -> Layer {
        Layer::new(EffectSpec::solid(Rgb::new(11, 20, 48)))
    }

    fn meta() -> Meta {
        Meta {
            author: Some("rr".into()),
            description: Some("Escape in red.".into()),
            tags: vec!["gaming".into()],
            app: Some("0.4.0".into()),
        }
    }

    fn layout() -> LayoutRef {
        LayoutRef {
            id: "wooting/60he-ansi".into(),
            name: Some("Wooting 60HE (ANSI)".into()),
        }
    }

    /// The example of `docs/PRESETS.md` §2.
    fn tactical() -> Preset {
        Preset {
            kind: Kind::Profile,
            name: "Tactical WASD".into(),
            meta: meta(),
            layout: Some(layout()),
            fps: None,
            brightness: 1.0,
            layers: vec![
                paint(&[
                    (KeyId::Escape, Rgb::new(255, 59, 59)),
                    (KeyId::KeyW, Rgb::WHITE),
                ]),
                static_layer(),
            ],
        }
    }

    fn ripple() -> Preset {
        Preset::from_layer(
            &Layer::new(EffectSpec::Ripple {
                colors: vec![Rgb::new(255, 210, 63), Rgb::new(255, 59, 31)],
                speed: 1.2,
                settings: Default::default(),
            }),
            "Ember ripple",
            Meta::default(),
            None,
        )
    }

    #[test]
    fn file_has_the_documented_shape_and_round_trips() {
        let p = tactical();
        let json = p.to_json().unwrap();
        // schema, kind, name, meta, layout, brightness, layers: the order of PRESETS.md §2.
        let at = |s: &str| {
            json.find(s)
                .unwrap_or_else(|| panic!("{s} missing in {json}"))
        };
        assert!(at("\"schema\": 2") < at("\"kind\": \"profile\""));
        assert!(at("\"kind\"") < at("\"name\"") && at("\"name\"") < at("\"meta\""));
        assert!(at("\"meta\"") < at("\"layout\"") && at("\"layout\"") < at("\"brightness\""));
        assert!(at("\"brightness\"") < at("\"layers\""));
        assert!(!json.contains("\"fps\""));
        assert_eq!(Preset::parse(&json, PROFILE_JSON_LIMIT).unwrap(), p);
        p.validate_for_sharing().unwrap();
    }

    #[test]
    fn spec_example_parses() {
        let json = r##"{
          "schema": 2, "kind": "profile", "name": "Tactical WASD",
          "meta": { "author": "rr", "description": "Escape in red, 1 to 5 in yellow, movement in white.",
                    "tags": ["gaming"], "app": "0.4.0" },
          "layout": { "id": "wooting/60he-ansi", "name": "Wooting 60HE (ANSI)" },
          "brightness": 1.0,
          "layers": [
            { "name": "Per-key paint", "effect": { "type": "paint", "keys": { "Escape": "#ff3b3b", "KeyW": "#ffffff" } } },
            { "name": "Static color", "effect": { "type": "static", "colors": ["#0b1430"] } }
          ] }"##;
        let p = Preset::parse(json, ONLINE_PRESET_LIMIT).unwrap();
        assert_eq!(p.kind, Kind::Profile);
        assert_eq!(p.meta.tags, ["gaming"]);
        assert_eq!(p.layers.len(), 2);
        assert_eq!(p.used_keys(), [KeyId::Escape, KeyId::KeyW].into());
        assert!(p.needs_mapping());
        p.validate_for_sharing().unwrap();
    }

    #[test]
    fn a_preset_file_still_loads_as_a_profile_in_the_profile_parser() {
        for p in [tactical(), ripple()] {
            let json = p.to_json().unwrap();
            let profile = ProfileFile::parse(id("imp"), &json).unwrap();
            assert_eq!(profile.name, p.name);
            assert_eq!(profile.layers, p.layers);
        }
    }

    #[test]
    fn old_profile_export_imports_as_a_profile_preset() {
        let mut profile = Profile::new(id("old"), "Gaming");
        profile.fps = Some(30);
        profile.brightness = 0.5;
        profile.layers = vec![
            paint(&[(KeyId::KeyW, Rgb::WHITE)]),
            Layer::new(EffectSpec::default_for(EffectKind::Wave)),
        ];
        let export = ProfileFile::from_profile(&profile).to_json().unwrap();
        assert!(!export.contains("\"kind\""));
        let p = Preset::parse(&export, PROFILE_JSON_LIMIT).unwrap();
        assert_eq!(p.kind, Kind::Profile);
        assert_eq!(p.meta, Meta::default());
        assert_eq!(p.layout, None);
        assert_eq!(p.fps, Some(30));
        // It paints keys but has no layout: it imports, and never maps.
        assert!(!p.needs_mapping());
        assert!(matches!(
            p.validate_for_sharing(),
            Err(PresetError::LayoutMissing)
        ));
        assert_eq!(p.into_profile(id("old")).unwrap(), profile);
    }

    #[test]
    fn schema_1_export_migrates() {
        let json = r##"{ "schema": 1, "name": "Old", "brightness": 1.0, "layers": [
            { "effect": { "type": "ripple", "color": "#ff8a3d" } } ] }"##;
        let p = Preset::parse(json, PROFILE_JSON_LIMIT).unwrap();
        assert_eq!(
            p.layers[0].effect.colors(),
            Some(&[Rgb::new(255, 138, 61)][..])
        );
    }

    #[test]
    fn effect_preset_round_trips_and_has_one_layer() {
        let p = ripple();
        assert_eq!(p.effect_type(), Some("ripple"));
        assert_eq!(tactical().effect_type(), None);
        let json = p.to_json().unwrap();
        assert!(json.contains("\"kind\": \"effect\"") && !json.contains("\"layout\""));
        assert_eq!(Preset::parse(&json, PROFILE_JSON_LIMIT).unwrap(), p);
        p.validate_for_sharing().unwrap();

        let mut two = p.clone();
        two.layers.push(static_layer());
        assert!(matches!(two.validate(), Err(PresetError::EffectLayers(2))));
        let mut none = p.clone();
        none.layers.clear();
        assert!(matches!(none.validate(), Err(PresetError::NoLayers)));
        let mut empty_profile = tactical();
        empty_profile.layers.clear();
        assert!(matches!(
            empty_profile.validate(),
            Err(PresetError::NoLayers)
        ));
    }

    #[test]
    fn an_effect_preset_import_drops_fps() {
        let mut p = ripple();
        p.fps = Some(30);
        let json = p.to_json().unwrap();
        assert!(json.contains("\"fps\": 30"));
        let back = Preset::parse(&json, PROFILE_JSON_LIMIT).unwrap();
        assert_eq!(back.fps, None);
        // The fps is dropped before it is checked: a value no profile accepts does not refuse the file.
        let odd = json.replace("\"fps\": 30", "\"fps\": 17");
        assert_eq!(Preset::parse(&odd, PROFILE_JSON_LIMIT).unwrap().fps, None);
        // A profile preset still refuses it.
        let mut profile = tactical();
        profile.fps = Some(17);
        assert!(matches!(
            Preset::parse(&profile.to_json().unwrap(), PROFILE_JSON_LIMIT),
            Err(PresetError::Profile(ProfileError::Fps(17)))
        ));
    }

    #[test]
    fn a_pure_effect_preset_needs_no_mapping_and_no_layout() {
        let p = ripple();
        assert!(p.used_keys().is_empty());
        assert!(!p.needs_mapping());
        // A layout on a keyless preset is refused for sharing, and dropped by the constructors.
        let mut with = p.clone();
        with.layout = Some(layout());
        with.validate().unwrap();
        assert!(matches!(
            with.validate_for_sharing(),
            Err(PresetError::LayoutUnused)
        ));
        let again = Preset::from_layer(&p.layers[0], "x", Meta::default(), Some(layout()));
        assert_eq!(again.layout, None);
    }

    #[test]
    fn a_single_paint_layer_is_an_effect_preset_with_a_layout() {
        let layer = paint(&[(KeyId::KeyW, Rgb::WHITE)]);
        let p = Preset::from_layer(&layer, "WASD", Meta::default(), Some(layout()));
        assert_eq!(p.kind, Kind::Effect);
        assert_eq!(p.layout, Some(layout()));
        assert!(p.needs_mapping());
        p.validate_for_sharing().unwrap();
        assert_eq!(p.effect_type(), Some("paint"));
        assert_eq!(p.clone().into_layer().unwrap(), layer);
        let json = p.to_json().unwrap();
        assert_eq!(Preset::parse(&json, PROFILE_JSON_LIMIT).unwrap(), p);
        // The layer is not a whole profile.
        assert!(matches!(
            tactical().into_layer(),
            Err(PresetError::NotAnEffect)
        ));
    }

    #[test]
    fn used_keys_are_paint_keys_and_masks_of_every_layer() {
        let mut masked = ripple().layers.remove(0);
        masked.mask = Some([KeyId::Space, KeyId::KeyA].into());
        let mut hidden = paint(&[(KeyId::Escape, Rgb::WHITE)]);
        hidden.enabled = false;
        let mut p = tactical();
        p.layers = vec![masked, hidden, paint(&[(KeyId::KeyA, Rgb::BLACK)])];
        assert_eq!(
            p.used_keys(),
            [KeyId::Escape, KeyId::KeyA, KeyId::Space].into()
        );
        // A non-paint effect without a mask names no key.
        assert!(used_keys(&[static_layer()]).is_empty());
    }

    #[test]
    fn size_limit_is_checked_before_parsing() {
        let json = tactical().to_json().unwrap();
        assert!(Preset::parse(&json, json.len()).is_ok());
        assert!(matches!(
            Preset::parse(&json, json.len() - 1),
            Err(PresetError::TooLarge { size, limit }) if size == json.len() && limit == json.len() - 1
        ));
        // Not even JSON, but too large: the size error comes first.
        let junk = "x".repeat(ONLINE_PRESET_LIMIT + 1);
        assert!(matches!(
            Preset::parse(&junk, ONLINE_PRESET_LIMIT),
            Err(PresetError::TooLarge { .. })
        ));
        // A limit above the local one is cut to it.
        let junk = "x".repeat(PROFILE_JSON_LIMIT + 1);
        assert!(matches!(
            Preset::parse(&junk, usize::MAX),
            Err(PresetError::TooLarge { limit, .. }) if limit == PROFILE_JSON_LIMIT
        ));
    }

    #[test]
    fn the_largest_valid_preset_fits_the_local_limit_but_not_the_online_one() {
        let big = Layer {
            name: "n".repeat(64),
            mask: Some((0..256u16).map(KeyId::Grid).collect()),
            ..Layer::new(EffectSpec::Paint {
                keys: (0..MAX_PAINT_KEYS as u16)
                    .map(|i| (KeyId::Grid(i), Rgb::WHITE))
                    .collect(),
            })
        };
        let mut p = tactical();
        p.name = "n".repeat(64);
        p.layers = vec![big; MAX_LAYERS];
        p.layout = Some(LayoutRef {
            id: "generic-16x16".into(),
            name: Some("n".repeat(64)),
        });
        p.meta.description = Some("d".repeat(MAX_DESCRIPTION_CHARS));
        p.validate_for_sharing().unwrap();
        let json = p.to_json().unwrap();
        assert!(
            Preset::parse(&json, PROFILE_JSON_LIMIT).is_ok(),
            "{} bytes",
            json.len()
        );
        assert!(matches!(
            Preset::parse(&json, ONLINE_PRESET_LIMIT),
            Err(PresetError::TooLarge { .. })
        ));
    }

    #[test]
    fn profile_limits_apply() {
        let bad = |edit: &dyn Fn(&mut Preset)| {
            let mut p = tactical();
            edit(&mut p);
            p.validate().unwrap_err()
        };
        assert!(matches!(bad(&|p| p.name = "  ".into()), PresetError::Name));
        assert!(matches!(
            bad(&|p| p.name = "n".repeat(65)),
            PresetError::Name
        ));
        assert!(matches!(
            bad(&|p| p.fps = Some(17)),
            PresetError::Profile(ProfileError::Fps(17))
        ));
        assert!(matches!(
            bad(&|p| p.brightness = 1.5),
            PresetError::Profile(ProfileError::Brightness(_))
        ));
        assert!(matches!(
            bad(&|p| p.layers = vec![static_layer(); MAX_LAYERS + 1]),
            PresetError::Profile(ProfileError::TooManyLayers(_))
        ));
        assert!(matches!(
            bad(&|p| p.layers = vec![Layer::new(EffectSpec::Ripple {
                colors: vec![],
                speed: 1.0,
                settings: Default::default()
            })]),
            PresetError::Profile(ProfileError::Layer { index: 0, .. })
        ));
        assert!(matches!(
            bad(&|p| p.layers[0] = paint(
                &(0..=MAX_PAINT_KEYS as u16)
                    .map(|i| (KeyId::Grid(i), Rgb::WHITE))
                    .collect::<Vec<_>>()
            )),
            PresetError::Profile(ProfileError::Layer { index: 0, .. })
        ));
        // The error says it in words.
        assert_eq!(
            bad(&|p| p.fps = Some(17)).to_string(),
            "fps 17 is not one of 15, 30, 60"
        );
    }

    #[test]
    fn meta_limits() {
        let bad = |edit: &dyn Fn(&mut Meta)| {
            let mut p = tactical();
            edit(&mut p.meta);
            p.validate().unwrap_err()
        };
        let ok = |edit: &dyn Fn(&mut Meta)| {
            let mut p = tactical();
            edit(&mut p.meta);
            p.validate().unwrap();
        };
        ok(&|m| m.author = Some("a".repeat(64)));
        assert!(matches!(
            bad(&|m| m.author = Some("a".repeat(65))),
            PresetError::Author
        ));
        assert!(matches!(
            bad(&|m| m.author = Some("a\u{7}".into())),
            PresetError::Author
        ));
        for blank in ["", "  "] {
            assert!(
                matches!(bad(&|m| m.author = Some(blank.into())), PresetError::Author),
                "{blank:?}"
            );
        }
        // Characters that flip the text direction would disguise a name, author or description.
        for c in [
            '\u{200E}', '\u{200F}', '\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}',
        ] {
            let text = format!("Aurora{c}lmth.exe");
            assert!(
                matches!(bad(&|m| m.author = Some(text.clone())), PresetError::Author),
                "{c:?}"
            );
            assert!(
                matches!(
                    bad(&|m| m.description = Some(text.clone())),
                    PresetError::Description
                ),
                "{c:?}"
            );
            let mut p = tactical();
            p.name = text.clone();
            assert!(matches!(p.validate(), Err(PresetError::Name)), "{c:?}");
            p.name = "x".into();
            p.layout = Some(LayoutRef {
                id: "x/y".into(),
                name: Some(text),
            });
            assert!(
                matches!(p.validate(), Err(PresetError::LayoutName)),
                "{c:?}"
            );
        }
        ok(&|m| m.description = Some("é".repeat(280)));
        ok(&|m| m.description = Some("two\nlines".into()));
        ok(&|m| m.description = Some("עברית and العربية stay: no marks".into()));
        assert!(matches!(
            bad(&|m| m.description = Some("d".repeat(281))),
            PresetError::Description
        ));
        assert!(matches!(
            bad(&|m| m.description = Some("tab\there".into())),
            PresetError::Description
        ));
        ok(&|m| m.tags = (0..8).map(|i| format!("t{i}")).collect());
        assert!(matches!(
            bad(&|m| m.tags = (0..9).map(|i| format!("t{i}")).collect()),
            PresetError::TooManyTags(9)
        ));
        for tag in ["", "Gaming", "a b", "a_b", &"a".repeat(25), "é"] {
            assert!(
                matches!(bad(&|m| m.tags = vec![tag.into()]), PresetError::Tag(_)),
                "{tag:?}"
            );
        }
        ok(&|m| m.tags = vec!["a".repeat(24), "0-9".into()]);
        for app in ["", "0.6 beta", &"1".repeat(33)] {
            assert!(
                matches!(bad(&|m| m.app = Some(app.into())), PresetError::App),
                "{app:?}"
            );
        }
        ok(&|m| m.app = Some("0.6.0-rc.1+3".into()));
    }

    #[test]
    fn layout_ref_limits_and_ids() {
        for good in [
            "wooting/60he-ansi",
            "wooting/two-he-iso",
            "generic-6x21",
            "a",
        ] {
            assert!(valid_layout_id(good), "{good}");
        }
        for bad in [
            "",
            "/",
            "a//b",
            "/a",
            "a/",
            "../x",
            "a\\b",
            "A",
            "a b",
            "a.json",
            &"a".repeat(65),
        ] {
            assert!(!valid_layout_id(bad), "{bad:?}");
        }
        let mut p = tactical();
        p.layout = Some(LayoutRef {
            id: "../etc".into(),
            name: None,
        });
        assert!(matches!(p.validate(), Err(PresetError::LayoutId(_))));
        p.layout = Some(LayoutRef {
            id: "x/y".into(),
            name: Some("\n".into()),
        });
        assert!(matches!(p.validate(), Err(PresetError::LayoutName)));
        // The name is optional.
        p.layout = Some(LayoutRef {
            id: "x/y".into(),
            name: None,
        });
        p.validate_for_sharing().unwrap();
    }

    #[test]
    fn newer_files_are_marked_not_broken() {
        let schema5 =
            r#"{"schema":6,"kind":"profile","name":"x","meta":{"app":"0.9.1"},"layers":"changed"}"#;
        assert!(matches!(
            Preset::parse(schema5, ONLINE_PRESET_LIMIT),
            Err(PresetError::Newer { app: Some(a) }) if a == "0.9.1"
        ));
        let unknown_type = r##"{"schema":2,"name":"x","meta":{"app":"0.7.0"},"brightness":1,"layers":[
            {"effect":{"type":"static","colors":["#000000"]}},
            {"effect":{"type":"plasma","colors":["#000000"]}}]}"##;
        let err = Preset::parse(unknown_type, ONLINE_PRESET_LIMIT).unwrap_err();
        assert!(matches!(err, PresetError::Newer { app: Some(ref a) } if a == "0.7.0"));
        assert_eq!(err.to_string(), "this preset needs a newer Lampkey (0.7.0)");
        let unknown_scene = r##"{"schema":4,"name":"x","meta":{"app":"0.8.0"},"brightness":1,"layers":[
            {"effect":{"type":"scene","scene":"no_such_scene","colors":["#000000"]}}]}"##;
        assert!(matches!(
            Preset::parse(unknown_scene, ONLINE_PRESET_LIMIT),
            Err(PresetError::Newer { app: Some(a) }) if a == "0.8.0"
        ));
        // A `meta.app` that is not plain text is not repeated.
        let weird = r#"{"schema":9,"meta":{"app":"<b>x</b>"}}"#;
        assert!(matches!(
            Preset::parse(weird, ONLINE_PRESET_LIMIT),
            Err(PresetError::Newer { app: None })
        ));
        // A key name this build lacks (a newer build knows more keys) is "newer" too, in Paint and in a mask.
        let unknown_key = r##"{"schema":2,"name":"x","meta":{"app":"0.9.0"},"layout":{"id":"wooting/80he-iso"},
            "brightness":1,"layers":[{"effect":{"type":"paint","keys":{"Lang1":"#ffffff"}}}]}"##;
        let unknown_mask = r##"{"schema":2,"name":"x","meta":{"app":"0.9.0"},"layout":{"id":"wooting/80he-iso"},
            "brightness":1,"layers":[{"mask":["KeyW","Lang1"],"effect":{"type":"static","colors":["#ffffff"]}}]}"##;
        for json in [unknown_key, unknown_mask] {
            assert!(matches!(
                Preset::parse(json, ONLINE_PRESET_LIMIT),
                Err(PresetError::Newer { app: Some(a) }) if a == "0.9.0"
            ));
        }
        // Known keys with a different mistake stay plain errors.
        let bad_color = r##"{"schema":2,"name":"x","brightness":1,"layers":[{"effect":{"type":"paint","keys":{"KeyW":"red"}}}]}"##;
        assert!(matches!(
            Preset::parse(bad_color, ONLINE_PRESET_LIMIT),
            Err(PresetError::Json(_))
        ));
        // A broken known effect is still a plain error.
        let broken = r#"{"schema":2,"name":"x","brightness":1,"layers":[{"effect":{"type":"static","colors":"red"}}]}"#;
        assert!(matches!(
            Preset::parse(broken, ONLINE_PRESET_LIMIT),
            Err(PresetError::Json(_))
        ));
    }

    #[test]
    fn corrupt_files_are_errors() {
        for bad in ["", "{", "[]", "{}", r#"{"schema":"2"}"#] {
            assert!(
                matches!(
                    Preset::parse(bad, ONLINE_PRESET_LIMIT),
                    Err(PresetError::Json(_))
                ),
                "{bad:?}"
            );
        }
        let kind = r#"{"schema":2,"kind":"theme","name":"x","brightness":1,"layers":[]}"#;
        assert!(matches!(
            Preset::parse(kind, ONLINE_PRESET_LIMIT),
            Err(PresetError::Json(_))
        ));
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let mut v: serde_json::Value =
            serde_json::from_str(&tactical().to_json().unwrap()).unwrap();
        v["license"] = "CC0-1.0".into();
        v["meta"]["extra"] = 1.into();
        v["layout"]["extra"] = 1.into();
        let p = Preset::parse(&v.to_string(), ONLINE_PRESET_LIMIT).unwrap();
        assert_eq!(p, tactical());
    }

    #[test]
    fn conversions_to_profiles() {
        let p = tactical();
        let profile = p.profile(id("p1"));
        assert_eq!(profile.layers, p.layers);
        assert_eq!(profile.name, "Tactical WASD");
        // `from_profile` and `into_profile` are inverse (layout kept: it paints keys).
        assert_eq!(Preset::from_profile(&profile, meta(), Some(layout())), p);
        assert_eq!(p.clone().into_profile(id("p1")).unwrap(), profile);
        // The plain file has none of the preset fields.
        let json = p.to_profile_file().to_json().unwrap();
        assert!(!json.contains("kind") && !json.contains("meta") && !json.contains("layout"));
        // An effect preset can be previewed or kept as a one-layer profile.
        let e = ripple().into_profile(id("e")).unwrap();
        assert_eq!((e.layers.len(), e.fps, e.brightness), (1, None, 1.0));
        // A mapped preset that went over a limit is refused.
        let mut over = tactical();
        over.layers[1].opacity = 2.0;
        assert!(over.into_profile(id("x")).is_err());
    }

    #[test]
    fn from_profile_drops_a_layout_nobody_needs() {
        let profile = Profile::new(id("p"), "Calm");
        let p = Preset::from_profile(&profile, Meta::default(), Some(layout()));
        assert_eq!(p.layout, None);
        p.validate_for_sharing().unwrap();
    }

    #[test]
    fn preset_ids() {
        let pid: PresetId = "profile/tactical-wasd".parse().unwrap();
        assert_eq!((pid.kind(), pid.slug()), (Kind::Profile, "tactical-wasd"));
        assert_eq!(pid.to_string(), "profile/tactical-wasd");
        assert_eq!(
            serde_json::to_string(&pid).unwrap(),
            "\"profile/tactical-wasd\""
        );
        assert_eq!(
            serde_json::from_str::<PresetId>("\"effect/a1\"").unwrap(),
            PresetId::new(Kind::Effect, "a1").unwrap()
        );
        assert!(PresetId::new(Kind::Effect, "a".repeat(48)).is_ok());
        for bad in [
            "tactical",
            "profile/",
            "profile/Up",
            "profile/a/b",
            "theme/a",
            "profile/a_b",
            "profile/../x",
        ] {
            assert!(bad.parse::<PresetId>().is_err(), "{bad:?}");
        }
        assert!(PresetId::new(Kind::Effect, "a".repeat(49)).is_err());
        assert!(serde_json::from_str::<PresetId>("\"x\"").is_err());
    }

    #[test]
    fn known_effect_types_follow_the_effect_kinds() {
        for kind in EffectKind::ALL {
            let json = serde_json::to_value(EffectSpec::default_for(kind)).unwrap();
            assert_eq!(json["type"], effect_type_name(kind));
            assert!(is_known_effect_type(effect_type_name(kind)));
        }
        assert!(!is_known_effect_type("plasma"));
        assert!(is_known_effect_type("scene"));
    }

    #[test]
    fn direction_keeps_its_value_through_a_preset() {
        let layer = Layer::new(EffectSpec::Wave {
            speed: 0.5,
            direction: Direction::Up,
            colors: vec![Rgb::WHITE, Rgb::BLACK],
            settings: Default::default(),
        });
        let p = Preset::from_layer(&layer, "Up", Meta::default(), None);
        let back = Preset::parse(&p.to_json().unwrap(), PROFILE_JSON_LIMIT).unwrap();
        assert_eq!(back.layers[0], layer);
    }
}
