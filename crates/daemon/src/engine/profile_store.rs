//! `profiles\<id>.json` and `settings.json` (architecture section 7). The daemon is the only writer; every write is
//! atomic. A corrupt profile is renamed `.bad` and the others still load; a file with a newer schema is skipped and
//! never overwritten. There is always at least one profile.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use led_core::{
    EffectSpec, Layer, Profile, ProfileId, Rgb, Settings,
    effect::MAX_NAME_CHARS,
    profile::{PROFILE_JSON_LIMIT, ProfileSummary},
    profile_file::{ProfileFile, SETTINGS_SCHEMA, SettingsFile, StoreError},
};

use super::store::{quarantine, write_text_atomic};

/// The color of the profile made on first start: the accent blue.
const DEFAULT_COLOR: Rgb = Rgb::new(0x60, 0xb6, 0xfa);

pub struct ProfileStore {
    /// `None`: nothing is read or written (no config dir).
    dir: Option<PathBuf>,
    settings_path: Option<PathBuf>,
    profiles: BTreeMap<ProfileId, Profile>,
    /// Ids whose file has a newer schema: not loaded, never overwritten, their ids never reused.
    locked: BTreeSet<ProfileId>,
    active: ProfileId,
    settings: Settings,
    /// False after a `settings.json` from a newer version: kept as it is.
    settings_writable: bool,
}

impl ProfileStore {
    pub fn load(dir: Option<PathBuf>, settings_path: Option<PathBuf>) -> Self {
        let (mut profiles, locked) = dir.as_deref().map(read_profiles).unwrap_or_default();
        let (file, settings_writable) = settings_path
            .as_deref()
            .map(read_settings)
            .unwrap_or_default();
        let mut store = Self {
            dir,
            settings_path,
            active: ProfileId::new("none").expect("a valid id"),
            profiles: BTreeMap::new(),
            locked,
            settings: file.settings,
            settings_writable,
        };
        if profiles.is_empty() {
            let default = store.default_profile();
            match store.write_profile(&default) {
                Ok(()) => log::info!("first start: made the profile {:?}", default.name),
                Err(e) => log::warn!("cannot save the default profile: {e}"),
            }
            profiles.insert(default.id.clone(), default);
        }
        store.profiles = profiles;
        let wanted = file
            .active_profile
            .filter(|id| store.profiles.contains_key(id));
        store.active = match &wanted {
            Some(id) => id.clone(),
            None => store.first_id(),
        };
        if wanted.as_ref() != Some(&store.active) {
            let _ = store.save_settings().inspect_err(|e| log::warn!("{e}"));
        }
        store
    }

    fn default_profile(&self) -> Profile {
        let mut profile = Profile::new(self.fresh_id(), "Default");
        profile.layers = vec![Layer::new(EffectSpec::Static {
            color: DEFAULT_COLOR,
        })];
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
            if !self.profiles.contains_key(&id) && !self.locked.contains(&id) {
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

    fn save_settings(&self) -> Result<(), String> {
        let Some(path) = &self.settings_path else {
            return Ok(());
        };
        if !self.settings_writable {
            return Err("settings.json comes from a newer version and is left alone".into());
        }
        let file = SettingsFile {
            schema: SETTINGS_SCHEMA,
            active_profile: Some(self.active.clone()),
            settings: self.settings.clone(),
        };
        let json = file.to_json().map_err(|e| e.to_string())?;
        write_text_atomic(path, &json).map_err(|e| format!("cannot save {}: {e}", path.display()))
    }

    /// A saved profile with one Static layer. Not activated.
    pub fn create(&mut self, name: &str) -> Result<Profile, String> {
        let profile = Profile::new(self.fresh_id(), name);
        profile.validate().map_err(|e| e.to_string())?;
        self.insert(profile)
    }

    /// A copy named "<name> copy" (cut to fit), new id.
    pub fn duplicate(&mut self, id: &ProfileId) -> Result<Profile, String> {
        let mut copy = self.existing(id)?.clone();
        copy.id = self.fresh_id();
        copy.name = fit_name(&copy.name, " copy");
        self.insert(copy)
    }

    /// Validates `json` as a profile file and saves it as a new profile. A name that is taken gets " 2", " 3", ...
    pub fn import(&mut self, json: &str) -> Result<Profile, String> {
        let mut profile = ProfileFile::from_json(json)
            .and_then(|file| file.into_profile(self.fresh_id()))
            .map_err(|e| e.to_string())?;
        profile.name = self.unique_name(&profile.name);
        self.insert(profile)
    }

    pub fn export(&self, id: &ProfileId) -> Result<String, String> {
        ProfileFile::from_profile(self.existing(id)?)
            .to_json()
            .map_err(|e| e.to_string())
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
            return Err("the last profile cannot be deleted".into());
        }
        if let Some(path) = self.profile_path(id) {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("cannot delete {}: {e}", path.display())),
            }
        }
        self.profiles.remove(id);
        if self.active == *id {
            self.active = self.first_id();
            return self.save_settings();
        }
        Ok(())
    }

    /// The change holds for this run even when the file cannot be written; the error says so.
    pub fn set_active(&mut self, id: &ProfileId) -> Result<(), String> {
        self.existing(id)?;
        if self.active == *id {
            return Ok(());
        }
        self.active = id.clone();
        self.save_settings()
    }

    /// Validates, applies and saves. The change holds for this run even when the file cannot be written.
    pub fn set_settings(&mut self, settings: Settings) -> Result<(), String> {
        settings.validate().map_err(|e| e.to_string())?;
        if settings == self.settings {
            return Ok(());
        }
        self.settings = settings;
        self.save_settings()
    }

    fn existing(&self, id: &ProfileId) -> Result<&Profile, String> {
        self.profiles
            .get(id)
            .ok_or_else(|| format!("no such profile: {id}"))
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

/// `base` + `suffix`, with `base` cut so the result fits a profile name.
fn fit_name(base: &str, suffix: &str) -> String {
    let room = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
    format!("{}{suffix}", base.chars().take(room).collect::<String>())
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

fn read_profiles(dir: &Path) -> (BTreeMap<ProfileId, Profile>, BTreeSet<ProfileId>) {
    let mut profiles = BTreeMap::new();
    let mut locked = BTreeSet::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                log::warn!("cannot read {}: {e}", dir.display());
            }
            return (profiles, locked);
        }
    };
    for entry in entries.flatten() {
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
                profiles.insert(id, profile);
            }
            Err(Unreadable::Newer(schema)) => {
                log::warn!(
                    "{} has schema {schema}: skipped and left alone",
                    path.display()
                );
                locked.insert(id);
            }
            Err(Unreadable::Corrupt(why)) => {
                log::warn!("{}: {why}", path.display());
                quarantine(&path);
            }
            Err(Unreadable::Io(why)) => log::warn!("cannot read {}: {why}", path.display()),
        }
    }
    (profiles, locked)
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
fn read_settings(path: &Path) -> (SettingsFile, bool) {
    match fs::read_to_string(path) {
        Ok(json) => match SettingsFile::from_json(&json) {
            Ok(file) => (file, true),
            Err(StoreError::UnknownSchema { found, .. }) => {
                log::warn!(
                    "{} has schema {found}: ignored and left alone",
                    path.display()
                );
                (SettingsFile::default(), false)
            }
            Err(e) => {
                log::warn!("{}: {e}", path.display());
                quarantine(path);
                (SettingsFile::default(), true)
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => (SettingsFile::default(), true),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            log::warn!("{}: {e}", path.display());
            quarantine(path);
            (SettingsFile::default(), true)
        }
        Err(e) => {
            log::warn!("cannot read {}: {e}", path.display());
            (SettingsFile::default(), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{
        KeyId,
        settings::{OnExit, Theme},
    };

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
        let made = store.create("Gaming").unwrap();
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
            store.create(n).unwrap();
        }
        assert_eq!(names(&store), ["Alpha", "beta", "Default", "zeta"]);
        let summaries = store.summaries();
        assert_eq!(summaries[0].name, "Alpha");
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
        store.create("More").unwrap();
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
    fn create_duplicate_rename_and_export_import() {
        let d = dirs();
        let mut store = open(&d);
        let made = store.create("Work").unwrap();
        assert!(matches!(made.layers[..], [Layer { .. }]));
        assert_eq!(store.active().name, "Default", "creating does not activate");

        let mut paint = made.clone();
        paint.layers[0] = Layer::new(EffectSpec::Paint {
            keys: [(KeyId::KeyW, Rgb::WHITE)].into(),
        });
        store.save(paint.clone()).unwrap();
        let copy = store.duplicate(&made.id).unwrap();
        assert_eq!(copy.name, "Work copy");
        assert_ne!(copy.id, made.id);
        assert_eq!(copy.layers, paint.layers);

        store.rename(&copy.id, "Renamed").unwrap();
        assert_eq!(store.get(&copy.id).unwrap().name, "Renamed");
        assert!(store.rename(&copy.id, "").is_err());
        assert_eq!(store.get(&copy.id).unwrap().name, "Renamed");

        let json = store.export(&made.id).unwrap();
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
        let p = store.create(&long).unwrap();
        let copy = store.duplicate(&p.id).unwrap();
        assert_eq!(copy.name.chars().count(), MAX_NAME_CHARS);
        assert!(copy.name.ends_with(" copy"));
        let again = store.import(&store.export(&p.id).unwrap()).unwrap();
        assert_eq!(again.name.chars().count(), MAX_NAME_CHARS);
        assert!(again.name.ends_with(" 2"));
    }

    #[test]
    fn import_refuses_bad_files_with_a_reason() {
        let mut store = ProfileStore::load(None, None);
        for (json, why) in [
            ("not json", "JSON"),
            (r#"{"schema":2,"name":"x"}"#, "schema"),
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
        assert!(store.save(ghost).unwrap_err().contains("no such profile"));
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
        let zed = store.create("Zed").unwrap();
        let abe = store.create("Abe").unwrap();
        store.set_active(&zed.id).unwrap();

        store.delete(&zed.id).unwrap();
        assert_eq!(store.active_id(), &abe.id, "Abe sorts before Default");
        assert!(!d.profiles.join(format!("{}.json", zed.id)).exists());
        assert_eq!(open(&d).active_id(), &abe.id);

        store.delete(&default).unwrap();
        assert!(store.delete(&abe.id).unwrap_err().contains("last profile"));
        assert_eq!(names(&store), ["Abe"]);
        assert!(
            store
                .delete(&zed.id)
                .unwrap_err()
                .contains("no such profile")
        );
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
        assert!(store.create("Nope").is_err());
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

    #[test]
    fn the_default_profile_needs_no_key_events() {
        assert!(!ProfileStore::load(None, None).active().needs_input());
    }
}
