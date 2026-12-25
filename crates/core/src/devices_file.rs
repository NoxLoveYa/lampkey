//! `devices.json`: layout choices remembered per physical board, so the layout check runs once.
//! The daemon is the only writer (atomic write: `devices.json.tmp`, then rename).
//!
//! Schema 2 adds `switches`, the colour correction per board (`docs/SWITCHES.md` §4.3). Schema 1 files load
//! unchanged and are written back as schema 2. An older build reads schema 2 as `UnknownSchema` and keeps the
//! file, so a downgrade never drops a setting.
//!
//! `tests` holds what the keyboard test found (`board_test`). It did not bump the schema: an older build drops it on
//! its next save, and the only cost is that the test is asked for again, before which nothing is written.
//!
//! Each switch setting is read on its own: one that this build cannot read (a key it does not know, a changed
//! shape) or that fails validation is left out and reported, the layouts and the other settings stay. Because
//! such a setting is gone from the next save, any change to the shape of [`SwitchSetting`] or what it holds
//! (a new `KeyId`, a new field) must bump [`DEVICES_SCHEMA`]: an older build then keeps the file whole instead
//! of dropping what it cannot read.

use serde::{Deserialize, Serialize};

use crate::{board_test::TestStatus, index_file::schema_of, switches::SwitchSetting};

/// The schema this build writes.
pub const DEVICES_SCHEMA: u32 = 2;
/// The oldest schema this build reads.
const OLDEST_SCHEMA: u32 = 1;

/// Storage key of a board: PID plus the SDK serial when present, else PID plus enumeration index.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "by")]
pub enum DeviceKey {
    #[serde(rename = "serial")]
    Serial { pid: u16, serial: String },
    #[serde(rename = "index")]
    Index { pid: u16, index: u32 },
}

impl DeviceKey {
    /// An empty serial counts as none.
    pub fn new(pid: u16, serial: Option<&str>, index: u32) -> Self {
        match serial.filter(|s| !s.is_empty()) {
            Some(serial) => DeviceKey::Serial {
                pid,
                serial: serial.to_owned(),
            },
            None => DeviceKey::Index { pid, index },
        }
    }
}

/// How the remembered layout was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutSource {
    /// The layout check ended on this variant and the user confirmed it.
    Check,
    /// Picked by hand on the Devices card.
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RememberedDevice {
    pub key: DeviceKey,
    pub layout_id: String,
    pub source: LayoutSource,
}

/// The colour correction of one board. Kept apart from [`RememberedDevice`]: a board can have a switch without
/// a remembered layout, and forgetting the layout must not drop the switch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RememberedSwitch {
    pub key: DeviceKey,
    pub switch: SwitchSetting,
}

/// What the keyboard test left for one board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RememberedTest {
    pub key: DeviceKey,
    pub status: TestStatus,
    /// The app version that stored it.
    pub version: String,
    /// The way of putting a frame on the board that worked (`test_board::TestBoard::ways`).
    #[serde(default)]
    pub way: u8,
}

#[derive(Debug, thiserror::Error)]
pub enum DevicesFileError {
    #[error("devices.json: {0}")]
    Json(#[from] serde_json::Error),
    /// Newer than this build understands: the daemon skips the file and never overwrites it.
    #[error("devices.json has schema {0}, this build reads {OLDEST_SCHEMA} to {DEVICES_SCHEMA}")]
    UnknownSchema(u32),
}

/// Written by [`DevicesFile::to_json`], read by [`DevicesFile::from_json_report`] (which reads `switches` entry by
/// entry, so there is no `Deserialize`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DevicesFile {
    pub schema: u32,
    pub devices: Vec<RememberedDevice>,
    /// Schema 2. At most one entry per key; none for a board without correction.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub switches: Vec<RememberedSwitch>,
    /// At most one entry per key.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<RememberedTest>,
}

/// A switch setting of `devices.json` that was left out when the file was read.
#[derive(Debug, Clone, PartialEq)]
pub struct DroppedSwitch {
    /// The board it was for; `None` when the entry was too broken to say.
    pub key: Option<DeviceKey>,
    pub reason: String,
}

impl Default for DevicesFile {
    fn default() -> Self {
        Self {
            schema: DEVICES_SCHEMA,
            devices: Vec::new(),
            switches: Vec::new(),
            tests: Vec::new(),
        }
    }
}

impl DevicesFile {
    /// Reads only the schema first: a newer file whose other fields changed shape is `UnknownSchema`, not a parse error.
    /// A schema 1 file loads as schema 2 without switches. A switch setting that fails validation is left out, so one
    /// hand-edited value does not cost the layouts: [`DevicesFile::from_json_report`] says which.
    pub fn from_json(json: &str) -> Result<Self, DevicesFileError> {
        Self::from_json_report(json).map(|(file, _)| file)
    }

    /// [`DevicesFile::from_json`], and the switch settings that were left out, with the reason (for the log): one
    /// that cannot be read or fails [`SwitchSetting::validate`], or repeats the key of an earlier one.
    pub fn from_json_report(json: &str) -> Result<(Self, Vec<DroppedSwitch>), DevicesFileError> {
        let schema = schema_of(json)?;
        if !(OLDEST_SCHEMA..=DEVICES_SCHEMA).contains(&schema) {
            return Err(DevicesFileError::UnknownSchema(schema));
        }
        #[derive(Deserialize)]
        struct Raw {
            devices: Vec<RememberedDevice>,
            #[serde(default)]
            switches: Vec<serde_json::Value>,
            #[serde(default)]
            tests: Vec<serde_json::Value>,
        }
        let raw: Raw = serde_json::from_str(json)?;
        let mut file = DevicesFile {
            schema: DEVICES_SCHEMA,
            devices: raw.devices,
            switches: Vec::new(),
            // One this build cannot read leaves its board untested, which writes nothing to it.
            tests: raw
                .tests
                .into_iter()
                .filter_map(|v| serde_json::from_value(v).ok())
                .collect(),
        };
        let mut dropped = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for value in raw.switches {
            let key = value
                .get("key")
                .and_then(|k| serde_json::from_value::<DeviceKey>(k.clone()).ok());
            let entry = serde_json::from_value::<RememberedSwitch>(value)
                .map_err(|e| e.to_string())
                .and_then(|s| s.switch.validate().map(|()| s).map_err(|e| e.to_string()));
            match entry {
                // One entry per board: a hand-edited repeat keeps the first.
                Ok(s) if seen.insert(s.key.clone()) => file.switches.push(s),
                Ok(_) => dropped.push(DroppedSwitch {
                    key,
                    reason: "a second setting for the same keyboard".into(),
                }),
                Err(reason) => dropped.push(DroppedSwitch { key, reason }),
            }
        }
        Ok((file, dropped))
    }

    pub fn to_json(&self) -> Result<String, DevicesFileError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn find(&self, key: &DeviceKey) -> Option<&RememberedDevice> {
        self.devices.iter().find(|d| &d.key == key)
    }

    /// Adds or replaces the entry for `key`.
    pub fn remember(&mut self, key: DeviceKey, layout_id: String, source: LayoutSource) {
        let entry = RememberedDevice {
            key,
            layout_id,
            source,
        };
        match self.devices.iter_mut().find(|d| d.key == entry.key) {
            Some(slot) => *slot = entry,
            None => self.devices.push(entry),
        }
    }

    /// The keyboard test's result for `key`, if it has one.
    pub fn test_of(&self, key: &DeviceKey) -> Option<&RememberedTest> {
        self.tests.iter().find(|t| &t.key == key)
    }

    /// Adds or replaces the test result of its key. Returns true when the file changed.
    pub fn set_test(&mut self, test: RememberedTest) -> bool {
        match self.tests.iter_mut().find(|t| t.key == test.key) {
            Some(held) if *held == test => false,
            Some(held) => {
                *held = test;
                true
            }
            None => {
                self.tests.push(test);
                true
            }
        }
    }

    /// Removes the entry; true when there was one.
    pub fn forget(&mut self, key: &DeviceKey) -> bool {
        let before = self.devices.len();
        self.devices.retain(|d| &d.key != key);
        self.devices.len() != before
    }

    /// The colour correction of `key`, if any.
    pub fn switch_of(&self, key: &DeviceKey) -> Option<&SwitchSetting> {
        self.switches
            .iter()
            .find(|s| &s.key == key)
            .map(|s| &s.switch)
    }

    /// Sets (`Some`) or clears (`None`) the correction of `key`. Does not validate: the daemon calls
    /// [`SwitchSetting::validate`] on a request first. Returns true when the file changed.
    pub fn set_switch(&mut self, key: &DeviceKey, switch: Option<SwitchSetting>) -> bool {
        match (self.switches.iter().position(|s| &s.key == key), switch) {
            (Some(i), Some(new)) if self.switches[i].switch == new => false,
            (Some(i), Some(new)) => {
                self.switches[i].switch = new;
                true
            }
            (None, Some(new)) => {
                self.switches.push(RememberedSwitch {
                    key: key.clone(),
                    switch: new,
                });
                true
            }
            (Some(i), None) => {
                self.switches.remove(i);
                true
            }
            (None, None) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_prefers_serial_and_ignores_an_empty_one() {
        assert_eq!(
            DeviceKey::new(0x1400, Some("A1"), 3),
            DeviceKey::Serial {
                pid: 0x1400,
                serial: "A1".into()
            }
        );
        assert_eq!(
            DeviceKey::new(0x1400, Some(""), 3),
            DeviceKey::Index {
                pid: 0x1400,
                index: 3
            }
        );
        assert_eq!(
            DeviceKey::new(0x1400, None, 0),
            DeviceKey::Index {
                pid: 0x1400,
                index: 0
            }
        );
    }

    #[test]
    fn remember_replaces_and_forget_removes() {
        let mut f = DevicesFile::default();
        let k = DeviceKey::new(1, Some("S"), 0);
        f.remember(k.clone(), "a".into(), LayoutSource::Check);
        f.remember(k.clone(), "b".into(), LayoutSource::Manual);
        f.remember(DeviceKey::new(1, None, 0), "c".into(), LayoutSource::Manual);
        assert_eq!(f.devices.len(), 2);
        assert_eq!(f.find(&k).unwrap().layout_id, "b");
        assert!(f.forget(&k));
        assert!(!f.forget(&k));
        assert!(f.find(&k).is_none());
    }

    #[test]
    fn json_roundtrip_and_shape() {
        let mut f = DevicesFile::default();
        f.remember(
            DeviceKey::new(0x1400, Some("S"), 0),
            "wooting-80he-iso".into(),
            LayoutSource::Check,
        );
        f.remember(
            DeviceKey::new(0x1401, None, 1),
            "wooting-two-hesplit".into(),
            LayoutSource::Manual,
        );
        let json = f.to_json().unwrap();
        assert!(json.contains("\"by\": \"serial\"") && json.contains("\"by\": \"index\""));
        assert_eq!(DevicesFile::from_json(&json).unwrap(), f);
    }

    fn jade() -> SwitchSetting {
        SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", [1.0, 0.78, 0.76])
    }

    const V1: &str = r#"{
        "schema": 1,
        "devices": [
            { "key": { "by": "serial", "pid": 5120, "serial": "S" }, "layout_id": "wooting/60he-ansi", "source": "Check" }
        ]
    }"#;

    #[test]
    fn schema_1_loads_unchanged_and_is_written_as_schema_2() {
        let f = DevicesFile::from_json(V1).unwrap();
        assert_eq!(f.schema, 2);
        assert!(f.switches.is_empty());
        let key = DeviceKey::new(5120, Some("S"), 0);
        assert_eq!(f.find(&key).unwrap().layout_id, "wooting/60he-ansi");
        assert_eq!(f.find(&key).unwrap().source, LayoutSource::Check);
        let json = f.to_json().unwrap();
        assert!(
            json.contains("\"schema\": 2") && !json.contains("switches"),
            "{json}"
        );
        assert_eq!(DevicesFile::from_json(&json).unwrap(), f);
    }

    #[test]
    fn schema_2_roundtrips_switches_and_per_key_gains() {
        let key = DeviceKey::new(5120, Some("S"), 0);
        let other = DeviceKey::new(5121, None, 1);
        let mut f = DevicesFile::from_json(V1).unwrap();
        let mut with_keys = jade();
        with_keys.keys.insert(
            crate::KeyId::KeyW,
            crate::switches::KeySwitch::new("tikken/other", "Other", [0.5, 1.0, 1.0]),
        );
        assert!(f.set_switch(&key, Some(jade())));
        // A board with a switch and no remembered layout.
        assert!(f.set_switch(&other, Some(with_keys.clone())));
        let json = f.to_json().unwrap();
        assert!(
            json.contains("\"schema\": 2") && json.contains("\"switches\""),
            "{json}"
        );
        let back = DevicesFile::from_json(&json).unwrap();
        assert_eq!(back, f);
        assert_eq!(back.switch_of(&other), Some(&with_keys));
        assert_eq!(back.find(&other), None);
    }

    #[test]
    fn the_layout_and_the_switch_are_kept_apart() {
        let key = DeviceKey::new(5120, Some("S"), 0);
        let mut f = DevicesFile::default();
        f.remember(key.clone(), "a".into(), LayoutSource::Check);
        f.set_switch(&key, Some(jade()));
        f.remember(key.clone(), "b".into(), LayoutSource::Manual);
        assert_eq!(
            f.switch_of(&key),
            Some(&jade()),
            "a new layout choice keeps the switch"
        );
        assert!(f.forget(&key));
        assert_eq!(
            f.switch_of(&key),
            Some(&jade()),
            "forgetting the layout keeps the switch"
        );

        // Same value: no change to save. Clear: one.
        assert!(!f.set_switch(&key, Some(jade())));
        let mut tweaked = jade();
        tweaked.gains = [1.0, 0.7, 0.7];
        assert!(f.set_switch(&key, Some(tweaked.clone())));
        assert_eq!(f.switches.len(), 1);
        assert_eq!(f.switch_of(&key), Some(&tweaked));
        assert!(f.set_switch(&key, None));
        assert!(!f.set_switch(&key, None));
        assert_eq!(f.switch_of(&key), None);
    }

    #[test]
    fn an_invalid_or_repeated_switch_is_left_out_not_fatal() {
        let key = |n: u32| DeviceKey::new(1, None, n);
        let mut f = DevicesFile::default();
        let mut bad = jade();
        bad.gains = [0.9, 0.5, 0.5]; // largest is not 1.0
        f.set_switch(&key(0), Some(bad));
        f.set_switch(&key(1), Some(jade()));
        let mut json = f.to_json().unwrap();
        // A repeat of key 1, as a hand edit could make.
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut value = value;
        let dup = value["switches"][1].clone();
        value["switches"].as_array_mut().unwrap().push(dup);
        json = value.to_string();

        let (loaded, dropped) = DevicesFile::from_json_report(&json).unwrap();
        let keys: Vec<_> = dropped.iter().map(|d| d.key.clone()).collect();
        assert_eq!(keys, [Some(key(0)), Some(key(1))]);
        assert!(dropped[0].reason.contains("gains"), "{}", dropped[0].reason);
        assert!(dropped[1].reason.contains("same keyboard"));
        assert_eq!(loaded.switches.len(), 1);
        assert_eq!(loaded.switch_of(&key(1)), Some(&jade()));
        assert_eq!(DevicesFile::from_json(&json).unwrap(), loaded);
    }

    #[test]
    fn a_switch_setting_this_build_cannot_read_costs_only_itself() {
        let served = r#"{"key":{"by":"serial","pid":5120,"serial":"S"},"switch":{"id":"a/b","name":"n","gains":[1.0,0.7,0.7]}}"#;
        for bad in [
            // A key this build does not know.
            r#"{"key":{"by":"serial","pid":5120,"serial":"S"},"switch":{"id":"a/b","name":"n","gains":[1.0,0.7,0.7],"keys":{"KeyFromTheFuture":{"id":"a/b","name":"n","gains":[1.0,1.0,1.0]}}}}"#,
            // Two gains.
            r#"{"key":{"by":"serial","pid":5120,"serial":"S"},"switch":{"id":"a/b","name":"n","gains":[1.0,0.7]}}"#,
            // No key to say which board.
            r#"{"switch":{"id":"a/b","name":"n","gains":[1.0,0.7,0.7]}}"#,
            "5",
        ] {
            let json = format!(
                r#"{{"schema":2,"devices":[{{"key":{{"by":"serial","pid":5120,"serial":"S"}},"layout_id":"wooting/60he-ansi","source":"Check"}}],"switches":[{bad},{served}]}}"#
            );
            let (file, dropped) = DevicesFile::from_json_report(&json).unwrap();
            assert_eq!(file.devices.len(), 1, "the layouts stay: {bad}");
            assert_eq!(file.switches.len(), 1, "the other setting stays: {bad}");
            assert_eq!(dropped.len(), 1, "{bad}");
            assert!(!dropped[0].reason.is_empty());
            assert_eq!(
                dropped[0].key.is_some(),
                bad.contains(r#""key":{"by""#),
                "{bad}"
            );
            assert_eq!(DevicesFile::from_json(&json).unwrap(), file);
        }
        // `switches` that is not even a list is still a broken file.
        let json = r#"{"schema":2,"devices":[],"switches":5}"#;
        assert!(matches!(
            DevicesFile::from_json(json),
            Err(DevicesFileError::Json(_))
        ));
    }

    #[test]
    fn a_file_newer_than_schema_2_is_kept_by_the_rule() {
        // A later build adds a field and changes a shape: this build refuses it whole, so the daemon never overwrites.
        let json = r#"{"schema": 3, "devices": "changed", "switches": 5}"#;
        assert!(matches!(
            DevicesFile::from_json(json),
            Err(DevicesFileError::UnknownSchema(3))
        ));
        assert!(
            DevicesFileError::UnknownSchema(3)
                .to_string()
                .contains("1 to 2")
        );
    }

    #[test]
    fn newer_schema_and_garbage_are_errors() {
        assert!(matches!(
            DevicesFile::from_json(r#"{"schema": 3, "devices": []}"#),
            Err(DevicesFileError::UnknownSchema(3))
        ));
        assert!(matches!(
            DevicesFile::from_json(r#"{"schema": 0, "devices": []}"#),
            Err(DevicesFileError::UnknownSchema(0))
        ));
        // A newer file may have changed shape: still a schema error, so the daemon keeps it.
        assert!(matches!(
            DevicesFile::from_json(r#"{"schema": 99, "devices": "changed-shape"}"#),
            Err(DevicesFileError::UnknownSchema(99))
        ));
        assert!(matches!(
            DevicesFile::from_json("{"),
            Err(DevicesFileError::Json(_))
        ));
        assert!(matches!(
            DevicesFile::from_json("{}"),
            Err(DevicesFileError::Json(_))
        ));
    }
}
