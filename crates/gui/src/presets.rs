//! The presets the GUI lists: the built-in ones and "Yours" (files in the presets folder), plus the filters and the
//! sentences the Presets view shows. Plain Rust: the screens and the daemon are not involved (`docs/PRESETS.md`).
//!
//! The GUI is the only writer of the folder (atomic: `<file>.tmp`, then rename). A file that cannot be read stays in
//! the list as an entry that says why, so a bad file is visible and can be deleted, never a crash.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use led_core::{
    APP_VERSION, Direction, EffectSpec, KeyId, Layer, Layout, Profile,
    preset::{
        Kind, LayoutRef, MAX_TAG_CHARS, Meta, ONLINE_PRESET_LIMIT, Preset, PresetError, PresetId,
    },
    preset_index::IndexEntry,
    preset_map::{MapError, Resolution, ResolveOptions, apply_map, resolve},
    profile::PROFILE_JSON_LIMIT,
};

use crate::{draft::Draft, layer_view, online::Failure};

/// More files than this in the folder are not read (a folder of thousands would stall the screen).
const MAX_FILES: usize = 500;
/// A preset's name, as a profile's.
const MAX_NAME_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    BuiltIn,
    Yours,
    Online,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::BuiltIn => "Built in",
            Source::Yours => "Yours",
            Source::Online => "Online",
        }
    }
}

/// Where an online preset's file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetch {
    /// Not on this computer.
    Idle,
    /// In the cache, not read yet.
    Cached,
    /// Coming down, in whole percent.
    Downloading(u8),
    /// Checked and read: the entry's `item` is the preset.
    Ready,
    Failed(Failure),
}

/// What the online index says about an entry, and where its file is.
#[derive(Debug, Clone)]
pub struct Remote {
    pub index: IndexEntry,
    pub fetch: Fetch,
}

/// Why a file is listed but cannot be used.
#[derive(Debug, Clone)]
pub struct Unreadable {
    pub why: String,
    /// Made by a newer led-setter: greyed with "Needs a newer led-setter", not a damaged file.
    pub newer: bool,
}

#[derive(Debug, Clone)]
pub struct Entry {
    /// `builtin/<id>`, `yours/<file name>` or `online/<id>`: what the screens select by.
    pub key: String,
    pub source: Source,
    /// The file of an entry of Yours.
    pub file: Option<PathBuf>,
    /// The preset's name, or the file name when the file cannot be read.
    pub title: String,
    /// An online preset that is not downloaded is an `Err`: what is known of it is in `online`.
    pub item: Result<Preset, Unreadable>,
    /// Set on every entry of the Online group.
    pub online: Option<Remote>,
}

impl Entry {
    pub fn preset(&self) -> Option<&Preset> {
        self.item.as_ref().ok()
    }

    /// An online preset whose file is not here yet: shown from the index, nothing to add or try.
    pub fn is_remote_only(&self) -> bool {
        self.item.is_err() && self.online.is_some()
    }
}

/// The presets folder. A missing folder is an empty list.
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Every `.json` file, by name. Files over the limit, damaged or newer are entries with the reason.
    pub fn load(&self) -> Vec<Entry> {
        let Ok(read) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = read
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            })
            .collect();
        files.sort_by_key(|p| p.file_name().map(|n| n.to_ascii_lowercase()));
        files.truncate(MAX_FILES);
        let mut entries: Vec<Entry> = files.into_iter().map(read_entry).collect();
        // By preset name, so the list does not depend on the file names.
        entries.sort_by_cached_key(|e| e.title.to_lowercase());
        entries
    }

    /// Writes `preset` to a new file named after it (`night-shift.json`, then `night-shift-2.json`), atomically.
    pub fn save(&self, preset: &Preset) -> io::Result<Entry> {
        let json = preset.to_json().map_err(io::Error::other)?;
        fs::create_dir_all(&self.dir)?;
        let stem = file_stem(&preset.name);
        let (file, name) = (1..)
            .map(|n| {
                if n == 1 {
                    format!("{stem}.json")
                } else {
                    format!("{stem}-{n}.json")
                }
            })
            .map(|name| (self.dir.join(&name), name))
            .find(|(path, _)| !path.exists())
            .expect("an unbounded range ends at a free name");
        catalog::write_atomic(&file, json.as_bytes())?;
        Ok(Entry {
            key: format!("yours/{name}"),
            source: Source::Yours,
            file: Some(file),
            title: preset.name.clone(),
            item: Ok(preset.clone()),
            online: None,
        })
    }

    /// Removes the file of an entry of Yours. Only a file of this folder is touched.
    pub fn delete(&self, entry: &Entry) -> io::Result<()> {
        match &entry.file {
            Some(file) if file.parent() == Some(self.dir.as_path()) => fs::remove_file(file),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a file of Yours",
            )),
        }
    }

    /// Rewrites `name` in the entry's own file (atomic). The file name and the key stay, so references hold. The file
    /// is read again first, so nothing but the name changes in it. Only a file of this folder is touched; a name
    /// that is not 1 to 64 characters of plain text is refused and the file stays as it was.
    pub fn rename(&self, entry: &Entry, name: &str) -> io::Result<Entry> {
        use io::{Error, ErrorKind};
        let file = match &entry.file {
            Some(file) if file.parent() == Some(self.dir.as_path()) => file,
            _ => return Err(Error::new(ErrorKind::InvalidInput, "not a file of Yours")),
        };
        let name = name.trim();
        if !led_core::text::valid_text(name, 1, MAX_NAME_CHARS) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("Use 1 to {MAX_NAME_CHARS} characters"),
            ));
        }
        let mut preset =
            read_preset(file).map_err(|e| Error::new(ErrorKind::InvalidData, e.why))?;
        preset.name = name.to_owned();
        let json = preset.to_json().map_err(Error::other)?;
        catalog::write_atomic(file, json.as_bytes())?;
        Ok(Entry {
            title: preset.name.clone(),
            item: Ok(preset),
            ..entry.clone()
        })
    }

    pub fn author(&self) -> String {
        crate::author::read(&self.dir)
    }

    /// Remembers the author for the next Save. A failure only means it is asked again.
    pub fn set_author(&self, author: &str) {
        crate::author::write(&self.dir, author);
    }
}

fn read_entry(file: PathBuf) -> Entry {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let item = read_preset(&file);
    Entry {
        key: format!("yours/{name}"),
        source: Source::Yours,
        title: match &item {
            Ok(p) => p.name.clone(),
            Err(_) => name,
        },
        file: Some(file),
        item,
        online: None,
    }
}

fn read_preset(file: &Path) -> Result<Preset, Unreadable> {
    let json = read_limited(file).map_err(|e| Unreadable {
        why: e.to_string(),
        newer: false,
    })?;
    Preset::parse(&json, PROFILE_JSON_LIMIT).map_err(|e| Unreadable {
        newer: matches!(e, PresetError::Newer { .. }),
        why: e.to_string(),
    })
}

/// The text of a preset file; a file over the limit is refused before it is read whole.
pub fn read_limited(path: &Path) -> io::Result<String> {
    use io::{Error, ErrorKind};
    let bytes = catalog::read_limited(path, PROFILE_JSON_LIMIT).map_err(|e| match e.kind() {
        ErrorKind::InvalidData => {
            Error::new(ErrorKind::InvalidData, "File is too large to be a preset")
        }
        _ => e,
    })?;
    String::from_utf8(bytes)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "stream did not contain valid UTF-8"))
}

/// The file name stem of a saved preset: its slug (never a name Windows keeps for devices, see
/// [`led_core::text::slug`]), `preset` when that is empty.
fn file_stem(name: &str) -> String {
    let stem = led_core::text::slug(name, led_core::preset::MAX_SLUG_CHARS);
    if stem.is_empty() {
        "preset".to_owned()
    } else {
        stem
    }
}

/// A tag as it is typed: lowercase, anything but a-z, 0-9 and `-` becomes `-`.
pub fn tag_typing(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(MAX_TAG_CHARS)
        .collect()
}

/// The built-in presets: the files compiled into `led_core`. One that does not parse is skipped (the build checks
/// them with `cargo xtask presets check`, so this is only a guard).
pub fn builtin() -> Vec<Entry> {
    led_core::preset_builtin::builtin()
        .into_iter()
        .filter_map(
            |(id, json)| match Preset::parse(json, ONLINE_PRESET_LIMIT) {
                Ok(preset) => Some(Entry {
                    key: format!("builtin/{id}"),
                    source: Source::BuiltIn,
                    file: None,
                    title: preset.name.clone(),
                    item: Ok(preset),
                    online: None,
                }),
                Err(e) => {
                    log::error!("built-in preset {id} is not valid: {e}");
                    None
                }
            },
        )
        .collect()
}

/// The ids of the built-ins: the online list hides them.
pub fn builtin_ids() -> Vec<PresetId> {
    led_core::preset_builtin::builtin()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

/// What the toolbar of the Presets view asks for.
#[derive(Debug, Default, Clone)]
pub struct Filter {
    pub search: String,
    pub kind: Option<Kind>,
    pub tag: Option<String>,
    /// Hide presets with keys the keyboard lacks.
    pub fit: bool,
}

/// Keys of `keys` that `layout` does not have.
fn missing_of(keys: &BTreeSet<KeyId>, layout: &Layout) -> usize {
    let have: std::collections::HashSet<KeyId> = layout.keys.iter().map(|k| k.id).collect();
    keys.iter().filter(|k| !have.contains(k)).count()
}

/// Used keys of `preset` that `layout` does not have.
pub fn missing_keys(preset: &Preset, layout: &Layout) -> usize {
    missing_of(&preset.used_keys(), layout)
}

/// What the filters read of an entry: the preset when it is here, else what the online index says.
struct Facts<'a> {
    kind: Kind,
    name: &'a str,
    author: Option<&'a str>,
    tags: &'a [String],
    keys: BTreeSet<KeyId>,
}

fn facts(entry: &Entry) -> Option<Facts<'_>> {
    match (&entry.item, &entry.online) {
        (Ok(p), _) => Some(Facts {
            kind: p.kind,
            name: &p.name,
            author: p.meta.author.as_deref(),
            tags: &p.meta.tags,
            keys: p.used_keys(),
        }),
        (Err(_), Some(r)) => Some(Facts {
            kind: r.index.kind,
            name: &r.index.name,
            author: r.index.author.as_deref(),
            tags: &r.index.tags,
            keys: r.index.keys.iter().copied().collect(),
        }),
        (Err(_), None) => None,
    }
}

/// Whether `entry` shows under `filter`. A file that cannot be used shows in the unfiltered list (by name) so it
/// can be seen and removed.
pub fn matches(entry: &Entry, filter: &Filter, layout: Option<&Layout>) -> bool {
    let needle = filter.search.trim().to_lowercase();
    let Some(facts) = facts(entry) else {
        return filter.kind.is_none()
            && filter.tag.is_none()
            && !filter.fit
            && entry.title.to_lowercase().contains(&needle);
    };
    if filter.kind.is_some_and(|k| k != facts.kind) {
        return false;
    }
    if let Some(tag) = &filter.tag
        && !facts.tags.contains(tag)
    {
        return false;
    }
    if filter.fit && layout.is_some_and(|l| missing_of(&facts.keys, l) > 0) {
        return false;
    }
    needle.is_empty()
        || facts.name.to_lowercase().contains(&needle)
        || facts
            .author
            .is_some_and(|a| a.to_lowercase().contains(&needle))
        || facts.tags.iter().any(|t| t.contains(&needle))
}

/// Every tag of the entries, once, sorted.
pub fn all_tags<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<String> {
    let mut tags: Vec<String> = entries
        .into_iter()
        .filter_map(facts)
        .flat_map(|f| f.tags.iter().cloned())
        .collect();
    tags.sort();
    tags.dedup();
    tags
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "Ripple · 3 colors": the line under the name of an effect preset.
pub fn effect_line(layer: &Layer) -> String {
    let label = layer.effect.kind().label();
    match layer.effect.colors() {
        Some(colors) => format!("{label} · {}", count(colors.len(), "color", "colors")),
        None => label.to_owned(),
    }
}

/// The facts under a name in a pick list: "3 colors · 1.2×", "8 keys" for a paint layer.
pub fn row_facts(layer: &Layer) -> String {
    match (&layer.effect, layer.effect.colors()) {
        (EffectSpec::Paint { keys }, _) => count(keys.len(), "key", "keys"),
        (spec, Some(colors)) => {
            let colors = count(colors.len(), "color", "colors");
            match layer_view::speed(spec) {
                Some(speed) => format!("{colors} · {speed:.1}×"),
                None => colors,
            }
        }
        _ => String::new(),
    }
}

/// The note of the Save dialog opened from the inspector (`docs/LIGHTING.md` §3.7): what the preset keeps, and where
/// it works. `keyboard` is the model name of the keyboard shown, if any.
pub fn layer_save_note(layer: &Layer, keyboard: Option<&str>) -> String {
    let keys = led_core::preset::used_keys(std::slice::from_ref(layer)).len();
    if keys > 0 {
        return match keyboard {
            Some(model) => format!("Made for {model}: {}", count(keys, "key", "keys")),
            None => "Connect a keyboard to save the keys it paints.".to_owned(),
        };
    }
    let word = |d: Direction| match d {
        Direction::Left => "left",
        Direction::Right => "right",
        Direction::Up => "up",
        Direction::Down => "down",
    };
    let mut facts = Vec::new();
    if let Some(speed) = layer_view::speed(&layer.effect) {
        facts.push(format!("Speed {speed:.1}×"));
    }
    if let Some(direction) = layer_view::direction(&layer.effect) {
        let verb = if matches!(layer.effect, EffectSpec::Wave { .. }) {
            "rolls"
        } else {
            "runs"
        };
        facts.push(format!("{verb} {}", word(direction)));
    }
    if facts.is_empty() {
        "Works on any keyboard.".to_owned()
    } else {
        format!("{}. Works on any keyboard.", facts.join(" · "))
    }
}

/// The line under the name of a row: "Profile · 2 layers" or "Ripple · 3 colors", then the author.
pub fn sub_line(preset: &Preset) -> String {
    let what = match (preset.kind, preset.layers.as_slice()) {
        (Kind::Effect, [layer]) => effect_line(layer),
        _ => format!(
            "Profile · {}",
            count(preset.layers.len(), "layer", "layers")
        ),
    };
    match &preset.meta.author {
        Some(author) => format!("{what} · by {author}"),
        None => what,
    }
}

/// The line under the name in the detail card: "Profile · by led-setter", "Effect · by kiko", "Profile".
pub fn subline(kind: Kind, author: Option<&str>) -> String {
    let what = if kind == Kind::Effect {
        "Effect"
    } else {
        "Profile"
    };
    match author {
        Some(author) => format!("{what} · by {author}"),
        None => what.to_owned(),
    }
}

/// The detail card's first fact: "Layers" with the layer effects, top first ("Per-key paint, Static color"), or
/// "Effect" with the effect ("Wave · 3 colors · speed 0.8×").
pub fn detail_facts(preset: &Preset) -> (&'static str, String) {
    match (preset.kind, preset.layers.as_slice()) {
        (Kind::Effect, [layer]) => {
            let mut text = effect_line(layer);
            if let Some(speed) = layer_view::speed(&layer.effect) {
                let speed = layer_view::speed_text(speed);
                text.push_str(&format!(" · speed {}×", speed.trim_end_matches('x')));
            }
            ("Effect", text)
        }
        (_, []) => ("Layers", "No layers".to_owned()),
        (_, layers) => {
            let kinds: Vec<&str> = layers.iter().map(|l| l.effect.kind().label()).collect();
            ("Layers", kinds.join(", "))
        }
    }
}

/// The layout the detail card draws `preset` on when `target` lacks keys it paints: the one it was made on. `None`
/// when no key is missing, or when this build does not know that layout (the keyboard shown stands in).
pub fn as_made_layout(preset: &Preset, target: &Layout) -> Option<Layout> {
    if missing_keys(preset, target) == 0 {
        return None;
    }
    crate::reference_layout::load(&preset.layout.as_ref()?.id)
}

/// How a preset fits the keyboard: the sentence, and whether it is a warning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compat {
    pub text: String,
    pub warn: bool,
    pub ok: bool,
}

pub fn compat(preset: &Preset, target: Option<&Layout>) -> Compat {
    let says = |text: &str, ok: bool, warn: bool| Compat {
        text: text.to_owned(),
        ok,
        warn,
    };
    if preset.used_keys().is_empty() {
        return says(
            "Works on any keyboard. No key is painted or masked.",
            true,
            false,
        );
    }
    let Some(layout) = target else {
        return says("Connect a keyboard to see how this fits.", false, false);
    };
    match missing_keys(preset, layout) {
        0 => says(&format!("Fits your {}.", layout.model), true, false),
        n => says(
            &format!(
                "{} not on your {}. They are kept, but light nothing here.",
                count(n, "painted key is", "painted keys are"),
                layout.model
            ),
            false,
            true,
        ),
    }
}

/// The layout a preset was made on, the way the mapping window finds it: the target itself when the ids match, else
/// the layout as data. Only an id no build knows gets one without keys, so only key names can match.
fn source_layout(preset: &Preset, target: &Layout) -> Layout {
    let id = preset.layout.as_ref().map(|l| l.id.as_str());
    match id {
        Some(id) if id == target.id => target.clone(),
        Some(id) => crate::reference_layout::load(id).unwrap_or_else(|| keyless(target)),
        None => keyless(target),
    }
}

fn keyless(target: &Layout) -> Layout {
    let mut source = target.clone();
    source.keys.clear();
    source
}

fn plan(preset: &Preset, target: &Layout) -> Resolution {
    resolve(
        &source_layout(preset, target),
        target,
        &preset.used_keys(),
        ResolveOptions::default(),
    )
}

/// Used keys the keyboard lacks and no rule places ("Not mapped"): when this is above 0 the mapping window opens
/// (`docs/PRESETS.md` §5.1).
pub fn to_map(preset: &Preset, target: &Layout) -> usize {
    if !preset.needs_mapping() {
        return 0;
    }
    plan(preset, target).unmapped().count()
}

/// `preset` with its keys placed on `target` as `resolve` suggests, nothing dropped.
pub fn mapped(preset: &Preset, target: &Layout) -> Result<Preset, MapError> {
    if !preset.needs_mapping() {
        return Ok(preset.clone());
    }
    let map = plan(preset, target).initial_map();
    let layers = apply_map(&preset.layers, &map, &BTreeSet::new())?;
    Ok(Preset {
        layers,
        ..preset.clone()
    })
}

/// What Try on keyboard sends: the preset's profile as the active profile, or the draft with the effect's layer
/// added. `None` when the effect has no room in the draft.
pub fn trial_profile(draft: &Profile, preset: &Preset) -> Option<Profile> {
    match preset.kind {
        Kind::Profile => Some(Profile {
            id: draft.id.clone(),
            name: draft.name.clone(),
            layers: preset.layers.clone(),
            fps: preset.fps,
            brightness: preset.brightness,
        }),
        Kind::Effect => {
            let mut trial = Draft::new(draft.clone());
            let layer = preset.layers.first()?.clone();
            trial
                .add_preset_layer(layer)
                .then(|| trial.profile().clone())
        }
    }
}

/// Which field of the Save dialog an error belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Author,
    Description,
    Tags,
    Other,
}

/// What the Save dialog collects.
#[derive(Debug, Clone, Default)]
pub struct Form {
    pub name: String,
    pub author: String,
    pub description: String,
    pub tags: Vec<String>,
}

pub enum Subject<'a> {
    Profile(&'a Profile),
    Layer(&'a Layer),
}

/// The preset the Save dialog makes, ready to share (`validate_for_sharing`), or the field to blame and why.
pub fn build(
    subject: Subject<'_>,
    form: &Form,
    layout: Option<&Layout>,
) -> Result<Preset, (Field, String)> {
    let name = form.name.trim();
    if !(1..=MAX_NAME_CHARS).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err((Field::Name, "1 to 64 characters.".to_owned()));
    }
    let mut meta = Meta {
        author: Some(form.author.trim().to_owned()).filter(|a| !a.is_empty()),
        description: Some(form.description.trim().to_owned()).filter(|d| !d.is_empty()),
        tags: form.tags.clone(),
        app: Some(format!("led-setter-{APP_VERSION}")),
    };
    if let Err(e) = meta.validate() {
        let field = match e {
            PresetError::Author => Field::Author,
            PresetError::Description => Field::Description,
            PresetError::Tag(_) | PresetError::TooManyTags(_) => Field::Tags,
            // A build number the file format does not accept: the file then says nothing about its maker.
            PresetError::App => {
                meta.app = None;
                Field::Other
            }
            _ => Field::Other,
        };
        if field != Field::Other {
            return Err((field, e.to_string()));
        }
    }
    let layout_ref = layout.map(|l| LayoutRef {
        id: l.id.clone(),
        name: Some(l.model.clone()),
    });
    let preset = match subject {
        Subject::Profile(profile) => {
            let mut preset = Preset::from_profile(profile, meta, layout_ref);
            preset.name = name.to_owned();
            preset
        }
        Subject::Layer(layer) => {
            let mut layer = layer.clone();
            layer.enabled = true;
            Preset::from_layer(&layer, name, meta, layout_ref)
        }
    };
    if !preset.used_keys().is_empty() && layout.is_none() {
        return Err((
            Field::Other,
            "Connect a keyboard to save a preset that paints keys.".to_owned(),
        ));
    }
    preset
        .validate_for_sharing()
        .map_err(|e| (Field::Other, e.to_string()))?;
    Ok(preset)
}

/// True for a preset with a reactive layer (the privacy note shows).
pub fn is_reactive(preset: &Preset) -> bool {
    preset.layers.iter().any(Layer::needs_input)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec, ProfileId, Rgb, preset::LayoutRef};

    use super::*;
    use crate::sample;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("led-setter-presets-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn effect(name: &str) -> Preset {
        let layer = Layer::new(EffectSpec::solid(Rgb::new(1, 2, 3)));
        Preset::from_layer(&layer, name, Meta::default(), None)
    }

    fn built_in(key: &str) -> Preset {
        builtin()
            .into_iter()
            .find(|e| e.key == key)
            .and_then(|e| e.item.ok())
            .unwrap_or_else(|| panic!("no built-in {key}"))
    }

    fn built_in_entry() -> Entry {
        builtin().remove(0)
    }

    fn painted(keys: &[KeyId]) -> Preset {
        painted_on("sample-60-ansi", keys)
    }

    fn painted_on(layout_id: &str, keys: &[KeyId]) -> Preset {
        let layer = Layer::new(EffectSpec::Paint {
            keys: keys.iter().map(|&k| (k, Rgb::WHITE)).collect(),
        });
        let layout = LayoutRef {
            id: layout_id.into(),
            name: None,
        };
        Preset::from_layer(&layer, "Painted", Meta::default(), Some(layout))
    }

    fn layout_of(id: &str) -> Layout {
        crate::reference_layout::load(id).unwrap_or_else(|| panic!("no layout {id}"))
    }

    #[test]
    fn a_name_that_slugs_to_nothing_or_to_a_device_name_still_saves() {
        let dir = temp("stem");
        let store = Store::new(dir.clone());
        assert_eq!(store.save(&effect("!!!")).unwrap().key, "yours/preset.json");
        assert_eq!(
            store.save(&effect("!!!")).unwrap().key,
            "yours/preset-2.json"
        );
        for (name, file) in [
            ("NUL", "yours/nul-file.json"),
            ("Com1", "yours/com1-file.json"),
            ("com10", "yours/com10.json"),
            ("Nulls", "yours/nulls.json"),
        ] {
            assert_eq!(store.save(&effect(name)).unwrap().key, file, "{name}");
        }
        assert_eq!(store.load().len(), 6);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_plan_starts_from_the_layout_the_preset_was_made_on() {
        // Plain -> split space bar: the halves take the colour of Space, so no window.
        let split = layout_of("wooting/60he-v2-ansi-split");
        let space = painted_on("wooting/60he-v2-ansi", &[KeyId::Space]);
        assert_eq!(to_map(&space, &split), 0);
        let fitted = mapped(&space, &split).unwrap();
        assert!(fitted.used_keys().contains(&KeyId::SpaceLeft));

        // 60 % -> full size: Backquote and IntlBackslash land on Escape and Shift by their spot.
        let full = layout_of("wooting/two-he-iso");
        let corners = painted_on(
            "wooting/60he-ansi",
            &[
                KeyId::Escape,
                KeyId::Digit1,
                KeyId::Digit2,
                KeyId::KeyW,
                KeyId::KeyA,
                KeyId::KeyS,
                KeyId::KeyD,
                KeyId::ShiftLeft,
                KeyId::ControlLeft,
                KeyId::Space,
            ],
        );
        assert_eq!(to_map(&corners, &full), 0, "nothing is missing");
        let fitted = mapped(&corners, &full).unwrap();
        let keys = fitted.used_keys();
        assert!(
            keys.contains(&KeyId::Backquote) && keys.contains(&KeyId::IntlBackslash),
            "{keys:?}"
        );
    }

    #[test]
    fn saved_presets_load_back_and_names_stay_unique() {
        let dir = temp("save");
        let store = Store::new(dir.clone());
        assert!(store.load().is_empty(), "a missing folder is an empty list");
        let a = store.save(&effect("Night shift")).unwrap();
        let b = store.save(&effect("Night shift")).unwrap();
        assert_eq!(a.key, "yours/night-shift.json");
        assert_eq!(b.key, "yours/night-shift-2.json");
        let loaded = store.load();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].preset().unwrap(), &effect("Night shift"));
        assert!(
            fs::read_dir(&dir).unwrap().all(|e| !e
                .unwrap()
                .path()
                .to_string_lossy()
                .ends_with(".tmp")),
            "no temp file stays"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_removes_only_a_file_of_the_folder() {
        let dir = temp("delete");
        let store = Store::new(dir.clone());
        let entry = store.save(&effect("Gone")).unwrap();
        store.delete(&entry).unwrap();
        assert!(store.load().is_empty());
        let builtin = builtin().remove(0);
        assert!(store.delete(&builtin).is_err());
        let outside = Entry {
            file: Some(dir.parent().unwrap().join("x.json")),
            ..entry
        };
        assert!(store.delete(&outside).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_rewrites_the_name_in_the_same_file_and_keeps_the_key() {
        let dir = temp("rename");
        let store = Store::new(dir.clone());
        let mut preset = effect("Night shift");
        preset.meta.author = Some("kiko".into());
        let entry = store.save(&preset).unwrap();
        let renamed = store.rename(&entry, "  Night drive ").unwrap();
        assert_eq!(
            (renamed.key.as_str(), &renamed.file),
            ("yours/night-shift.json", &entry.file)
        );
        assert_eq!(renamed.title, "Night drive");
        let loaded = store.load();
        assert_eq!(loaded.len(), 1, "no second file");
        assert_eq!(loaded[0].key, entry.key);
        let expected = Preset {
            name: "Night drive".into(),
            ..preset
        };
        assert_eq!(loaded[0].preset(), Some(&expected), "only the name changed");
        assert_eq!(renamed.preset(), Some(&expected));
        assert!(
            fs::read_dir(&dir).unwrap().all(|e| !e
                .unwrap()
                .path()
                .to_string_lossy()
                .ends_with(".tmp")),
            "no temp file stays"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_name_is_refused_and_the_file_stays_as_it_was() {
        let dir = temp("rename-bad");
        let store = Store::new(dir.clone());
        let entry = store.save(&effect("Keep")).unwrap();
        let file = entry.file.clone().unwrap();
        let before = fs::read(&file).unwrap();
        for bad in [
            "",
            "   ",
            "tab\there",
            "a\u{200b}b",
            &"x".repeat(MAX_NAME_CHARS + 1),
        ] {
            let e = store.rename(&entry, bad).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
            assert_eq!(e.to_string(), "Use 1 to 64 characters", "{bad:?}");
            assert_eq!(fs::read(&file).unwrap(), before, "{bad:?}");
        }
        assert!(store.rename(&entry, &"x".repeat(MAX_NAME_CHARS)).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_refuses_a_file_outside_the_folder_and_one_that_cannot_be_read() {
        let dir = temp("rename-outside");
        let store = Store::new(dir.clone());
        let entry = store.save(&effect("Mine")).unwrap();
        let other = temp("rename-elsewhere");
        fs::create_dir_all(&other).unwrap();
        let outside = other.join("x.json");
        fs::write(&outside, effect("Theirs").to_json().unwrap()).unwrap();
        let foreign = Entry {
            file: Some(outside.clone()),
            ..entry.clone()
        };
        let e = store.rename(&foreign, "Changed").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            Preset::parse(&fs::read_to_string(&outside).unwrap(), PROFILE_JSON_LIMIT)
                .unwrap()
                .name,
            "Theirs"
        );
        assert!(store.rename(&built_in_entry(), "Changed").is_err());
        fs::write(entry.file.as_ref().unwrap(), "{ not json").unwrap();
        assert!(store.rename(&entry, "Changed").is_err());
        assert_eq!(
            fs::read_to_string(entry.file.as_ref().unwrap()).unwrap(),
            "{ not json"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn deleting_then_saving_the_same_preset_restores_an_equal_one() {
        let dir = temp("undo-delete");
        let store = Store::new(dir.clone());
        let mut preset = effect("Night drive");
        preset.meta.description = Some("Blue".into());
        let entry = store.save(&preset).unwrap();
        store.delete(&entry).unwrap();
        assert!(store.load().is_empty());
        let back = store.save(entry.preset().unwrap()).unwrap();
        assert_eq!(back.key, "yours/night-drive.json");
        assert_eq!(store.load()[0].preset(), Some(&preset));
        // A file made meanwhile under that name: the restored one takes the next free name.
        store.delete(&back).unwrap();
        store.save(&effect("Night drive")).unwrap();
        assert_eq!(store.save(&preset).unwrap().key, "yours/night-drive-2.json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_listed_with_its_reason() {
        let dir = temp("broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("junk.json"), "{ not json").unwrap();
        fs::write(
            dir.join("newer.json"),
            r#"{"schema":99,"name":"x","layers":[]}"#,
        )
        .unwrap();
        fs::write(dir.join("notes.txt"), "ignored").unwrap();
        let store = Store::new(dir.clone());
        store.save(&effect("Fine")).unwrap();
        let entries = store.load();
        assert_eq!(entries.len(), 3, "the .txt file is not a preset");
        let junk = entries.iter().find(|e| e.title == "junk.json").unwrap();
        let why = junk.item.as_ref().unwrap_err();
        assert!(
            !why.newer && why.why.contains("not a valid preset"),
            "{why:?}"
        );
        let newer = entries.iter().find(|e| e.title == "newer.json").unwrap();
        assert!(newer.item.as_ref().unwrap_err().newer);
        assert!(entries.iter().any(|e| e.title == "Fine" && e.item.is_ok()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_over_the_limit_is_refused_before_it_is_read() {
        let dir = temp("limit");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ok.json"), vec![b' '; PROFILE_JSON_LIMIT]).unwrap();
        assert_eq!(
            read_limited(&dir.join("ok.json")).unwrap().len(),
            PROFILE_JSON_LIMIT
        );
        fs::write(dir.join("big.json"), vec![b' '; PROFILE_JSON_LIMIT + 1]).unwrap();
        let entries = Store::new(dir.clone()).load();
        let big = entries.iter().find(|e| e.title == "big.json").unwrap();
        assert_eq!(
            big.item.as_ref().unwrap_err().why,
            "File is too large to be a preset"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_author_is_remembered_and_is_not_a_preset() {
        let dir = temp("author");
        let store = Store::new(dir.clone());
        assert_eq!(store.author(), "");
        store.set_author("  kiko ");
        assert_eq!(store.author(), "kiko");
        assert!(store.load().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slugs_and_tags_follow_the_file_rules() {
        assert_eq!(file_stem("Night shift!"), "night-shift");
        assert_eq!(file_stem("  --A  B-- "), "a-b");
        assert_eq!(file_stem("???"), "preset");
        assert_eq!(file_stem(&"a".repeat(60)).len(), 48);
        assert_eq!(tag_typing("Warm Glow"), "warm-glow");
        assert_eq!(tag_typing(&"x".repeat(40)).len(), MAX_TAG_CHARS);
    }

    #[test]
    fn filters_search_name_author_tag_kind_and_fit() {
        let layout = sample::ansi_60(false);
        let mut with_meta = painted(&[KeyId::KeyA]);
        with_meta.meta.author = Some("Kiko".into());
        with_meta.meta.tags = vec!["retro".into()];
        let entry = |p: Preset| Entry {
            key: "x".into(),
            source: Source::Yours,
            file: None,
            title: p.name.clone(),
            item: Ok(p),
            online: None,
        };
        let e = entry(with_meta);
        let f = |search: &str| Filter {
            search: search.into(),
            ..Filter::default()
        };
        assert!(matches(&e, &f(""), Some(&layout)));
        assert!(matches(&e, &f("paint"), Some(&layout)), "name");
        assert!(matches(&e, &f("kik"), Some(&layout)), "author");
        assert!(matches(&e, &f("retr"), Some(&layout)), "tag");
        assert!(!matches(&e, &f("neon"), Some(&layout)));
        let kind = Filter {
            kind: Some(Kind::Profile),
            ..Filter::default()
        };
        assert!(!matches(&e, &kind, Some(&layout)));
        let tag = Filter {
            tag: Some("retro".into()),
            ..Filter::default()
        };
        assert!(matches(&e, &tag, Some(&layout)));
        let fit = Filter {
            fit: true,
            ..Filter::default()
        };
        assert!(matches(&e, &fit, Some(&layout)), "KeyA is on the 60%");
        let far = entry(painted(&[KeyId::F1, KeyId::Numpad1]));
        assert_eq!(missing_keys(far.preset().unwrap(), &layout), 2);
        assert!(!matches(&far, &fit, Some(&layout)));
        assert!(matches(&far, &fit, None), "no keyboard, nothing to fit");
    }

    #[test]
    fn the_fit_sentence_tells_what_is_lost() {
        let layout = sample::ansi_60(false);
        assert!(compat(&effect("E"), Some(&layout)).ok);
        let fits = compat(&painted(&[KeyId::KeyA]), Some(&layout));
        assert!(fits.ok && fits.text.starts_with("Fits your"), "{fits:?}");
        let lacks = compat(&painted(&[KeyId::F1, KeyId::Numpad1]), Some(&layout));
        assert!(
            lacks.warn && lacks.text.starts_with("2 painted keys are not"),
            "{lacks:?}"
        );
        assert!(!compat(&painted(&[KeyId::KeyA]), None).ok);
    }

    #[test]
    fn keys_the_keyboard_lacks_are_placed_and_counted() {
        let layout = sample::ansi_60(false);
        assert_eq!(to_map(&effect("E"), &layout), 0);
        assert_eq!(to_map(&painted(&[KeyId::KeyA]), &layout), 0);
        let wide = painted(&[KeyId::KeyA, KeyId::F1, KeyId::Numpad1]);
        assert!(to_map(&wide, &layout) > 0);
        // Keys no rule places stay in the layers (harmless here, useful on another board); nothing errors.
        let placed = mapped(&wide, &layout).unwrap();
        assert!(
            wide.used_keys()
                .iter()
                .all(|k| placed.used_keys().contains(k))
        );
        assert_eq!(mapped(&effect("E"), &layout).unwrap(), effect("E"));
    }

    #[test]
    fn trying_a_preset_builds_what_the_keyboard_shows() {
        let mut draft = Profile::new(ProfileId::new("work").unwrap(), "Work");
        draft.layers = vec![Layer::new(EffectSpec::default_for(EffectKind::Wave))];
        let ripple = built_in("builtin/effect/ember-ripple");
        let trial = trial_profile(&draft, &ripple).unwrap();
        assert_eq!(trial.id, draft.id);
        assert_eq!(trial.layers.len(), 2);
        assert_eq!(
            trial.layers[0].effect.kind(),
            EffectKind::Ripple,
            "a typing effect goes on top"
        );
        let aurora = built_in("builtin/profile/aurora");
        let trial = trial_profile(&draft, &aurora).unwrap();
        assert_eq!(
            (trial.id, trial.name),
            (draft.id.clone(), draft.name.clone())
        );
        assert_eq!(trial.layers, aurora.layers);
        draft.layers = vec![Layer::new(EffectSpec::solid(Rgb::BLACK)); 16];
        assert!(
            trial_profile(&draft, &ripple).is_none(),
            "no room for a 17th layer"
        );
    }

    #[test]
    fn the_save_dialog_blames_the_field_and_keeps_the_layout_only_for_keys() {
        let layout = sample::ansi_60(false);
        let layer = Layer::new(EffectSpec::solid(Rgb::new(9, 9, 9)));
        let form = |name: &str| Form {
            name: name.into(),
            ..Form::default()
        };
        assert_eq!(
            build(Subject::Layer(&layer), &form("  "), Some(&layout))
                .unwrap_err()
                .0,
            Field::Name
        );
        let long = Form {
            description: "x".repeat(281),
            ..form("Ok")
        };
        assert_eq!(
            build(Subject::Layer(&layer), &long, Some(&layout))
                .unwrap_err()
                .0,
            Field::Description
        );
        let many = Form {
            tags: (0..9).map(|i| format!("t{i}")).collect(),
            ..form("Ok")
        };
        assert_eq!(
            build(Subject::Layer(&layer), &many, None).unwrap_err().0,
            Field::Tags
        );
        let ok = build(Subject::Layer(&layer), &form(" Plain "), Some(&layout)).unwrap();
        assert_eq!(ok.name, "Plain");
        assert!(ok.layout.is_none(), "no painted key, no layout");
        let paint = Layer::new(EffectSpec::Paint {
            keys: [(KeyId::KeyA, Rgb::WHITE)].into(),
        });
        let keyed = build(Subject::Layer(&paint), &form("Keys"), Some(&layout)).unwrap();
        assert_eq!(keyed.layout.unwrap().id, layout.id);
        assert_eq!(
            build(Subject::Layer(&paint), &form("Keys"), None)
                .unwrap_err()
                .0,
            Field::Other
        );
    }

    #[test]
    fn the_detail_lines_say_what_it_is_and_what_is_in_it_without_size_or_board() {
        assert_eq!(subline(Kind::Profile, Some("kiko")), "Profile · by kiko");
        assert_eq!(subline(Kind::Effect, Some("kiko")), "Effect · by kiko");
        assert_eq!(subline(Kind::Profile, None), "Profile");
        assert_eq!(
            detail_facts(&built_in("builtin/profile/wasd-focus")),
            ("Layers", "Per-key paint, Static color".to_owned())
        );
        assert_eq!(
            detail_facts(&built_in("builtin/effect/ocean-wave")),
            ("Effect", "Wave · 3 colors · speed 0.8×".to_owned())
        );
        // A still effect has no speed to say.
        assert_eq!(
            detail_facts(&effect("Plain")),
            ("Effect", "Static color · 1 color".to_owned())
        );
    }

    #[test]
    fn a_preset_is_drawn_as_made_only_when_the_keyboard_lacks_its_keys() {
        let sixty = layout_of("wooting/60he-ansi");
        let full = layout_of("wooting/two-he-iso");
        let wide = painted_on("wooting/two-he-iso", &[KeyId::Escape, KeyId::NumpadEnter]);
        let made = as_made_layout(&wide, &sixty).expect("the numpad is not on a 60 %");
        assert_eq!(made.id, full.id);
        assert!(as_made_layout(&wide, &full).is_none(), "nothing is missing");
        assert!(as_made_layout(&effect("Plain"), &sixty).is_none());
        // A layout this build does not know cannot be drawn: the keyboard stands in.
        let lost = painted_on("nobody/never", &[KeyId::NumpadEnter]);
        assert!(as_made_layout(&lost, &sixty).is_none());
    }

    #[test]
    fn built_ins_are_the_files_of_the_repo_and_are_shareable() {
        let entries = builtin();
        assert_eq!(entries.len(), builtin_ids().len());
        assert_eq!(entries.len(), 33);
        assert_eq!(entries[0].key, "builtin/profile/aurora");
        assert!(entries.iter().all(|e| e.source == Source::BuiltIn));
        for e in &entries {
            let p = e.preset().unwrap();
            p.validate_for_sharing().unwrap();
            assert!(!detail_facts(p).1.is_empty());
            assert!(subline(p.kind, p.meta.author.as_deref()).ends_with("by led-setter"));
        }
        assert_eq!(
            all_tags(&entries),
            [
                "animated", "calm", "cool", "gaming", "neon", "pastel", "reactive", "still", "warm"
            ]
        );
        assert!(is_reactive(&built_in("builtin/effect/ember-ripple")));
        assert!(!is_reactive(&built_in("builtin/profile/aurora")));
    }
}
