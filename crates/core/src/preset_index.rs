//! The online preset index (`presets/index.json`) and the check of a downloaded file against its
//! entry (`docs/PRESETS.md` §3). CI writes the index with [`IndexEntry::new`]; the GUI reads it with
//! [`Index::parse`] and checks each download with [`IndexEntry::check_download`].
//!
//! The index lists enough to draw the list without downloading any file: name, tags, how many keys
//! need mapping, a thumbnail (`frame`) and the colours. Everything in it is untrusted text from the
//! network: sizes, formats and counts are checked before anything is shown.

use std::{collections::BTreeSet, fmt::Write as _};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    color::Rgb,
    effect::{MAX_COLORS, MAX_LAYERS, MAX_NAME_CHARS},
    index_file::{is_lower_hex, schema_of, valid_date, valid_timestamp},
    key::KeyId,
    preset::{
        Kind, Meta, Motion, ONLINE_PRESET_LIMIT, Preset, PresetError, PresetId,
        is_known_effect_type, placeholder_id, valid_layout_id,
    },
    profile_file::{PROFILE_SCHEMA, schema_for},
    text::valid_text,
};

/// The layout of the `frame` of a preset that names none, here and in the window (`docs/PRESETS.md` §3): part of the
/// format of the published index.
pub const REFERENCE_LAYOUT: &str = "wooting/two-he-iso";
/// `schema` of `index.json`. A newer index is refused whole (the GUI keeps the cached one).
pub const INDEX_SCHEMA: u32 = 1;
/// Largest `index.json` the app reads, checked before parsing.
pub const INDEX_LIMIT: usize = 1024 * 1024;
pub const MAX_INDEX_ENTRIES: usize = 2048;
/// Keys per `frame` (a 32 x 32 generic grid is the biggest layout).
pub const MAX_FRAME_KEYS: usize = 1024;
/// Distinct Paint and mask keys per entry: no preset names more keys than a layout has.
pub const MAX_ENTRY_KEYS: usize = 1024;
/// Largest JSON of one entry (compact), so a few big presets cannot push the index over [`INDEX_LIMIT`].
pub const MAX_ENTRY_JSON: usize = 16 * 1024;
const MAX_EFFECT_TYPE_CHARS: usize = 24;

/// `index.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub schema: u32,
    /// UTC time of the run that wrote it, `2026-12-20T10:12:00Z`.
    pub generated: String,
    /// The commit whose `presets/` folder the entries describe: 40 lower-case hex digits. Files are
    /// fetched from that commit, so they cannot change between index and file.
    pub commit: String,
    /// Sorted by id.
    pub presets: Vec<IndexEntry>,
}

/// One preset of the index: what the list shows, and what a download must match.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: PresetId,
    /// Equals the kind of `id`.
    pub kind: Kind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Profile preset: how many layers (1 to 16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<usize>,
    /// Effect preset: the effect type (`wave`, `paint`, ...). May be one this build does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<String>,
    /// The preset's layout id. Present exactly when `keys` is not empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    /// Paint and mask keys, without repeats, in `KeyId` order. Absent when there are none: the list
    /// shows "N keys to map" without a download.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<KeyId>,
    /// `schema` of the preset file. Above `PROFILE_SCHEMA`: "Needs Lampkey X".
    pub schema: u32,
    /// `meta.app` of the preset file (not in the spec's example; the list needs it for "Needs Lampkey X").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Bytes of the file, 1 to 64 KiB.
    pub size: usize,
    /// SHA-256 of the file, 64 lower-case hex digits.
    pub sha256: String,
    /// The colours of the profile strip (at most 16), for the row.
    pub colors: Vec<Rgb>,
    /// `rrggbb` per key of the source layout (`wooting/two-he-iso` without a layout), in layout key
    /// order, at most [`MAX_FRAME_KEYS`] keys: see [`IndexEntry::frame_colors`].
    pub frame: String,
    /// The day the preset was added, `2026-12-20`, for "New first". Absent in an index written before it was listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<String>,
    /// Still, moves or reacts to typing. Absent like `added`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<Motion>,
}

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("the index is {size} bytes, over the {limit} byte limit")]
    TooLarge { size: usize, limit: usize },
    #[error("the index is not valid JSON for this build: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the index has schema {found}, this build reads {INDEX_SCHEMA}")]
    UnknownSchema { found: u32 },
    #[error("`generated` must look like 2026-12-20T10:12:00Z")]
    Generated,
    #[error("`commit` must be 40 lower-case hex digits")]
    Commit,
    #[error("the index lists {0} presets, over the limit of {MAX_INDEX_ENTRIES}")]
    TooManyEntries(usize),
    #[error("the preset {0} is listed twice")]
    DuplicateId(String),
    #[error("preset {id}: {problem}")]
    Entry {
        id: String,
        #[source]
        problem: EntryError,
    },
}

/// Why an index entry is refused: the first problem found, in plain words.
#[derive(Debug, thiserror::Error)]
pub enum EntryError {
    #[error("`kind` is {kind:?} but the id says {id:?}")]
    KindMismatch { kind: Kind, id: Kind },
    #[error("the name must have 1 to 64 characters and no control characters")]
    Name,
    #[error("{0}")]
    Meta(#[from] PresetError),
    #[error("a profile preset lists its layers (1 to {MAX_LAYERS}) and no effect")]
    Layers,
    #[error(
        "an effect preset lists its effect type ({MAX_EFFECT_TYPE_CHARS} characters of a-z, 0-9, '_') and no layers"
    )]
    Effect,
    #[error("`layout` must be a layout id, and present exactly when there are keys")]
    Layout,
    #[error("`keys` has more than {MAX_ENTRY_KEYS} keys or repeats a key")]
    Keys,
    #[error("`schema` must be 1 or more")]
    Schema,
    #[error("`size` must be 1 to {ONLINE_PRESET_LIMIT} bytes")]
    Size,
    #[error("`sha256` must be 64 lower-case hex digits")]
    Sha256,
    #[error("`colors` has more than {MAX_COLORS} colors")]
    Colors,
    #[error("`frame` must be 1 to {MAX_FRAME_KEYS} keys of 6 lower-case hex digits")]
    Frame,
    #[error("`added` must look like 2026-12-20")]
    Added,
    #[error("the entry is over {MAX_ENTRY_JSON} bytes of JSON")]
    TooBig,
}

/// Why a download was refused. The GUI shows one message for all of them ("This preset is
/// damaged. Try again later.") and keeps nothing, except [`PresetError::Newer`], which is a
/// state of its own.
#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("the file is {size} bytes, over the limit of {limit}")]
    TooLarge { size: usize, limit: usize },
    #[error("the file does not match its SHA-256")]
    Hash,
    #[error("the file is not text")]
    NotText,
    /// The file has the listed hash, but the list says something else of it than it says itself.
    #[error("the file does not match what the index says of it")]
    Listing,
    #[error("the file is {found:?} but the index says {expected:?}")]
    KindMismatch { expected: Kind, found: Kind },
    #[error("{0}")]
    Preset(#[from] PresetError),
}

impl Index {
    /// An index with the entries sorted by id (so the same presets always give the same file).
    pub fn new(generated: String, commit: String, mut presets: Vec<IndexEntry>) -> Self {
        presets.sort_by(|a, b| a.id.cmp(&b.id));
        Self {
            schema: INDEX_SCHEMA,
            generated,
            commit,
            presets,
        }
    }

    /// [`Index::parse_counting`] without the count.
    pub fn parse(json: &str) -> Result<Self, IndexError> {
        Self::parse_counting(json).map(|(index, _)| index)
    }

    /// Size limit (before parsing), schema, header, entry count, then every entry alone: an entry
    /// this build cannot read (a newer build's key or kind) or that fails [`IndexEntry::check`] is
    /// left out, and the second value counts them (for a log line). A bad header, too many entries
    /// or a repeated id refuse the whole index.
    pub fn parse_counting(json: &str) -> Result<(Self, usize), IndexError> {
        if json.len() > INDEX_LIMIT {
            return Err(IndexError::TooLarge {
                size: json.len(),
                limit: INDEX_LIMIT,
            });
        }
        let schema = schema_of(json)?;
        if schema != INDEX_SCHEMA {
            return Err(IndexError::UnknownSchema { found: schema });
        }
        #[derive(Deserialize)]
        struct Raw {
            schema: u32,
            generated: String,
            commit: String,
            presets: Vec<serde_json::Value>,
        }
        let raw: Raw = serde_json::from_str(json)?;
        if raw.presets.len() > MAX_INDEX_ENTRIES {
            return Err(IndexError::TooManyEntries(raw.presets.len()));
        }
        let total = raw.presets.len();
        let presets: Vec<IndexEntry> = raw
            .presets
            .into_iter()
            .filter_map(|value| {
                let entry: IndexEntry = serde_json::from_value(value).ok()?;
                entry.check().ok()?;
                Some(entry)
            })
            .collect();
        let skipped = total - presets.len();
        let index = Self {
            schema: raw.schema,
            generated: raw.generated,
            commit: raw.commit,
            presets,
        };
        index.validate()?;
        Ok((index, skipped))
    }

    /// Compact JSON: one entry's `frame` and `keys` would make the pretty form several times larger,
    /// and the app refuses an index over [`INDEX_LIMIT`].
    pub fn to_json(&self) -> Result<String, IndexError> {
        Ok(serde_json::to_string(self)?)
    }

    /// Header formats, the entry count, unique ids and [`IndexEntry::check`] of every entry.
    pub fn validate(&self) -> Result<(), IndexError> {
        if self.schema != INDEX_SCHEMA {
            return Err(IndexError::UnknownSchema { found: self.schema });
        }
        if !valid_timestamp(&self.generated) {
            return Err(IndexError::Generated);
        }
        if !is_lower_hex(&self.commit, 40) {
            return Err(IndexError::Commit);
        }
        if self.presets.len() > MAX_INDEX_ENTRIES {
            return Err(IndexError::TooManyEntries(self.presets.len()));
        }
        let mut seen = BTreeSet::new();
        for entry in &self.presets {
            if !seen.insert(&entry.id) {
                return Err(IndexError::DuplicateId(entry.id.to_string()));
            }
            entry.check().map_err(|problem| IndexError::Entry {
                id: entry.id.to_string(),
                problem,
            })?;
        }
        Ok(())
    }

    pub fn find(&self, id: &PresetId) -> Option<&IndexEntry> {
        self.presets.iter().find(|e| &e.id == id)
    }

    /// True when both list the same presets: `generated` and `commit` are not compared, so CI can
    /// skip a bot commit when only they would change.
    pub fn same_presets(&self, other: &Index) -> bool {
        self.schema == other.schema && self.presets == other.presets
    }
}

impl IndexEntry {
    /// The entry for a preset file, as CI writes it. `file` is the file's bytes (size and hash come
    /// from them, so they match what a download will see); `frame` holds one colour per key of the
    /// preset's layout (of `wooting/two-he-iso` without one), in layout key order. The result passes
    /// [`IndexEntry::check`], or the first problem is returned. `added` is left empty: the files do not say.
    ///
    /// `schema` is written as [`schema_for`] the preset's layers (2, 3 when a key is `Space.n`, 4 with a scene or a
    /// mix mode, 5 with settings, 6 with one added after 1.2.0): CI refuses files of any other schema.
    pub fn new(
        id: PresetId,
        preset: &Preset,
        file: &[u8],
        frame: &[Rgb],
    ) -> Result<Self, EntryError> {
        let entry = Self {
            size: file.len(),
            sha256: sha256_hex(file),
            frame: frame_hex(frame),
            ..Self::says(id, preset)
        };
        entry.check()?;
        Ok(entry)
    }

    /// What a preset says of itself: every field of its entry that is read from it. `size`, `sha256` and `frame` are
    /// left empty, and `added`, which no file says.
    fn says(id: PresetId, preset: &Preset) -> Self {
        let keys: Vec<KeyId> = preset.used_keys().into_iter().collect();
        Self {
            id,
            kind: preset.kind,
            name: preset.name.clone(),
            author: preset.meta.author.clone(),
            description: preset.meta.description.clone(),
            tags: preset.meta.tags.clone(),
            layers: (preset.kind == Kind::Profile).then_some(preset.layers.len()),
            effect: preset.effect_type().map(str::to_owned),
            layout: preset
                .layout
                .as_ref()
                .filter(|_| !keys.is_empty())
                .map(|l| l.id.clone()),
            keys,
            schema: schema_for(&preset.layers),
            app: preset.meta.app.clone(),
            size: 0,
            sha256: String::new(),
            colors: preset.profile(placeholder_id()).summary().colors,
            frame: String::new(),
            added: None,
            motion: Some(preset.motion()),
        }
    }

    /// Whether this entry lists `preset` as it is. The list is shown before the file is here, so a list that says
    /// something else would have a person choose one thing and get another. `frame` is not compared: it is a picture
    /// the renderer of the run that wrote the list made, and another version of Lampkey may draw other colours. An
    /// index from before `motion` does not say it.
    fn lists(&self, preset: &Preset) -> bool {
        let mut listed = Self {
            size: 0,
            sha256: String::new(),
            frame: String::new(),
            added: None,
            ..self.clone()
        };
        listed.keys.sort_unstable();
        let mut says = Self::says(self.id.clone(), preset);
        says.motion = says.motion.filter(|_| listed.motion.is_some());
        listed == says
    }

    /// Format and limit checks of every field; the first problem is returned.
    pub fn check(&self) -> Result<(), EntryError> {
        if self.id.kind() != self.kind {
            return Err(EntryError::KindMismatch {
                kind: self.kind,
                id: self.id.kind(),
            });
        }
        if !valid_text(&self.name, 1, MAX_NAME_CHARS) {
            return Err(EntryError::Name);
        }
        Meta {
            author: self.author.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            app: self.app.clone(),
        }
        .validate()?;
        match (self.kind, self.layers, &self.effect) {
            (Kind::Profile, Some(n), None) if (1..=MAX_LAYERS).contains(&n) => {}
            (Kind::Profile, ..) => return Err(EntryError::Layers),
            (Kind::Effect, None, Some(t))
                if (1..=MAX_EFFECT_TYPE_CHARS).contains(&t.len())
                    && t.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') => {}
            (Kind::Effect, ..) => return Err(EntryError::Effect),
        }
        if self.keys.len() > MAX_ENTRY_KEYS
            || self.keys.iter().collect::<BTreeSet<_>>().len() != self.keys.len()
        {
            return Err(EntryError::Keys);
        }
        match &self.layout {
            Some(id) if valid_layout_id(id) && !self.keys.is_empty() => {}
            None if self.keys.is_empty() => {}
            _ => return Err(EntryError::Layout),
        }
        if self.schema == 0 {
            return Err(EntryError::Schema);
        }
        if !(1..=ONLINE_PRESET_LIMIT).contains(&self.size) {
            return Err(EntryError::Size);
        }
        if !is_lower_hex(&self.sha256, 64) {
            return Err(EntryError::Sha256);
        }
        if self.colors.len() > MAX_COLORS {
            return Err(EntryError::Colors);
        }
        let digits = self.frame.len();
        if digits == 0
            || !digits.is_multiple_of(6)
            || digits > 6 * MAX_FRAME_KEYS
            || !is_lower_hex(&self.frame, digits)
        {
            return Err(EntryError::Frame);
        }
        if self.added.as_deref().is_some_and(|d| !valid_date(d)) {
            return Err(EntryError::Added);
        }
        // The fields above bound it near 20 KiB; the cap keeps 2048 entries under `INDEX_LIMIT`
        // in practice and stops one preset from filling the index.
        match serde_json::to_string(self) {
            Ok(json) if json.len() <= MAX_ENTRY_JSON => Ok(()),
            _ => Err(EntryError::TooBig),
        }
    }

    /// True when this build cannot add the preset: its file has a newer `schema`, or an effect type
    /// this build lacks. Listed greyed, "Needs Lampkey `app`". (A profile preset with a newer
    /// effect type inside is caught by the download: [`PresetError::Newer`].)
    pub fn needs_newer_app(&self) -> bool {
        self.schema > PROFILE_SCHEMA
            || self
                .effect
                .as_deref()
                .is_some_and(|t| !is_known_effect_type(t))
    }

    /// The thumbnail colours, one per key of the source layout. Empty when `frame` is malformed.
    pub fn frame_colors(&self) -> Vec<Rgb> {
        frame_colors(&self.frame)
    }

    /// The download check: size (at most the lower of `size` and 64 KiB, before anything else, and then exactly
    /// `size`), then SHA-256, then [`Preset::parse`] and [`Preset::validate_for_sharing`]; the kind and every other
    /// field the file itself says must be the entry's. Nothing is trusted before it passes; on any error keep
    /// nothing.
    pub fn check_download(&self, bytes: &[u8]) -> Result<Preset, DownloadError> {
        let limit = self.size.min(ONLINE_PRESET_LIMIT);
        if bytes.len() > limit {
            return Err(DownloadError::TooLarge {
                size: bytes.len(),
                limit,
            });
        }
        if bytes.len() != self.size {
            return Err(DownloadError::Listing);
        }
        if sha256_hex(bytes) != self.sha256 {
            return Err(DownloadError::Hash);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| DownloadError::NotText)?;
        let preset = Preset::parse(text, limit)?;
        preset.validate_for_sharing()?;
        if preset.kind != self.kind {
            return Err(DownloadError::KindMismatch {
                expected: self.kind,
                found: preset.kind,
            });
        }
        if !self.lists(&preset) {
            return Err(DownloadError::Listing);
        }
        Ok(preset)
    }
}

/// SHA-256 as 64 lower-case hex digits.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// `rrggbb` per colour, no separator: the `frame` field.
pub fn frame_hex(colors: &[Rgb]) -> String {
    let mut out = String::with_capacity(colors.len() * 6);
    for c in colors {
        let _ = write!(out, "{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    }
    out
}

/// Inverse of [`frame_hex`]; empty for text that is not whole `rrggbb` groups of lower-case hex.
pub fn frame_colors(frame: &str) -> Vec<Rgb> {
    if !frame.len().is_multiple_of(6) || !is_lower_hex(frame, frame.len()) {
        return Vec::new();
    }
    let byte = |s: &str| u8::from_str_radix(s, 16).unwrap_or(0);
    (0..frame.len() / 6)
        .map(|i| {
            let px = &frame[i * 6..i * 6 + 6];
            Rgb::new(byte(&px[0..2]), byte(&px[2..4]), byte(&px[4..6]))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        effect::{EffectSpec, Layer},
        preset::{LayoutRef, Meta, used_keys},
    };

    const COMMIT: &str = "9f3c0000000000000000000000000000000000a1";
    const WHEN: &str = "2026-12-20T10:12:00Z";

    fn tactical() -> Preset {
        Preset {
            kind: Kind::Profile,
            name: "Tactical WASD".into(),
            meta: Meta {
                author: Some("rr".into()),
                description: Some("Escape in red.".into()),
                tags: vec!["gaming".into()],
                app: Some("0.4.0".into()),
            },
            layout: Some(LayoutRef {
                id: "wooting/60he-ansi".into(),
                name: None,
            }),
            fps: None,
            brightness: 1.0,
            layers: vec![
                Layer::new(EffectSpec::Paint {
                    keys: [
                        (KeyId::Escape, Rgb::new(255, 59, 59)),
                        (KeyId::KeyW, Rgb::WHITE),
                        (KeyId::Digit1, Rgb::new(255, 210, 63)),
                    ]
                    .into(),
                }),
                Layer::new(EffectSpec::solid(Rgb::new(11, 20, 48))),
            ],
        }
    }

    fn ripple() -> Preset {
        Preset::from_layer(
            &Layer::new(EffectSpec::default_for(crate::EffectKind::Ripple)),
            "Ember",
            Meta::default(),
            None,
        )
    }

    fn pid(s: &str) -> PresetId {
        s.parse().unwrap()
    }

    /// A preset's file as CI sees it, and its entry.
    fn entry_of(id: &str, preset: &Preset) -> (IndexEntry, Vec<u8>) {
        let file = preset.to_json().unwrap().into_bytes();
        let frame: Vec<Rgb> = (0..61).map(|i| Rgb::new(i, 0, 255 - i)).collect();
        (
            IndexEntry::new(pid(id), preset, &file, &frame).unwrap(),
            file,
        )
    }

    fn index(entries: Vec<IndexEntry>) -> Index {
        Index::new(WHEN.into(), COMMIT.into(), entries)
    }

    #[test]
    fn entry_of_a_profile_preset() {
        let p = tactical();
        let (e, file) = entry_of("profile/tactical-wasd", &p);
        assert_eq!(e.kind, Kind::Profile);
        assert_eq!((e.layers, e.effect.as_deref()), (Some(2), None));
        assert_eq!(e.layout.as_deref(), Some("wooting/60he-ansi"));
        assert_eq!(e.keys, [KeyId::Escape, KeyId::Digit1, KeyId::KeyW]);
        assert_eq!((e.schema, e.size), (2, file.len()));
        assert_eq!(e.app.as_deref(), Some("0.4.0"));
        assert_eq!(e.sha256, sha256_hex(&file));
        assert_eq!(e.colors.len(), 3, "two painted colours and the static one");
        assert_eq!(e.frame_colors().len(), 61);
        assert_eq!(e.frame_colors()[60], Rgb::new(60, 0, 195));
        assert!(!e.needs_newer_app());
        e.check().unwrap();
    }

    #[test]
    fn entry_of_an_effect_preset_has_no_layout_and_no_keys() {
        let (e, _) = entry_of("effect/ember", &ripple());
        assert_eq!((e.layers, e.effect.as_deref()), (None, Some("ripple")));
        assert_eq!((e.layout.as_deref(), e.keys.len()), (None, 0));
        let json = serde_json::to_string(&e).unwrap();
        assert!(
            !json.contains("\"keys\"")
                && !json.contains("\"layout\"")
                && !json.contains("\"layers\"")
        );
        assert!(json.contains("\"effect\":\"ripple\""));
    }

    #[test]
    fn an_id_of_the_wrong_kind_is_refused() {
        let file = ripple().to_json().unwrap();
        let err = IndexEntry::new(pid("profile/x"), &ripple(), file.as_bytes(), &[Rgb::BLACK]);
        assert!(matches!(err, Err(EntryError::KindMismatch { .. })));
    }

    #[test]
    fn spec_example_entry_parses() {
        let json = r##"{ "id": "profile/tactical-wasd", "kind": "profile", "name": "Tactical WASD",
          "author": "rr", "description": "…", "tags": ["gaming"], "layers": 2,
          "layout": "wooting/60he-ansi", "keys": ["Digit1", "Escape", "KeyA"], "schema": 2,
          "size": 1288, "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
          "colors": ["#ff3b3b", "#ffd23f", "#0b1430"], "frame": "0b1430ff3b3b" }"##;
        let e: IndexEntry = serde_json::from_str(json).unwrap();
        e.check().unwrap();
        assert_eq!(e.id.to_string(), "profile/tactical-wasd");
        assert_eq!(
            e.frame_colors(),
            [Rgb::new(11, 20, 48), Rgb::new(255, 59, 59)]
        );
    }

    #[test]
    fn every_field_is_checked() {
        let (good, _) = entry_of("profile/tactical-wasd", &tactical());
        let (eff, _) = entry_of("effect/ember", &ripple());
        let bad = |edit: &dyn Fn(&mut IndexEntry), base: &IndexEntry| {
            let mut e = base.clone();
            edit(&mut e);
            e.check().unwrap_err()
        };
        use EntryError as E;
        assert!(matches!(
            bad(&|e| e.kind = Kind::Effect, &good),
            E::KindMismatch { .. }
        ));
        assert!(matches!(bad(&|e| e.name = " ".into(), &good), E::Name));
        assert!(matches!(bad(&|e| e.name = "n".repeat(65), &good), E::Name));
        assert!(matches!(
            bad(&|e| e.author = Some("a".repeat(65)), &good),
            E::Meta(PresetError::Author)
        ));
        assert!(matches!(
            bad(&|e| e.description = Some("d".repeat(281)), &good),
            E::Meta(PresetError::Description)
        ));
        assert!(matches!(
            bad(&|e| e.tags = vec!["Up".into()], &good),
            E::Meta(PresetError::Tag(_))
        ));
        assert!(matches!(
            bad(&|e| e.tags = vec!["a".into(); 9], &good),
            E::Meta(PresetError::TooManyTags(9))
        ));
        assert!(matches!(
            bad(&|e| e.app = Some("x y".into()), &good),
            E::Meta(PresetError::App)
        ));
        // layers / effect belong to the kind
        for n in [0, 17] {
            assert!(matches!(bad(&|e| e.layers = Some(n), &good), E::Layers));
        }
        assert!(matches!(bad(&|e| e.layers = None, &good), E::Layers));
        assert!(matches!(
            bad(&|e| e.effect = Some("wave".into()), &good),
            E::Layers
        ));
        assert!(matches!(bad(&|e| e.layers = Some(1), &eff), E::Effect));
        assert!(matches!(bad(&|e| e.effect = None, &eff), E::Effect));
        for t in ["", "Wave", "wave-2", &"a".repeat(25)] {
            assert!(
                matches!(bad(&|e| e.effect = Some(t.into()), &eff), E::Effect),
                "{t:?}"
            );
        }
        // layout and keys go together
        assert!(matches!(bad(&|e| e.layout = None, &good), E::Layout));
        assert!(matches!(
            bad(&|e| e.layout = Some("../x".into()), &good),
            E::Layout
        ));
        assert!(matches!(
            bad(&|e| e.layout = Some("a/b".into()), &eff),
            E::Layout
        ));
        assert!(matches!(bad(&|e| e.keys.push(KeyId::KeyW), &good), E::Keys));
        assert!(matches!(
            bad(
                &|e| e.keys = (0..=MAX_ENTRY_KEYS as u16).map(KeyId::Grid).collect(),
                &good
            ),
            E::Keys
        ));
        // numbers and hashes
        assert!(matches!(bad(&|e| e.schema = 0, &good), E::Schema));
        for size in [0, ONLINE_PRESET_LIMIT + 1] {
            assert!(matches!(bad(&|e| e.size = size, &good), E::Size));
        }
        for h in ["", "ABC", &"A".repeat(64), &"a".repeat(63), &"g".repeat(64)] {
            assert!(
                matches!(bad(&|e| e.sha256 = h.into(), &good), E::Sha256),
                "{h:?}"
            );
        }
        assert!(matches!(
            bad(&|e| e.colors = vec![Rgb::BLACK; 17], &good),
            E::Colors
        ));
        for f in [
            "",
            "00",
            "0b143",
            "0B1430",
            "zzzzzz",
            &"0".repeat(6 * MAX_FRAME_KEYS + 6),
        ] {
            assert!(
                matches!(bad(&|e| e.frame = f.into(), &good), E::Frame),
                "{f:?}"
            );
        }
        for day in ["", "2026-12", "2026-13-01", "2026-12-20T10:12:00Z"] {
            assert!(
                matches!(bad(&|e| e.added = Some(day.into()), &good), E::Added),
                "{day:?}"
            );
        }
        // The limits themselves pass.
        let mut max = good.clone();
        max.size = ONLINE_PRESET_LIMIT;
        max.frame = "0".repeat(6 * MAX_FRAME_KEYS);
        max.colors = vec![Rgb::BLACK; 16];
        max.layers = Some(16);
        max.check().unwrap();
        // The error names the thing in plain words.
        assert_eq!(
            bad(&|e| e.size = 0, &good).to_string(),
            "`size` must be 1 to 65536 bytes"
        );
    }

    #[test]
    fn newer_entries_are_flagged_but_valid() {
        let (mut e, _) = entry_of("profile/tactical-wasd", &tactical());
        e.schema = PROFILE_SCHEMA + 1;
        e.check().unwrap();
        assert!(e.needs_newer_app());
        let (mut e, _) = entry_of("effect/ember", &ripple());
        assert!(!e.needs_newer_app());
        e.effect = Some("plasma".into());
        e.check().unwrap();
        assert!(e.needs_newer_app());
    }

    #[test]
    fn download_check_order_and_results() {
        let p = tactical();
        let (e, file) = entry_of("profile/tactical-wasd", &p);
        assert_eq!(e.check_download(&file).unwrap(), p);

        // Too big: over `size`, before hashing.
        let mut big = file.clone();
        big.push(b' ');
        assert!(matches!(
            e.check_download(&big),
            Err(DownloadError::TooLarge { size, limit }) if size == file.len() + 1 && limit == file.len()
        ));
        // The limit is never over 64 KiB even if the index says so.
        let mut lying = e.clone();
        lying.size = usize::MAX;
        let huge = vec![b' '; ONLINE_PRESET_LIMIT + 1];
        assert!(matches!(
            lying.check_download(&huge),
            Err(DownloadError::TooLarge { limit, .. }) if limit == ONLINE_PRESET_LIMIT
        ));
        // Same size, other bytes.
        let mut tampered = file.clone();
        let at = tampered.iter().position(|&b| b == b'W').unwrap();
        tampered[at] = b'X';
        assert!(matches!(
            e.check_download(&tampered),
            Err(DownloadError::Hash)
        ));
        // Hash matches but the file is not text / not a preset / invalid.
        for (bytes, expect) in [(&[0xff, 0xfe, 0xfd][..], "NotText"), (&b"{}"[..], "Preset")] {
            let mut fake = e.clone();
            fake.size = bytes.len();
            fake.sha256 = sha256_hex(bytes);
            let err = fake.check_download(bytes).unwrap_err();
            assert!(format!("{err:?}").starts_with(expect), "{err:?}");
        }
        // A valid file under the wrong entry.
        let (eff, eff_file) = entry_of("effect/ember", &ripple());
        let mut wrong = eff.clone();
        wrong.kind = Kind::Profile;
        assert!(matches!(
            wrong.check_download(&eff_file),
            Err(DownloadError::KindMismatch {
                expected: Kind::Profile,
                found: Kind::Effect
            })
        ));
        // A preset that breaks the sharing rule (paints keys, no layout) is refused.
        let mut no_layout = p.clone();
        no_layout.layout = None;
        let bytes = no_layout.to_json().unwrap().into_bytes();
        let mut fake = e.clone();
        fake.size = bytes.len();
        fake.sha256 = sha256_hex(&bytes);
        assert!(matches!(
            fake.check_download(&bytes),
            Err(DownloadError::Preset(PresetError::LayoutMissing))
        ));
    }

    /// The list is shown before the file is here: one that says something else than the file is refused.
    #[test]
    fn a_file_that_is_not_as_listed_is_refused() {
        let (good, file) = entry_of("profile/tactical-wasd", &tactical());
        let (eff, eff_file) = entry_of("effect/ember", &ripple());
        type Lie = fn(&mut IndexEntry);
        let lies: [(&str, Lie); 13] = [
            ("size", |e| e.size += 1),
            ("name", |e| e.name = "Calm WASD".into()),
            ("author", |e| e.author = Some("Lampkey".into())),
            ("no author", |e| e.author = None),
            ("description", |e| e.description = Some("Green.".into())),
            ("tags", |e| e.tags = vec!["calm".into()]),
            ("layers", |e| e.layers = Some(1)),
            ("layout", |e| e.layout = Some("wooting/80he-ansi".into())),
            ("keys", |e| e.keys.truncate(e.keys.len() - 1)),
            ("schema", |e| e.schema = 3),
            ("app", |e| e.app = Some("9.0.0".into())),
            ("colors", |e| e.colors.truncate(1)),
            ("motion", |e| e.motion = Some(Motion::Reacts)),
        ];
        for (what, lie) in lies {
            let mut entry = good.clone();
            lie(&mut entry);
            assert!(
                matches!(entry.check_download(&file), Err(DownloadError::Listing)),
                "{what}"
            );
        }
        let mut entry = eff.clone();
        entry.effect = Some("wave".into());
        assert!(matches!(
            entry.check_download(&eff_file),
            Err(DownloadError::Listing)
        ));
        // An index from before `motion`, and what no file says.
        let mut old = good.clone();
        old.motion = None;
        old.added = Some("2026-12-20".into());
        old.frame = "000000".into();
        old.check_download(&file).unwrap();
    }

    /// The list the repository publishes passes the check with the files it was made of.
    #[test]
    fn the_published_index_matches_its_files() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../presets");
        let json = std::fs::read_to_string(format!("{root}/index.json")).unwrap();
        let index = Index::parse(&json).unwrap();
        let mut checked = 0;
        for entry in &index.presets {
            let Ok(file) = std::fs::read(format!("{root}/{}.json", entry.id)) else {
                continue;
            };
            // A file changed since the list was written is listed anew by the next run.
            if sha256_hex(&file) == entry.sha256 {
                entry
                    .check_download(&file)
                    .unwrap_or_else(|e| panic!("{}: {e}", entry.id));
                checked += 1;
            }
        }
        assert!(checked > index.presets.len() / 2, "{checked}");
    }

    #[test]
    fn a_newer_file_downloads_as_newer() {
        let bytes = br#"{"schema":7,"name":"x","meta":{"app":"0.9.0"}}"#;
        let (mut e, _) = entry_of("profile/tactical-wasd", &tactical());
        e.size = bytes.len();
        e.sha256 = sha256_hex(bytes);
        assert!(matches!(
            e.check_download(bytes),
            Err(DownloadError::Preset(PresetError::Newer { app: Some(a) })) if a == "0.9.0"
        ));
    }

    #[test]
    fn sha256_matches_the_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn frame_round_trip_and_malformed_frames() {
        let colors = [Rgb::new(0, 0, 0), Rgb::new(1, 171, 255), Rgb::WHITE];
        let hex = frame_hex(&colors);
        assert_eq!(hex, "00000001abffffffff");
        assert_eq!(frame_colors(&hex), colors);
        for bad in ["0", "ggg000", "00000A", "12345"] {
            assert!(frame_colors(bad).is_empty(), "{bad:?}");
        }
        assert!(frame_colors("").is_empty());
    }

    #[test]
    fn index_round_trip_is_sorted_and_stable() {
        let (a, _) = entry_of("profile/tactical-wasd", &tactical());
        let (b, _) = entry_of("effect/ember", &ripple());
        let idx = index(vec![a.clone(), b.clone()]);
        assert_eq!(
            idx.presets
                .iter()
                .map(|e| e.id.to_string())
                .collect::<Vec<_>>(),
            ["effect/ember", "profile/tactical-wasd"]
        );
        let json = idx.to_json().unwrap();
        assert_eq!(Index::parse(&json).unwrap(), idx);
        // Same input, same file.
        assert_eq!(index(vec![b, a]).to_json().unwrap(), json);
        assert!(idx.find(&pid("effect/ember")).is_some());
        assert!(idx.find(&pid("effect/none")).is_none());
        // Only `generated` and `commit` differ: not a change.
        let later = Index::new(
            "2027-01-01T00:00:00Z".into(),
            "a".repeat(40),
            idx.presets.clone(),
        );
        assert!(idx.same_presets(&later) && idx != later);
        let mut fewer = idx.clone();
        fewer.presets.pop();
        assert!(!idx.same_presets(&fewer));
    }

    #[test]
    fn index_limits_are_checked_before_parsing() {
        let pad = " ".repeat(INDEX_LIMIT + 1);
        assert!(matches!(
            Index::parse(&pad),
            Err(IndexError::TooLarge { size, .. }) if size == INDEX_LIMIT + 1
        ));
        // The limit itself is read.
        let (a, _) = entry_of("effect/ember", &ripple());
        let json = index(vec![a]).to_json().unwrap();
        let padded = format!("{json}{}", " ".repeat(INDEX_LIMIT - json.len()));
        assert!(Index::parse(&padded).is_ok());
    }

    #[test]
    fn index_header_and_entries_are_validated() {
        let (a, _) = entry_of("effect/ember", &ripple());
        let ok = index(vec![a.clone()]);
        ok.validate().unwrap();
        let mut bad = ok.clone();
        bad.generated = "2026-12-20 10:12:00".into();
        assert!(matches!(bad.validate(), Err(IndexError::Generated)));
        bad.generated = "2026-12-20T10:12:00+0100".into();
        assert!(matches!(bad.validate(), Err(IndexError::Generated)));
        let mut bad = ok.clone();
        bad.commit = "9F3C".into();
        assert!(matches!(bad.validate(), Err(IndexError::Commit)));
        let mut bad = ok.clone();
        bad.presets = vec![a.clone(), a.clone()];
        assert!(matches!(bad.validate(), Err(IndexError::DuplicateId(id)) if id == "effect/ember"));
        let mut bad = ok.clone();
        bad.presets[0].sha256 = "x".into();
        let err = bad.validate().unwrap_err();
        assert_eq!(
            err.to_string(),
            "preset effect/ember: `sha256` must be 64 lower-case hex digits"
        );
        let mut many = ok.clone();
        many.presets = (0..=MAX_INDEX_ENTRIES)
            .map(|i| IndexEntry {
                id: PresetId::new(Kind::Effect, format!("p{i}")).unwrap(),
                ..a.clone()
            })
            .collect();
        assert!(matches!(
            many.validate(),
            Err(IndexError::TooManyEntries(_))
        ));
        many.presets.pop();
        many.validate().unwrap();
    }

    #[test]
    fn newer_or_broken_index_is_refused_whole() {
        let json = r#"{"schema":2,"presets":"changed"}"#;
        assert!(matches!(
            Index::parse(json),
            Err(IndexError::UnknownSchema { found: 2 })
        ));
        for bad in ["", "{", "[]", r#"{"schema":1}"#] {
            assert!(
                matches!(Index::parse(bad), Err(IndexError::Json(_))),
                "{bad:?}"
            );
        }
    }

    /// The index of one good entry as JSON, to add entries to.
    fn index_json_with(extra: impl FnOnce(&mut serde_json::Value, &serde_json::Value)) -> String {
        let (a, _) = entry_of("effect/ember", &ripple());
        let mut v: serde_json::Value =
            serde_json::from_str(&index(vec![a]).to_json().unwrap()).unwrap();
        let good = v["presets"][0].clone();
        extra(&mut v, &good);
        v.to_string()
    }

    #[test]
    fn an_entry_this_build_cannot_read_is_skipped_alone() {
        let json = index_json_with(|v, good| {
            let list = v["presets"].as_array_mut().unwrap();
            // A key a newer build added, a kind it added, a broken field.
            for (id, edit) in [
                (
                    "profile/newer-key",
                    ("keys", serde_json::json!(["KeyW", "Lang1"])),
                ),
                ("scene/x", ("kind", "scene".into())),
                ("effect/bad-frame", ("frame", "xx".into())),
            ] {
                let mut e = good.clone();
                e["id"] = id.into();
                e[edit.0] = edit.1;
                if edit.0 == "keys" {
                    e["kind"] = "profile".into();
                    e["layers"] = 1.into();
                    e.as_object_mut().unwrap().remove("effect");
                    e["layout"] = "wooting/80he-iso".into();
                }
                list.push(e);
            }
        });
        let (idx, skipped) = Index::parse_counting(&json).unwrap();
        assert_eq!(skipped, 3);
        assert_eq!(idx.presets.len(), 1);
        assert_eq!(idx.presets[0].id.to_string(), "effect/ember");
        assert_eq!(Index::parse(&json).unwrap(), idx);
        assert_eq!(
            Index::parse_counting(&index_json_with(|_, _| {}))
                .unwrap()
                .1,
            0
        );
    }

    #[test]
    fn a_bad_header_too_many_entries_or_a_repeated_id_still_refuse_the_whole_index() {
        let repeated =
            index_json_with(|v, good| v["presets"].as_array_mut().unwrap().push(good.clone()));
        assert!(matches!(
            Index::parse(&repeated),
            Err(IndexError::DuplicateId(id)) if id == "effect/ember"
        ));
        let bad_commit = index_json_with(|v, _| v["commit"] = "9F3C".into());
        assert!(matches!(Index::parse(&bad_commit), Err(IndexError::Commit)));
        // Counted before any entry is read: garbage entries do not hide the excess.
        let many = index_json_with(|v, _| {
            let list = v["presets"].as_array_mut().unwrap();
            list.extend((0..MAX_INDEX_ENTRIES).map(|_| serde_json::json!({})));
        });
        assert!(matches!(
            Index::parse(&many),
            Err(IndexError::TooManyEntries(n)) if n == MAX_INDEX_ENTRIES + 1
        ));
    }

    #[test]
    fn one_entry_is_capped_and_the_index_is_compact() {
        let (a, _) = entry_of("effect/ember", &ripple());
        let json = index(vec![a.clone()]).to_json().unwrap();
        assert!(!json.contains('\n') && !json.contains(": "), "compact JSON");
        // Every key of a 32 x 32 grid and its frame: over the cap, so CI refuses the preset.
        let mut big = entry_of("profile/tactical-wasd", &tactical()).0;
        big.layout = Some("generic-32x32".into());
        big.keys = (0..MAX_ENTRY_KEYS as u16).map(KeyId::Grid).collect();
        big.frame = "0".repeat(6 * MAX_FRAME_KEYS);
        assert!(matches!(big.check(), Err(EntryError::TooBig)));
        assert!(index(vec![a]).validate().is_ok());
    }

    #[test]
    fn used_keys_of_the_entry_match_the_preset() {
        let p = tactical();
        let (e, _) = entry_of("profile/tactical-wasd", &p);
        assert_eq!(
            e.keys.iter().copied().collect::<BTreeSet<_>>(),
            used_keys(&p.layers)
        );
    }
}
