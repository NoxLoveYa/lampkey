//! `devices.json`: the layout choices remembered per board. The daemon is the only writer.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use led_core::{
    devices_file::{DeviceKey, DevicesFile, DevicesFileError, LayoutSource},
    switches::SwitchSetting,
};

pub struct DevicesStore {
    /// `None`: nothing is read or saved (no config dir).
    path: Option<PathBuf>,
    file: DevicesFile,
    /// False after a file from a newer version: it is kept as it is, never overwritten.
    writable: bool,
    /// The last save failed, so memory holds what the file does not: the next request saves even if it changes
    /// nothing.
    dirty: bool,
}

impl DevicesStore {
    /// Reads the file. A missing file is empty; a corrupt one is renamed `devices.json.bad` and ignored; one with a
    /// newer schema is ignored and never written over. A switch setting that cannot be read is left out and logged.
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut store = Self {
            file: DevicesFile::default(),
            writable: true,
            dirty: false,
            path,
        };
        let Some(path) = store.path.clone() else {
            return store;
        };
        match fs::read_to_string(&path) {
            Ok(text) => match DevicesFile::from_json_report(&text) {
                Ok((file, dropped)) => {
                    // The next save writes the file without them: this line is the only trace.
                    for d in &dropped {
                        log::warn!(
                            "{}: a switch setting is left out ({}): {}",
                            path.display(),
                            d.key.as_ref().map_or_else(
                                || "keyboard unknown".to_owned(),
                                |k| format!("{k:?}")
                            ),
                            d.reason
                        );
                    }
                    store.file = file;
                }
                Err(DevicesFileError::UnknownSchema(schema)) => {
                    log::warn!(
                        "{} has schema {schema}: ignored and left alone",
                        path.display()
                    );
                    store.writable = false;
                }
                Err(e) => {
                    log::warn!("{}: {e}", path.display());
                    quarantine(&path);
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => log::warn!("cannot read {}: {e}", path.display()),
        }
        store
    }

    pub fn file(&self) -> &DevicesFile {
        &self.file
    }

    /// Remembers `layout_id` for `key` and saves. The choice holds for this run even when saving fails.
    pub fn remember(
        &mut self,
        key: DeviceKey,
        layout_id: String,
        source: LayoutSource,
    ) -> Result<(), String> {
        self.file.remember(key, layout_id, source);
        self.save()
    }

    /// Forgets `key` and saves (nothing is written when it was not remembered and the last save worked).
    pub fn forget(&mut self, key: &DeviceKey) -> Result<(), String> {
        if self.file.forget(key) || self.dirty {
            self.save()
        } else {
            Ok(())
        }
    }

    /// Sets or clears the colour correction of `key` and saves (nothing is written when it did not change and the
    /// last save worked). The caller validates the setting. The choice holds for this run even when saving fails.
    pub fn set_switch(
        &mut self,
        key: &DeviceKey,
        switch: Option<SwitchSetting>,
    ) -> Result<(), String> {
        if self.file.set_switch(key, switch) || self.dirty {
            self.save()
        } else {
            Ok(())
        }
    }

    fn save(&mut self) -> Result<(), String> {
        let saved = self.write();
        self.dirty = saved.is_err();
        saved
    }

    fn write(&self) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if !self.writable {
            return Err("devices.json comes from a newer version and is left alone".into());
        }
        write_atomic(path, &self.file).map_err(|e| format!("cannot save {}: {e}", path.display()))
    }
}

fn write_atomic(path: &Path, file: &DevicesFile) -> io::Result<()> {
    write_text_atomic(path, &file.to_json().map_err(io::Error::other)?)
}

/// Temp file, then rename, so a crash never leaves half a file (`catalog`'s, which the install state uses too).
pub(super) fn write_text_atomic(path: &Path, text: &str) -> io::Result<()> {
    catalog::write_atomic(path, text.as_bytes())
}

/// `path` with `.bad`, or `.bad.1`, `.bad.2` ... when that name is taken: an earlier quarantined file stays.
fn free_bad_name(path: &Path) -> PathBuf {
    let first = sibling(path, ".bad");
    if !first.exists() {
        return first;
    }
    (1..)
        .map(|n| sibling(path, &format!(".bad.{n}")))
        .find(|p| !p.exists())
        .expect("an unbounded range has a free name")
}

pub(super) fn quarantine(path: &Path) {
    let bad = free_bad_name(path);
    match fs::rename(path, &bad) {
        Ok(()) => log::warn!("moved the unreadable file to {}", bad.display()),
        Err(e) => log::error!("cannot move {} aside: {e}", path.display()),
    }
}

pub(super) fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> DeviceKey {
        DeviceKey::new((0x31E3, 0x1400), Some("S1"), 0)
    }

    /// Every record of the test process, so a test can look for its own line (it names its own temp folder).
    struct Capture(std::sync::Mutex<Vec<String>>);

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, record: &log::Record) {
            self.0.lock().unwrap().push(record.args().to_string());
        }
        fn flush(&self) {}
    }

    static CAPTURE: Capture = Capture(std::sync::Mutex::new(Vec::new()));

    #[test]
    fn a_switch_setting_that_is_left_out_is_logged_with_its_reason() {
        let _ = log::set_logger(&CAPTURE);
        log::set_max_level(log::LevelFilter::Warn);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let json = r#"{"schema":2,
            "devices":[{"key":{"by":"serial","pid":5120,"serial":"S1"},"layout_id":"iso","source":"Check"}],
            "switches":[{"key":{"by":"serial","pid":5120,"serial":"S1"},
                         "switch":{"id":"a/b","name":"n","gains":[1.0,0.7]}}]}"#;
        fs::write(&path, json).unwrap();
        let store = DevicesStore::load(Some(path.clone()));
        assert_eq!(store.file().devices.len(), 1, "the layout stays");
        assert!(store.file().switches.is_empty());
        let here = path.display().to_string();
        let lines = CAPTURE.0.lock().unwrap();
        let line = lines
            .iter()
            .find(|l| l.contains(&here))
            .expect("the dropped setting is logged");
        assert!(
            line.contains("S1") && line.contains("invalid length"),
            "{line}"
        );
    }

    #[test]
    fn choices_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg").join("devices.json");
        let mut store = DevicesStore::load(Some(path.clone()));
        assert!(store.file().devices.is_empty());
        store
            .remember(key(), "iso".into(), LayoutSource::Check)
            .unwrap();
        assert_eq!(
            fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1,
            "temp file is renamed away"
        );

        let again = DevicesStore::load(Some(path));
        let found = again.file().find(&key()).unwrap();
        assert_eq!(found.layout_id, "iso");
        assert_eq!(found.source, LayoutSource::Check);
    }

    #[test]
    fn override_replaces_and_forget_removes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let mut store = DevicesStore::load(Some(path.clone()));
        store
            .remember(key(), "iso".into(), LayoutSource::Check)
            .unwrap();
        store
            .remember(key(), "jis".into(), LayoutSource::Manual)
            .unwrap();
        let on_disk = DevicesStore::load(Some(path.clone()));
        assert_eq!(on_disk.file().devices.len(), 1);
        assert_eq!(on_disk.file().find(&key()).unwrap().layout_id, "jis");

        store.forget(&key()).unwrap();
        assert!(DevicesStore::load(Some(path)).file().devices.is_empty());
    }

    #[test]
    fn corrupt_file_is_quarantined_and_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        fs::write(&path, "{ not json").unwrap();
        let mut store = DevicesStore::load(Some(path.clone()));
        assert!(store.file().devices.is_empty());
        assert!(!path.exists());
        assert_eq!(
            fs::read_to_string(sibling(&path, ".bad")).unwrap(),
            "{ not json"
        );

        // The store works afterwards and writes a fresh file.
        store
            .remember(key(), "iso".into(), LayoutSource::Manual)
            .unwrap();
        assert!(path.exists());
        assert_eq!(
            fs::read_to_string(sibling(&path, ".bad")).unwrap(),
            "{ not json",
            "the quarantined copy stays"
        );
    }

    #[test]
    fn a_second_corrupt_file_does_not_overwrite_the_first_quarantined_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        for (n, text) in ["{ one", "{ two", "{ three"].into_iter().enumerate() {
            fs::write(&path, text).unwrap();
            quarantine(&path);
            assert!(!path.exists(), "round {n}");
        }
        let read = |suffix| fs::read_to_string(sibling(&path, suffix)).unwrap();
        assert_eq!(read(".bad"), "{ one");
        assert_eq!(read(".bad.1"), "{ two");
        assert_eq!(read(".bad.2"), "{ three");
    }

    #[test]
    fn newer_schema_is_ignored_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let text = r#"{"schema": 99, "devices": []}"#;
        fs::write(&path, text).unwrap();
        let mut store = DevicesStore::load(Some(path.clone()));
        assert!(store.file().devices.is_empty());
        let err = store
            .remember(key(), "iso".into(), LayoutSource::Manual)
            .unwrap_err();
        assert!(err.contains("newer version"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(!sibling(&path, ".bad").exists());
        // The choice still holds for this run.
        assert!(store.file().find(&key()).is_some());
    }

    #[test]
    fn newer_schema_with_a_changed_shape_is_kept_not_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let text = r#"{"schema": 99, "devices": "changed-shape"}"#;
        fs::write(&path, text).unwrap();
        let mut store = DevicesStore::load(Some(path.clone()));
        assert!(store.file().devices.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(!sibling(&path, ".bad").exists());
        assert!(
            store
                .remember(key(), "iso".into(), LayoutSource::Manual)
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn a_switch_survives_a_restart_and_a_schema_1_file_upgrades() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let v1 = r#"{"schema":1,"devices":[{"key":{"by":"serial","pid":5120,"serial":"S1"},"layout_id":"iso","source":"Check"}]}"#;
        fs::write(&path, v1).unwrap();
        let mut store = DevicesStore::load(Some(path.clone()));
        assert_eq!(store.file().find(&key()).unwrap().layout_id, "iso");

        let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", [1.0, 0.78, 0.76]);
        store.set_switch(&key(), Some(jade.clone())).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("\"schema\": 2"));
        let again = DevicesStore::load(Some(path.clone()));
        assert_eq!(again.file().switch_of(&key()), Some(&jade));
        assert_eq!(again.file().find(&key()).unwrap().layout_id, "iso");

        store.set_switch(&key(), None).unwrap();
        assert_eq!(
            DevicesStore::load(Some(path)).file().switch_of(&key()),
            None
        );
    }

    #[test]
    fn a_switch_is_not_saved_over_a_newer_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let text = r#"{"schema": 3, "devices": []}"#;
        fs::write(&path, text).unwrap();
        let mut store = DevicesStore::load(Some(path.clone()));
        let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", [1.0, 0.78, 0.76]);
        assert!(store.set_switch(&key(), Some(jade.clone())).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(store.file().switch_of(&key()), Some(&jade));
    }

    #[test]
    fn a_failed_save_is_made_again_by_a_request_that_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("devices.json");
        let mut store = DevicesStore::load(Some(path.clone()));
        let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", [1.0, 0.78, 0.76]);
        let on_disk = || DevicesStore::load(Some(path.clone()));
        // A folder where the file goes: it cannot be written.
        fs::create_dir(&path).unwrap();
        assert!(store.set_switch(&key(), Some(jade.clone())).is_err());
        assert!(
            store.set_switch(&key(), Some(jade.clone())).is_err(),
            "the retry fails too, and says so"
        );
        fs::remove_dir(&path).unwrap();
        store.set_switch(&key(), Some(jade.clone())).unwrap();
        assert_eq!(on_disk().file().switch_of(&key()), Some(&jade));

        // The same for a layout that is forgotten.
        store
            .remember(key(), "iso".into(), LayoutSource::Manual)
            .unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(store.forget(&key()).is_err());
        assert!(store.forget(&key()).is_err());
        fs::remove_dir(&path).unwrap();
        store.forget(&key()).unwrap();
        assert!(on_disk().file().devices.is_empty());
        assert_eq!(on_disk().file().switch_of(&key()), Some(&jade), "written");
    }

    #[test]
    fn without_a_path_nothing_is_written() {
        let mut store = DevicesStore::load(None);
        store
            .remember(key(), "iso".into(), LayoutSource::Manual)
            .unwrap();
        assert!(store.file().find(&key()).is_some());
    }
}
