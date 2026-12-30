//! The presets the GUI lists: the built-in ones and "Yours" (files in the presets folder), plus the filters and the
//! sentences the Presets screen shows. Plain Rust: the screens and the daemon are not involved (`docs/PRESETS.md`).
//!
//! The GUI is the only writer of the folder (atomic: `<file>.tmp`, then rename). A file that cannot be read stays in
//! the list as an entry that says why, so a bad file is visible and can be deleted, never a crash.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

use led_core::{
    APP_VERSION, KeyId, Layer, Layout, Profile,
    preset::{LayoutRef, Meta, ONLINE_PRESET_LIMIT, Preset, PresetError, PresetId},
    preset_index::IndexEntry,
    preset_map::{MapError, Resolution, ResolveOptions, apply_map, resolve},
    profile::PROFILE_JSON_LIMIT,
};

use crate::online::Failure;

/// More files than this in the folder are not read, and no more are saved.
const MAX_FILES: usize = 500;
/// A preset's name, as a profile's.
const MAX_NAME_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    BuiltIn,
    Yours,
    Online,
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
    pub index: Arc<IndexEntry>,
    pub fetch: Fetch,
}

/// Why a file is listed but cannot be used.
#[derive(Debug, Clone)]
pub struct Unreadable {
    pub why: String,
    /// Made by a newer Lampkey: greyed with "Needs a newer Lampkey", not a damaged file.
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
    pub item: Result<Arc<Preset>, Unreadable>,
    /// Set on every online entry.
    pub online: Option<Remote>,
    /// The day it was added, in days since 1970; of an own one, the day its file was written.
    pub day: Option<i64>,
}

impl Entry {
    pub fn preset(&self) -> Option<&Preset> {
        self.item.as_deref().ok()
    }

    /// An online preset whose file is not here yet: shown from the index, nothing to add or try.
    pub fn is_remote_only(&self) -> bool {
        self.item.is_err() && self.online.is_some()
    }
}

/// What one reading of the folder found.
#[derive(Default)]
pub struct Yours {
    pub(crate) entries: Vec<Entry>,
    /// Files over the limit that were not read.
    pub(crate) left_out: usize,
}

/// One reading of the folder, on whatever thread the host picks.
pub type ReadYours = Box<dyn FnOnce() -> Yours + Send>;

/// The presets folder. A missing folder is an empty list.
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The `.json` files, by file name.
    fn files(&self) -> Vec<PathBuf> {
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
        files
    }

    /// Every file up to the limit, by name. Damaged or newer files are entries with the reason.
    pub fn read(&self) -> Yours {
        let mut files = self.files();
        let left_out = files.len().saturating_sub(MAX_FILES);
        files.truncate(MAX_FILES);
        let mut entries: Vec<Entry> = files.into_iter().map(read_entry).collect();
        sort_by_name(&mut entries);
        Yours { entries, left_out }
    }

    /// Writes `preset` to a new file named after it (`night-shift.json`, then `night-shift-2.json`), atomically.
    pub fn save(&self, preset: &Preset) -> io::Result<Entry> {
        let json = preset.to_json().map_err(io::Error::other)?;
        // One more would be left out of the list, unseen.
        if self.files().len() >= MAX_FILES {
            return Err(io::Error::other(format!(
                "Yours already holds {MAX_FILES} presets"
            )));
        }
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
            day: written_on(&file),
            file: Some(file),
            title: preset.name.clone(),
            item: Ok(Arc::new(preset.clone())),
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
            item: Ok(Arc::new(preset)),
            ..entry.clone()
        })
    }

    pub fn author(&self) -> String {
        crate::author::read(&self.dir)
    }
}

/// By preset name, so the list does not depend on the file names.
pub fn sort_by_name(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|e| e.title.to_lowercase());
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
        day: written_on(&file),
        file: Some(file),
        item: item.map(Arc::new),
        online: None,
    }
}

fn written_on(file: &Path) -> Option<i64> {
    let written = fs::metadata(file).ok()?.modified().ok()?;
    let since = written.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_secs() / 86_400).ok()
}

/// The days from 1970 to a date as the index has it, `2026-12-20`.
pub fn day_of(date: &str) -> Option<i64> {
    let mut parts = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // Years that begin in March: the leap day is the last one.
    let (year, month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * month + 2) / 5 + day - 1;
    Some(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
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
                    item: Ok(Arc::new(preset)),
                    online: None,
                    day: led_core::preset_builtin::builtin_added(&id.to_string()).and_then(day_of),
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

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The layout a preset was made on, the way Choose keys finds it: the target itself when the ids match, else
/// the layout as data. Only an id no build knows gets one without keys, so only key names can match.
pub(crate) fn source_layout(preset: &Preset, target: &Layout) -> Layout {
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

fn plan(preset: &Preset, source: &Layout, target: &Layout) -> Resolution {
    resolve(
        source,
        target,
        &preset.used_keys(),
        ResolveOptions::default(),
    )
}

/// Used keys the keyboard lacks and no rule places ("Not mapped"): when this is above 0 Choose keys opens
/// (`docs/PRESETS.md` 5.1). `source` gives the layout it was made on ([`source_layout`]); it is asked only when a key
/// is missing.
pub fn unplaced(preset: &Preset, target: &Layout, source: impl FnOnce() -> Layout) -> Vec<KeyId> {
    if !preset.needs_mapping() || preset.used_keys().iter().all(|&k| target.covers(k)) {
        return Vec::new();
    }
    plan(preset, &source(), target).unmapped().collect()
}

/// `preset` with its keys placed on `target` as `resolve` suggests, nothing dropped.
pub fn mapped(preset: &Preset, target: &Layout) -> Result<Preset, MapError> {
    if !preset.needs_mapping() {
        return Ok(preset.clone());
    }
    let map = plan(preset, &source_layout(preset, target), target).initial_map();
    let layers = apply_map(&preset.layers, &map, &BTreeSet::new())?;
    Ok(Preset {
        layers,
        ..preset.clone()
    })
}

pub enum Subject<'a> {
    Profile(&'a Profile),
    Layer(&'a Layer),
}

/// A preset of `subject` under `name`, ready to share (`validate_for_sharing`), or why it cannot be saved.
pub fn build(
    subject: Subject<'_>,
    name: &str,
    author: &str,
    layout: Option<&Layout>,
) -> Result<Preset, String> {
    let name = name.trim();
    if !(1..=MAX_NAME_CHARS).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err("Use 1 to 64 characters".to_owned());
    }
    let mut meta = Meta {
        author: Some(author.trim().to_owned()).filter(|a| !a.is_empty()),
        description: None,
        tags: Vec::new(),
        // The old name on purpose: an identifier in saved files, which every release strips to get the version.
        app: Some(format!("led-setter-{APP_VERSION}")),
    };
    match meta.validate() {
        Ok(()) => {}
        // A build number the file format does not accept: the file then says nothing about its maker.
        Err(PresetError::App) => meta.app = None,
        Err(e) => return Err(e.to_string()),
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
        return Err("Connect a keyboard to save a preset that paints keys.".to_owned());
    }
    preset.validate_for_sharing().map_err(|e| e.to_string())?;
    Ok(preset)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectSpec, Rgb, preset::LayoutRef};

    use super::*;
    use crate::sample;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lampkey-presets-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn effect(name: &str) -> Preset {
        let layer = Layer::new(EffectSpec::solid(Rgb::new(1, 2, 3)));
        Preset::from_layer(&layer, name, Meta::default(), None)
    }

    #[test]
    fn a_date_is_the_days_since_1970() {
        assert_eq!(day_of("1970-01-01"), Some(0));
        assert_eq!(day_of("2000-03-01"), Some(11_017));
        assert_eq!(day_of("2026-12-20"), Some(20_807));
        assert_eq!(day_of("soon"), None);
    }

    #[test]
    fn a_full_folder_takes_no_more_and_says_how_many_it_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_owned());
        for n in 0..MAX_FILES {
            fs::write(dir.path().join(format!("{n:03}.json")), "{}").unwrap();
        }
        assert!(store.save(&effect("One more")).is_err());
        assert_eq!(store.read().left_out, 0);
        fs::write(dir.path().join("zz.json"), "{}").unwrap();
        assert_eq!(store.read().left_out, 1);
    }

    fn to_map(preset: &Preset, target: &Layout) -> usize {
        unplaced(preset, target, || source_layout(preset, target)).len()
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
        assert_eq!(store.read().entries.len(), 6);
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
        assert!(
            store.read().entries.is_empty(),
            "a missing folder is an empty list"
        );
        let a = store.save(&effect("Night shift")).unwrap();
        let b = store.save(&effect("Night shift")).unwrap();
        assert_eq!(a.key, "yours/night-shift.json");
        assert_eq!(b.key, "yours/night-shift-2.json");
        let loaded = store.read().entries;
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
        assert!(store.read().entries.is_empty());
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
        let loaded = store.read().entries;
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
        assert!(store.read().entries.is_empty());
        let back = store.save(entry.preset().unwrap()).unwrap();
        assert_eq!(back.key, "yours/night-drive.json");
        assert_eq!(store.read().entries[0].preset(), Some(&preset));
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
        let entries = store.read().entries;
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
        let entries = Store::new(dir.clone()).read().entries;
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
        crate::author::write(&dir, "  kiko ");
        assert_eq!(store.author(), "kiko");
        assert!(store.read().entries.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_name_follows_the_slug_rules() {
        assert_eq!(file_stem("Night shift!"), "night-shift");
        assert_eq!(file_stem("  --A  B-- "), "a-b");
        assert_eq!(file_stem("???"), "preset");
        assert_eq!(file_stem(&"a".repeat(60)).len(), 48);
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
    fn a_saved_preset_needs_a_name_and_keeps_the_layout_only_for_keys() {
        let layout = sample::ansi_60(false);
        let layer = Layer::new(EffectSpec::solid(Rgb::new(9, 9, 9)));
        assert!(build(Subject::Layer(&layer), "  ", "", Some(&layout)).is_err());
        assert!(build(Subject::Layer(&layer), &"x".repeat(65), "", None).is_err());
        let ok = build(Subject::Layer(&layer), " Plain ", "kiko", Some(&layout)).unwrap();
        assert_eq!(
            (ok.name.as_str(), ok.meta.author.as_deref()),
            ("Plain", Some("kiko"))
        );
        assert!(ok.layout.is_none(), "no painted key, no layout");
        let paint = Layer::new(EffectSpec::Paint {
            keys: [(KeyId::KeyA, Rgb::WHITE)].into(),
        });
        let keyed = build(Subject::Layer(&paint), "Keys", "", Some(&layout)).unwrap();
        assert_eq!(keyed.layout.unwrap().id, layout.id);
        assert!(build(Subject::Layer(&paint), "Keys", "", None).is_err());
    }

    #[test]
    fn built_ins_are_the_files_of_the_repo_and_are_shareable() {
        let entries = builtin();
        assert_eq!(entries.len(), builtin_ids().len());
        assert_eq!(entries.len(), led_core::preset_builtin::BUILTIN_COUNT);
        assert_eq!(entries[0].key, "builtin/profile/aurora");
        assert!(entries.iter().all(|e| e.source == Source::BuiltIn));
        for e in &entries {
            let p = e.preset().unwrap();
            p.validate_for_sharing().unwrap();
            assert_eq!(p.meta.author.as_deref(), Some("Lampkey"));
        }
    }
}
