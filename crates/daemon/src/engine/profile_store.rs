//! `profiles\<id>.json` and `settings.json` (architecture section 7). The daemon is the only writer; every write is
//! atomic. A corrupt profile is renamed `.bad` and the others still load. A file with a newer schema, or one that
//! cannot be read now, is skipped and never overwritten, and a choice that names it is kept for the next start. There
//! is always at least one profile.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use led_core::{
    EffectSpec, Layer, Profile, ProfileId, Settings,
    profile::{FIRST_COLOR, PROFILE_JSON_LIMIT, ProfileSummary, fit_name},
    profile_file::{ProfileFile, SETTINGS_SCHEMA, SettingsFile, StoreError},
};

use super::store::{quarantine, write_text_atomic};

pub struct ProfileStore {
    /// `None`: nothing is read or written (no config dir).
    dir: Option<PathBuf>,
    settings_path: Option<PathBuf>,
    profiles: BTreeMap<ProfileId, Profile>,
    /// Ids whose file is there and was not loaded: never overwritten, never reused.
    skipped: BTreeSet<ProfileId>,
    /// The folder itself could not be listed.
    unread: bool,
    active: ProfileId,
    /// The active choice in the file while `active` only stands in for it: what is written back.
    remembered: Option<ProfileId>,
    /// A look was chosen in this run.
    chosen: bool,
    settings: Settings,
    settings_file: FileState,
}

/// Whether `settings.json` may be written.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum FileState {
    #[default]
    Writable,
    /// From a newer version: kept as it is.
    Newer,
    /// Could not be read at the start: nothing is written over it before it has been read.
    Unread,
}

impl ProfileStore {
    pub fn load(dir: Option<PathBuf>, settings_path: Option<PathBuf>) -> Self {
        let found = dir.as_deref().map(read_profiles).unwrap_or_default();
        let (file, settings_file) = settings_path
            .as_deref()
            .map(read_settings)
            .unwrap_or_default();
        let mut store = Self {
            dir,
            settings_path,
            active: ProfileId::new("none").expect("a valid id"),
            remembered: None,
            chosen: false,
            profiles: found.profiles,
            skipped: found.skipped,
            unread: found.unread,
            settings: file.settings,
            settings_file,
        };
        // With files that could not be read, the stand-in stays in memory: this may not be a first start.
        let partial = store.unread || !store.skipped.is_empty();
        if store.profiles.is_empty() {
            let default = store.default_profile();
            if !partial {
                match store.write_profile(&default) {
                    Ok(()) => log::info!("first start: made the profile {:?}", default.name),
                    Err(e) => log::warn!("cannot save the default profile: {e}"),
                }
            }
            store.profiles.insert(default.id.clone(), default);
        }
        let wanted = file.active_profile;
        match wanted.as_ref().filter(|id| store.profiles.contains_key(id)) {
            Some(id) => store.active = id.clone(),
            None => {
                store.active = store.first_id();
                if wanted
                    .as_ref()
                    .is_some_and(|id| store.unread || store.skipped.contains(id))
                {
                    store.remembered = wanted;
                } else if !store.unread && store.settings_file == FileState::Writable {
                    let _ = store.save_settings().inspect_err(|e| log::warn!("{e}"));
                }
            }
        }
        store
    }

    pub fn skipped(&self) -> Vec<ProfileId> {
        self.skipped.iter().cloned().collect()
    }

    pub fn unread(&self) -> bool {
        self.unread
    }

    /// Reads a `settings.json` that could not be read before. True when the settings changed with it.
    pub fn reread_settings(&mut self) -> bool {
        if self.settings_file != FileState::Unread {
            return false;
        }
        let Some(path) = &self.settings_path else {
            return false;
        };
        let (file, state) = read_settings(path);
        if state == FileState::Unread {
            return false;
        }
        self.settings_file = state;
        // The keyboard keeps the look it shows; the file keeps its choice until one is made here.
        if !self.chosen {
            self.remembered = file.active_profile;
        }
        // What was changed meanwhile stays on top of the file.
        let merged = self
            .settings
            .changed_since(&Settings::default(), &file.settings);
        let changed = self.settings != merged;
        self.settings = merged;
        changed
    }

    fn default_profile(&self) -> Profile {
        let mut profile = Profile::new(self.fresh_id(), "Default");
        profile.layers = vec![Layer::new(EffectSpec::solid(FIRST_COLOR))];
        profile
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn active_id(&self) -> &ProfileId {
        &self.active
    }

    pub fn active(&self) -> &Profile {
        &self.profiles[&self.active]
    }

    pub fn get(&self, id: &ProfileId) -> Option<&Profile> {
        self.profiles.get(id)
    }

    /// By name (case-insensitive), then id.
    pub fn ordered(&self) -> Vec<&Profile> {
        let mut list: Vec<&Profile> = self.profiles.values().collect();
        list.sort_by_key(|p| (p.name.to_lowercase(), p.id.clone()));
        list
    }

    pub fn summaries(&self) -> Vec<ProfileSummary> {
        self.ordered().into_iter().map(Profile::summary).collect()
    }

    fn first_id(&self) -> ProfileId {
        self.ordered()
            .first()
            .map(|p| p.id.clone())
            .expect("there is always a profile")
    }

    /// An id no profile or newer-schema file has.
    fn fresh_id(&self) -> ProfileId {
        loop {
            let id = new_id();
            if !self.profiles.contains_key(&id) && !self.skipped.contains(&id) {
                return id;
            }
        }
    }

    fn profile_path(&self, id: &ProfileId) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(format!("{id}.json")))
    }

    fn write_profile(&self, profile: &Profile) -> Result<(), String> {
        let Some(path) = self.profile_path(&profile.id) else {
            return Ok(());
        };
        let json = ProfileFile::from_profile(profile)
            .to_json()
            .map_err(|e| e.to_string())?;
        write_text_atomic(&path, &json).map_err(|e| format!("cannot save {}: {e}", path.display()))
    }

    fn save_settings(&mut self) -> Result<(), String> {
        self.reread_settings();
        let Some(path) = &self.settings_path else {
            return Ok(());
        };
        match self.settings_file {
            FileState::Writable => {}
            FileState::Newer => {
                return Err("settings.json comes from a newer version and is left alone".into());
            }
            FileState::Unread => {
                return Err(format!(
                    "cannot read {}, so it is left alone",
                    path.display()
                ));
            }
        }
        let file = SettingsFile {
            schema: SETTINGS_SCHEMA,
            active_profile: Some(self.remembered.as_ref().unwrap_or(&self.active).clone()),
            settings: self.settings.clone(),
        };
        let json = file.to_json().map_err(|e| e.to_string())?;
        write_text_atomic(path, &json).map_err(|e| format!("cannot save {}: {e}", path.display()))
    }

    /// Validates `json` as a profile file and saves it as a new profile. A name that is taken gets " 2", " 3", ...
    pub fn import(&mut self, json: &str) -> Result<Profile, String> {
        let mut profile = ProfileFile::from_json(json)
            .and_then(|file| file.into_profile(self.fresh_id()))
            .map_err(|e| e.to_string())?;
        profile.name = self.unique_name(&profile.name);
        self.insert(profile)
    }

    pub fn rename(&mut self, id: &ProfileId, name: &str) -> Result<(), String> {
        let mut profile = self.existing(id)?.clone();
        profile.name = name.to_owned();
        profile.validate().map_err(|e| e.to_string())?;
        self.write_profile(&profile)?;
        self.profiles.insert(profile.id.clone(), profile);
        Ok(())
    }

    /// Writes `profile` over the saved one, which must exist.
    pub fn save(&mut self, profile: Profile) -> Result<(), String> {
        self.existing(&profile.id)?;
        profile.validate().map_err(|e| e.to_string())?;
        self.write_profile(&profile)?;
        self.profiles.insert(profile.id.clone(), profile);
        Ok(())
    }

    /// Removes a profile. The active one makes the first remaining profile active. The last one stays.
    pub fn delete(&mut self, id: &ProfileId) -> Result<(), String> {
        self.existing(id)?;
        if self.profiles.len() == 1 {
            return Err("the last look cannot be deleted".into());
        }
        if let Some(path) = self.profile_path(id) {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("cannot delete {}: {e}", path.display())),
            }
        }
        self.profiles.remove(id);
        // It is gone either way: a choice that cannot be written now is written at the next switch.
        if self.active == *id {
            self.active = self.first_id();
            let _ = self.save_settings().inspect_err(|e| log::warn!("{e}"));
        }
        Ok(())
    }

    /// The change holds for this run even when the file cannot be written; the error says so.
    pub fn set_active(&mut self, id: &ProfileId) -> Result<(), String> {
        self.existing(id)?;
        self.chosen = true;
        if self.active == *id && self.remembered.take().is_none() {
            return Ok(());
        }
        self.remembered = None;
        self.active = id.clone();
        self.save_settings()
    }

    /// Validates, applies and saves. The change holds for this run even when the file cannot be written.
    pub fn set_settings(&mut self, settings: Settings) -> Result<(), String> {
        settings.validate().map_err(|e| e.to_string())?;
        let before = self.settings.clone();
        // Asked for on top of the defaults: only what differs from them goes on top of the file.
        let settings = if self.reread_settings() {
            settings.changed_since(&before, &self.settings)
        } else {
            settings
        };
        if settings == self.settings {
            return Ok(());
        }
        self.settings = settings;
        self.save_settings()
    }

    fn existing(&self, id: &ProfileId) -> Result<&Profile, String> {
        self.profiles
            .get(id)
            .ok_or_else(|| format!("no such look: {id}"))
    }

    fn insert(&mut self, profile: Profile) -> Result<Profile, String> {
        profile.validate().map_err(|e| e.to_string())?;
        self.write_profile(&profile)?;
        self.profiles.insert(profile.id.clone(), profile.clone());
        Ok(profile)
    }

    fn unique_name(&self, name: &str) -> String {
        let taken = |candidate: &str| {
            self.profiles
                .values()
                .any(|p| p.name.to_lowercase() == candidate.to_lowercase())
        };
        if !taken(name) {
            return name.to_owned();
        }
        (2..)
            .map(|n| fit_name(name, &format!(" {n}")))
            .find(|candidate| !taken(candidate))
            .expect("some number is free")
    }
}

/// A random UUID (v4) as text. Random enough without a dependency: `RandomState` is seeded by the OS.
fn new_id() -> ProfileId {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let part = || RandomState::new().build_hasher().finish();
    let (a, b) = (part(), part());
    let bytes: Vec<u8> = a.to_be_bytes().into_iter().chain(b.to_be_bytes()).collect();
    let (hi, lo) = (
        u64::from_be_bytes(bytes[..8].try_into().expect("8 bytes")),
        u64::from_be_bytes(bytes[8..].try_into().expect("8 bytes")),
    );
    let hi = (hi & 0xFFFF_FFFF_FFFF_0FFF) | 0x0000_0000_0000_4000; // version 4
    let lo = (lo & 0x3FFF_FFFF_FFFF_FFFF) | 0x8000_0000_0000_0000; // variant 10
    let text = format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        hi >> 32,
        (hi >> 16) & 0xFFFF,
        hi & 0xFFFF,
        lo >> 48,
        lo & 0xFFFF_FFFF_FFFF
    );
    ProfileId::new(text).expect("a UUID is a valid id")
}

enum Unreadable {
    /// A newer schema: leave the file alone.
    Newer(u32),
    /// Not a valid profile: move it aside.
    Corrupt(String),
    /// Could not be read at all (locked by another program, say): skip it, keep it.
    Io(String),
}

#[derive(Default)]
struct Found {
    profiles: BTreeMap<ProfileId, Profile>,
    skipped: BTreeSet<ProfileId>,
    unread: bool,
}

fn read_profiles(dir: &Path) -> Found {
    let mut found = Found::default();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                log::warn!("cannot read {}: {e}", dir.display());
                found.unread = true;
            }
            return found;
        }
    };
    for entry in entries {
        let Ok(entry) = entry else {
            found.unread = true;
            continue;
        };
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue; // `.bad`, `.tmp` and strangers
        }
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| ProfileId::new(s).ok())
        else {
            log::warn!("{}: not a profile file name, ignored", path.display());
            continue;
        };
        match read_profile(&path, &id) {
            Ok(profile) => {
                found.profiles.insert(id, profile);
            }
            Err(Unreadable::Newer(schema)) => {
                log::warn!(
                    "{} has schema {schema}: skipped and left alone",
                    path.display()
                );
                found.skipped.insert(id);
            }
            Err(Unreadable::Corrupt(why)) => {
                log::warn!("{}: {why}", path.display());
                quarantine(&path);
            }
            Err(Unreadable::Io(why)) => {
                log::warn!("cannot read {}: {why}", path.display());
                found.skipped.insert(id);
            }
        }
    }
    found
}

fn read_profile(path: &Path, id: &ProfileId) -> Result<Profile, Unreadable> {
    let io_error = |e: io::Error| match e.kind() {
        io::ErrorKind::InvalidData => Unreadable::Corrupt(e.to_string()),
        _ => Unreadable::Io(e.to_string()),
    };
    let size = fs::metadata(path).map_err(io_error)?.len();
    if size > PROFILE_JSON_LIMIT as u64 {
        return Err(Unreadable::Corrupt(format!("{size} bytes is too large")));
    }
    let json = fs::read_to_string(path).map_err(io_error)?;
    ProfileFile::parse(id.clone(), &json).map_err(|e| match e {
        StoreError::UnknownSchema { found, .. } => Unreadable::Newer(found),
        other => Unreadable::Corrupt(other.to_string()),
    })
}

/// The file, and whether it may be written back. Missing: defaults. Corrupt: moved aside, defaults.
fn read_settings(path: &Path) -> (SettingsFile, FileState) {
    let defaults = |state| (SettingsFile::default(), state);
    match fs::read_to_string(path) {
        Ok(json) => match SettingsFile::from_disk(&json) {
            Ok((file, put_back)) => {
                for field in put_back {
                    log::warn!(
                        "{}: {field} is not one of the idle times, so it is the default",
                        path.display()
                    );
                }
                (file, FileState::Writable)
            }
            Err(StoreError::UnknownSchema { found, .. }) => {
                log::warn!(
                    "{} has schema {found}: ignored and left alone",
                    path.display()
                );
                defaults(FileState::Newer)
            }
            Err(e) => {
                log::warn!("{}: {e}", path.display());
                quarantine(path);
                defaults(FileState::Writable)
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => defaults(FileState::Writable),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            log::warn!("{}: {e}", path.display());
            quarantine(path);
            defaults(FileState::Writable)
        }
        Err(e) => {
            log::warn!("cannot read {}: {e}", path.display());
            defaults(FileState::Unread)
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{
        KeyId, Rgb,
        settings::{OnExit, Theme},
    };

    use led_core::effect::MAX_NAME_CHARS;

    use super::*;
    use crate::engine::store::sibling;

    struct Dirs {
        _tmp: tempfile::TempDir,
        profiles: PathBuf,
        settings: PathBuf,
    }

    fn dirs() -> Dirs {
        let tmp = tempfile::tempdir().unwrap();
        Dirs {
            profiles: tmp.path().join("cfg").join("profiles"),
            settings: tmp.path().join("cfg").join("settings.json"),
            _tmp: tmp,
        }
    }

    fn open(d: &Dirs) -> ProfileStore {
        ProfileStore::load(Some(d.profiles.clone()), Some(d.settings.clone()))
    }

    fn id(s: &str) -> ProfileId {
        ProfileId::new(s).unwrap()
    }

    fn file_json(name: &str) -> String {
        ProfileFile::from_profile(&Profile::new(id("x"), name))
            .to_json()
            .unwrap()
    }

    /// A new saved look with one Static layer.
    fn create(store: &mut ProfileStore, name: &str) -> Result<Profile, String> {
        let profile = Profile::new(store.fresh_id(), name);
        profile.validate().map_err(|e| e.to_string())?;
        store.insert(profile)
    }

    fn names(store: &ProfileStore) -> Vec<String> {
        store.ordered().iter().map(|p| p.name.clone()).collect()
    }

    #[test]
    fn first_run_makes_a_default_profile_and_remembers_it() {
        let d = dirs();
        let store = open(&d);
        assert_eq!(names(&store), ["Default"]);
        assert_eq!(store.active().name, "Default");
        assert!(matches!(
            store.active().layers[0].effect,
            EffectSpec::Static { .. }
        ));
        let files: Vec<_> = fs::read_dir(&d.profiles).unwrap().flatten().collect();
        assert_eq!(files.len(), 1, "one file, no leftover temp file");
        assert!(d.settings.exists(), "the active choice is stored");

        let again = open(&d);
        assert_eq!(again.active_id(), store.active_id());
        assert_eq!(names(&again), ["Default"], "no second default");
    }

    #[test]
    fn without_a_config_dir_the_default_lives_in_memory() {
        let store = ProfileStore::load(None, None);
        assert_eq!(names(&store), ["Default"]);
    }

    #[test]
    fn profiles_and_the_active_choice_survive_a_restart() {
        let d = dirs();
        let mut store = open(&d);
        let made = create(&mut store, "Gaming").unwrap();
        let mut edited = made.clone();
        edited.brightness = 0.5;
        edited.fps = Some(60);
        store.save(edited.clone()).unwrap();
        store.set_active(&made.id).unwrap();
        let s = Settings {
            fps_cap: 60,
            on_exit: OnExit::Keep,
            theme: Theme::Light,
            ..Settings::default()
        };
        store.set_settings(s.clone()).unwrap();

        let again = open(&d);
        assert_eq!(names(&again), ["Default", "Gaming"]);
        assert_eq!(again.active_id(), &made.id);
        assert_eq!(again.get(&made.id), Some(&edited));
        assert_eq!(*again.settings(), s);
    }

    #[test]
    fn the_list_is_sorted_by_name_ignoring_case() {
        let mut store = ProfileStore::load(None, None);
        for n in ["zeta", "Alpha", "beta"] {
            create(&mut store, n).unwrap();
        }
        assert_eq!(names(&store), ["Alpha", "beta", "Default", "zeta"]);
        let summaries = store.summaries();
        assert_eq!(summaries[0].name, "Alpha");
    }

    #[test]
    fn a_wrong_idle_time_edited_by_hand_costs_only_that_setting() {
        let d = dirs();
        let mut store = open(&d);
        let made = create(&mut store, "Night").unwrap();
        store.set_active(&made.id).unwrap();
        store
            .set_settings(Settings {
                sleep: true,
                off_after: 30,
                ..Settings::default()
            })
            .unwrap();
        let json = fs::read_to_string(&d.settings).unwrap();
        let edited = json.replace("\"dim_after\": 5", "\"dim_after\": 7");
        assert_ne!(edited, json);
        fs::write(&d.settings, edited).unwrap();

        let again = open(&d);
        assert!(!sibling(&d.settings, ".bad").exists());
        assert_eq!(again.active_id(), &made.id);
        let s = again.settings();
        assert_eq!((s.sleep, s.dim_after, s.off_after), (true, 5, 30));
    }

    #[test]
    fn a_corrupt_profile_is_quarantined_and_the_others_load() {
        let d = dirs();
        fs::create_dir_all(&d.profiles).unwrap();
        fs::write(d.profiles.join("good.json"), file_json("Good")).unwrap();
        fs::write(d.profiles.join("broken.json"), "{ not json").unwrap();
        // Valid JSON that fails validation counts as corrupt too.
        let invalid = r#"{"schema":1,"name":"","brightness":2.0,"layers":[]}"#;
        fs::write(d.profiles.join("invalid.json"), invalid).unwrap();

        let store = open(&d);
        assert_eq!(names(&store), ["Good"]);
        for bad in ["broken", "invalid"] {
            let path = d.profiles.join(format!("{bad}.json"));
            assert!(!path.exists());
            assert!(sibling(&path, ".bad").exists());
        }
        assert_eq!(
            fs::read_to_string(d.profiles.join("broken.json.bad")).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn an_oversize_profile_is_quarantined_without_being_read() {
        let d = dirs();
        fs::create_dir_all(&d.profiles).unwrap();
        fs::write(
            d.profiles.join("big.json"),
            " ".repeat(PROFILE_JSON_LIMIT + 1),
        )
        .unwrap();
        let store = open(&d);
        assert_eq!(names(&store), ["Default"]);
        assert!(d.profiles.join("big.json.bad").exists());
    }

    #[test]
    fn a_newer_schema_is_skipped_and_never_overwritten() {
        let d = dirs();
        fs::create_dir_all(&d.profiles).unwrap();
        let newer = r#"{"schema":99,"name":"Future","layers":"changed shape"}"#;
        fs::write(d.profiles.join("future.json"), newer).unwrap();
        fs::write(d.profiles.join("now.json"), file_json("Now")).unwrap();

        let mut store = open(&d);
        assert_eq!(names(&store), ["Now"]);
        // Nothing the store does touches the file, not even a new profile or a restart.
        create(&mut store, "More").unwrap();
        drop(store);
        let again = open(&d);
        assert_eq!(names(&again), ["More", "Now"]);
        assert_eq!(
            fs::read_to_string(d.profiles.join("future.json")).unwrap(),
            newer
        );
        assert!(!d.profiles.join("future.json.bad").exists());
    }

    #[test]
    fn only_a_newer_file_still_leaves_a_default_profile() {
        let d = dirs();
        fs::create_dir_all(&d.profiles).unwrap();
        fs::write(
            d.profiles.join("future.json"),
            r#"{"schema":99,"name":"Future"}"#,
        )
        .unwrap();
        let store = open(&d);
        assert_eq!(names(&store), ["Default"]);
        assert_ne!(store.active_id().as_str(), "future");
    }

    #[test]
    fn files_that_are_not_profiles_are_ignored() {
        let d = dirs();
        fs::create_dir_all(&d.profiles).unwrap();
        fs::write(d.profiles.join("notes.txt"), "x").unwrap();
        fs::write(d.profiles.join("a b.json"), file_json("Spaced")).unwrap();
        fs::write(d.profiles.join("old.json.bad"), "x").unwrap();
        let store = open(&d);
        assert_eq!(names(&store), ["Default"]);
        assert!(d.profiles.join("a b.json").exists(), "left where it is");
    }

    #[test]
    fn an_active_id_without_a_file_falls_back_to_the_first_profile() {
        let d = dirs();
        let store = open(&d);
        drop(store);
        let json = r#"{"schema":1,"active_profile":"gone","settings":{"fps_cap":15}}"#;
        fs::write(&d.settings, json).unwrap();
        let store = open(&d);
        assert_eq!(store.active().name, "Default");
        assert_eq!(store.settings().fps_cap, 15, "the rest of the file is kept");
        let stored = fs::read_to_string(&d.settings).unwrap();
        assert!(!stored.contains("gone"), "the fallback is written back");
    }

    #[test]
    fn corrupt_settings_are_quarantined_and_defaults_apply() {
        let d = dirs();
        fs::create_dir_all(d.settings.parent().unwrap()).unwrap();
        fs::write(&d.settings, "{ nope").unwrap();
        let store = open(&d);
        assert_eq!(*store.settings(), Settings::default());
        assert!(sibling(&d.settings, ".bad").exists());
        assert!(d.settings.exists(), "a fresh file was written");
    }

    #[test]
    fn newer_settings_are_kept_and_changes_hold_for_the_run_only() {
        let d = dirs();
        fs::create_dir_all(d.settings.parent().unwrap()).unwrap();
        let newer = r#"{"schema":99,"settings":"x"}"#;
        fs::write(&d.settings, newer).unwrap();
        let mut store = open(&d);
        let s = Settings {
            fps_cap: 15,
            ..Settings::default()
        };
        let err = store.set_settings(s).unwrap_err();
        assert!(err.contains("newer version"), "{err}");
        assert_eq!(store.settings().fps_cap, 15, "applied anyway");
        assert_eq!(fs::read_to_string(&d.settings).unwrap(), newer);
    }

    #[test]
    fn invalid_settings_are_refused_and_change_nothing() {
        let mut store = ProfileStore::load(None, None);
        let s = Settings {
            fps_cap: 17,
            ..Settings::default()
        };
        assert!(store.set_settings(s).is_err());
        assert_eq!(*store.settings(), Settings::default());
    }

    #[test]
    fn create_rename_and_import() {
        let d = dirs();
        let mut store = open(&d);
        let made = create(&mut store, "Work").unwrap();
        assert!(matches!(made.layers[..], [Layer { .. }]));
        assert_eq!(store.active().name, "Default", "creating does not activate");

        let mut paint = made.clone();
        paint.layers[0] = Layer::new(EffectSpec::Paint {
            keys: [(KeyId::KeyW, Rgb::WHITE)].into(),
        });
        store.save(paint.clone()).unwrap();
        let other = create(&mut store, "Other").unwrap();
        store.rename(&other.id, "Renamed").unwrap();
        assert_eq!(store.get(&other.id).unwrap().name, "Renamed");
        assert!(store.rename(&other.id, "").is_err());
        assert_eq!(store.get(&other.id).unwrap().name, "Renamed");

        let json = ProfileFile::from_profile(&paint).to_json().unwrap();
        assert!(!json.contains(made.id.as_str()), "the file carries no id");
        let imported = store.import(&json).unwrap();
        assert_eq!(imported.name, "Work 2", "a taken name gets a suffix");
        assert_eq!(imported.layers, paint.layers);
        assert_eq!(store.import(&json).unwrap().name, "Work 3");
        assert_eq!(open(&d).ordered().len(), 5);
    }

    #[test]
    fn long_names_are_cut_to_fit_the_suffix() {
        let mut store = ProfileStore::load(None, None);
        let long = "x".repeat(MAX_NAME_CHARS);
        let p = create(&mut store, &long).unwrap();
        let json = ProfileFile::from_profile(&p).to_json().unwrap();
        let again = store.import(&json).unwrap();
        assert_eq!(again.name.chars().count(), MAX_NAME_CHARS);
        assert!(again.name.ends_with(" 2"));
    }

    #[test]
    fn import_refuses_bad_files_with_a_reason() {
        let mut store = ProfileStore::load(None, None);
        for (json, why) in [
            ("not json", "JSON"),
            (r#"{"schema":6,"name":"x"}"#, "schema"),
            (
                r#"{"schema":1,"name":"","brightness":1.0,"layers":[]}"#,
                "name",
            ),
        ] {
            let err = store.import(json).unwrap_err();
            assert!(err.contains(why), "{json}: {err}");
        }
        let huge = " ".repeat(PROFILE_JSON_LIMIT + 1);
        assert!(store.import(&huge).unwrap_err().contains("limit"));
        assert_eq!(names(&store), ["Default"]);
    }

    #[test]
    fn save_needs_an_existing_valid_profile() {
        let mut store = ProfileStore::load(None, None);
        let ghost = Profile::new(id("ghost"), "Ghost");
        assert!(store.save(ghost).unwrap_err().contains("no such look"));
        let mut bad = store.active().clone();
        bad.brightness = 3.0;
        assert!(store.save(bad).is_err());
        assert_eq!(store.active().brightness, 1.0);
    }

    #[test]
    fn a_profile_with_no_layers_saves_and_loads_back() {
        let d = dirs();
        let mut store = open(&d);
        let mut dark = store.active().clone();
        dark.layers.clear();
        store.save(dark.clone()).unwrap();
        assert_eq!(open(&d).get(&dark.id), Some(&dark));
    }

    #[test]
    fn deleting_the_active_profile_activates_the_first_remaining_one() {
        let d = dirs();
        let mut store = open(&d);
        let default = store.active_id().clone();
        let zed = create(&mut store, "Zed").unwrap();
        let abe = create(&mut store, "Abe").unwrap();
        store.set_active(&zed.id).unwrap();

        store.delete(&zed.id).unwrap();
        assert_eq!(store.active_id(), &abe.id, "Abe sorts before Default");
        assert!(!d.profiles.join(format!("{}.json", zed.id)).exists());
        assert_eq!(open(&d).active_id(), &abe.id);

        store.delete(&default).unwrap();
        assert!(store.delete(&abe.id).unwrap_err().contains("last look"));
        assert_eq!(names(&store), ["Abe"]);
        assert!(store.delete(&zed.id).unwrap_err().contains("no such look"));
    }

    #[test]
    fn set_active_needs_an_existing_profile() {
        let mut store = ProfileStore::load(None, None);
        assert!(store.set_active(&id("nope")).is_err());
    }

    #[test]
    fn a_failed_write_changes_nothing() {
        let d = dirs();
        let mut store = open(&d);
        let before = names(&store);
        // A file where the folder should be: every profile write fails.
        fs::remove_dir_all(&d.profiles).unwrap();
        fs::write(&d.profiles, "in the way").unwrap();
        assert!(create(&mut store, "Nope").is_err());
        assert!(store.rename(&store.active_id().clone(), "Nope").is_err());
        assert_eq!(names(&store), before);
    }

    #[test]
    fn ids_look_like_uuids_and_differ() {
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        let t = a.as_str();
        assert_eq!(t.len(), 36);
        assert_eq!(&t[14..15], "4", "version nibble");
        assert!(
            matches!(&t[19..20], "8" | "9" | "a" | "b"),
            "variant nibble"
        );
    }

    /// Files another program holds (a backup, a virus scanner) at the start or during a write.
    #[cfg(windows)]
    mod held_files {
        use std::os::windows::fs::OpenOptionsExt;

        use super::*;

        fn held(path: &Path) -> fs::File {
            let mut options = fs::OpenOptions::new();
            options.read(true).share_mode(0).open(path).unwrap()
        }

        /// A store with a second look, "Gaming", on the keyboard.
        fn gaming() -> (Dirs, ProfileStore, ProfileId) {
            let d = dirs();
            let mut store = open(&d);
            let made = create(&mut store, "Gaming").unwrap();
            store.set_active(&made.id).unwrap();
            (d, store, made.id)
        }

        #[test]
        fn deleting_the_active_look_is_no_error_once_it_is_gone() {
            let (d, mut store, made) = gaming();
            let _held = held(&d.settings);
            let answer = store.delete(&made);
            assert!(store.get(&made).is_none(), "it is gone");
            assert_eq!(answer, Ok(()));
        }

        #[test]
        fn settings_locked_at_the_start_are_read_before_they_are_written() {
            let (d, mut store, made) = gaming();
            let mut settings = store.settings().clone();
            settings.fps_cap = 15;
            store.set_settings(settings).unwrap();
            let file = held(&d.settings);
            let mut store = open(&d);
            // Still held: refused, and the file stays.
            let mut light = store.settings().clone();
            light.theme = Theme::Light;
            assert!(store.set_settings(light.clone()).is_err());
            drop(file);
            light.brightness = 0.5;
            assert_eq!(store.set_settings(light), Ok(()));
            let again = open(&d);
            // What was changed here, on top of what the file had.
            let found = again.settings();
            assert_eq!(
                (found.theme, found.brightness, found.fps_cap),
                (Theme::Light, 0.5, 15)
            );
            assert_eq!(again.active_id(), &made);
        }

        #[test]
        fn the_active_choice_outlives_a_locked_profile() {
            let (d, store, made) = gaming();
            let path = store.profile_path(&made).unwrap();
            let file = held(&path);
            let mut partial = open(&d);
            assert_eq!(partial.skipped(), std::slice::from_ref(&made));
            // Another setting is written meanwhile: the choice is not.
            let mut light = partial.settings().clone();
            light.theme = Theme::Light;
            partial.set_settings(light).unwrap();
            drop(file);
            assert_eq!(open(&d).active_id(), &made);
        }

        #[test]
        fn a_lone_locked_profile_gets_a_stand_in_that_is_not_saved() {
            let d = dirs();
            let store = open(&d);
            let path = store.profile_path(store.active_id()).unwrap();
            let _held = held(&path);
            let partial = open(&d);
            assert_eq!(partial.summaries().len(), 1);
            assert_eq!(fs::read_dir(&d.profiles).unwrap().count(), 1);
        }
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_not_a_first_start() {
        let d = dirs();
        fs::create_dir_all(d.profiles.parent().unwrap()).unwrap();
        fs::write(&d.profiles, "in the way").unwrap();
        let chosen = r#"{"schema":1,"active_profile":"mine","settings":{}}"#;
        fs::write(&d.settings, chosen).unwrap();
        let store = open(&d);
        assert!(store.unread());
        assert_eq!(store.summaries().len(), 1);
        assert_eq!(fs::read_to_string(&d.settings).unwrap(), chosen);
    }

    #[test]
    fn the_default_profile_needs_no_key_events() {
        assert!(!ProfileStore::load(None, None).active().needs_input());
    }
}
