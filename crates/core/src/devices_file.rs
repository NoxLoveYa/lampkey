//! `devices.json`: layout choices remembered per physical board, so the layout check runs once.
//! The daemon is the only writer (atomic write: `devices.json.tmp`, then rename).
//!
//! Schema 2 adds `switches`, the colour correction per board (`docs/SWITCHES.md` §4.3). Schema 1 files load
//! unchanged and are written back as schema 2. An older build reads schema 2 as `UnknownSchema` and keeps the
//! file, so a downgrade never drops a setting.
//!
//! Each switch setting is read on its own: one that this build cannot read (a key it does not know, a changed
//! shape) or that fails validation is left out and reported, the layouts and the other settings stay. Because
//! such a setting is gone from the next save, any change to the shape of [`SwitchSetting`] or what it holds
//! (a new `KeyId`, a new field) must bump [`DEVICES_SCHEMA`]: an older build then keeps the file whole instead
//! of dropping what it cannot read.
//!
//! A board's key ([`DeviceKey`]) is its USB vendor and product id, with its serial or its enumeration index:
//! `{ "by": "serial", "vid": 4660, "pid": 5120, "serial": "A1" }`. `vid` is not written for Wooting's boards, and
//! a key without it is one of them ([`UNWRITTEN_VID`]). It came without a schema bump, so that an older build
//! still reads the file: that build knows boards by product id alone, and drops `vid` when it saves.

use serde::{Deserialize, Serialize};

use crate::{index_file::schema_of, switches::SwitchSetting};

/// The schema this build writes.
pub const DEVICES_SCHEMA: u32 = 2;
/// The oldest schema this build reads.
const OLDEST_SCHEMA: u32 = 1;

/// What a missing `vid` in a [`DeviceKey`] means, part of the file format: the board is a Wooting. Files from
/// before `vid` hold Wooting boards only, and they are saved as they were, as this id is never written.
///
/// Wooting has two vendor ids: this one, and `0x03EB` for the products `0xFF01` and `0xFF02` of the first One and
/// Two. [`DeviceKey::new`] turns the second into this one. `0x03EB` is Atmel's, shared by many makers: any other
/// product under it keeps its vendor id, as every other brand's board does.
pub const UNWRITTEN_VID: u16 = 0x31E3;

fn unwritten_vid() -> u16 {
    UNWRITTEN_VID
}

fn is_unwritten_vid(vid: &u16) -> bool {
    *vid == UNWRITTEN_VID
}

/// Storage key of a board: VID and PID plus the SDK serial when present, else plus the enumeration index.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "by")]
pub enum DeviceKey {
    #[serde(rename = "serial")]
    Serial {
        #[serde(default = "unwritten_vid", skip_serializing_if = "is_unwritten_vid")]
        vid: u16,
        pid: u16,
        serial: String,
    },
    #[serde(rename = "index")]
    Index {
        #[serde(default = "unwritten_vid", skip_serializing_if = "is_unwritten_vid")]
        vid: u16,
        pid: u16,
        index: u32,
    },
}

impl DeviceKey {
    /// `usb` is `(vid, pid)`, as [`crate::DeviceInfo::usb`]. An empty serial counts as none.
    pub fn new(usb: (u16, u16), serial: Option<&str>, index: u32) -> Self {
        let (vid, pid) = usb;
        // Wooting's second vendor id, see [`UNWRITTEN_VID`].
        let vid = match (vid, pid) {
            (0x03EB, 0xFF01 | 0xFF02) => UNWRITTEN_VID,
            _ => vid,
        };
        match serial.filter(|s| !s.is_empty()) {
            Some(serial) => DeviceKey::Serial {
                vid,
                pid,
                serial: serial.to_owned(),
            },
            None => DeviceKey::Index { vid, pid, index },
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
        }
        let raw: Raw = serde_json::from_str(json)?;
        let mut file = DevicesFile {
            schema: DEVICES_SCHEMA,
            devices: raw.devices,
            switches: Vec::new(),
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

    /// The key of a Wooting on its current vendor id.
    fn wooting(pid: u16, serial: Option<&str>, index: u32) -> DeviceKey {
        DeviceKey::new((0x31E3, pid), serial, index)
    }

    #[test]
    fn key_prefers_serial_and_ignores_an_empty_one() {
        assert_eq!(
            wooting(0x1400, Some("A1"), 3),
            DeviceKey::Serial {
                vid: 0x31E3,
                pid: 0x1400,
                serial: "A1".into()
            }
        );
        assert_eq!(
            wooting(0x1400, Some(""), 3),
            DeviceKey::Index {
                vid: 0x31E3,
                pid: 0x1400,
                index: 3
            }
        );
        assert_eq!(
            wooting(0x1400, None, 0),
            DeviceKey::Index {
                vid: 0x31E3,
                pid: 0x1400,
                index: 0
            }
        );
    }

    /// As 1.2.0 wrote it: no `vid`. 4352 is a Wooting One, 65281 the product id of the first One itself.
    const WRITTEN_BY_1_2_0: &str = r#"{
  "schema": 2,
  "devices": [
    {
      "key": {
        "by": "serial",
        "pid": 5120,
        "serial": "A1"
      },
      "layout_id": "wooting/80he-iso",
      "source": "Check"
    },
    {
      "key": {
        "by": "index",
        "pid": 4352,
        "index": 0
      },
      "layout_id": "wooting/one-iso",
      "source": "Manual"
    },
    {
      "key": {
        "by": "index",
        "pid": 65281,
        "index": 0
      },
      "layout_id": "wooting/one-ansi",
      "source": "Manual"
    }
  ],
  "switches": [
    {
      "key": {
        "by": "serial",
        "pid": 5120,
        "serial": "A1"
      },
      "switch": {
        "id": "gateron/magnetic-jade",
        "name": "Magnetic Jade",
        "gains": [
          1.0,
          0.78,
          0.76
        ]
      }
    },
    {
      "key": {
        "by": "index",
        "pid": 4352,
        "index": 0
      },
      "switch": {
        "id": "gateron/magnetic-jade",
        "name": "Magnetic Jade",
        "gains": [
          1.0,
          0.78,
          0.76
        ]
      }
    }
  ]
}"#;

    #[test]
    fn a_file_of_1_2_0_is_saved_as_it_was_and_its_boards_are_found() {
        let (file, dropped) = DevicesFile::from_json_report(WRITTEN_BY_1_2_0).unwrap();
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(file.to_json().unwrap(), WRITTEN_BY_1_2_0);
        // Schema 1 had no switches; only its number changes on a save.
        let (layouts, _) = WRITTEN_BY_1_2_0.split_once(",\n  \"switches\"").unwrap();
        let v2 = format!("{layouts}\n}}");
        let v1 = v2.replace("\"schema\": 2", "\"schema\": 1");
        assert_eq!(DevicesFile::from_json(&v1).unwrap().to_json().unwrap(), v2);

        let layout = |key| file.find(&key).map(|d| d.layout_id.as_str());
        assert_eq!(
            layout(wooting(0x1400, Some("A1"), 0)),
            Some("wooting/80he-iso")
        );
        // A first One: the provider names it by the model's ids, and either of the board's own finds it too.
        assert_eq!(layout(wooting(0x1100, None, 0)), Some("wooting/one-iso"));
        assert_eq!(
            layout(DeviceKey::new((0x03EB, 0xFF01), None, 0)),
            Some("wooting/one-ansi")
        );
        assert!(file.switch_of(&wooting(0x1100, None, 0)).is_some());
    }

    #[test]
    fn one_product_id_under_two_vendors_is_two_keyboards() {
        // `0x03EB` is shared: only the old One and Two under it are Wooting's.
        for (other, serial) in [(0x1234, Some("S")), (0x03EB, None)] {
            let ours = wooting(0x1400, serial, 0);
            let theirs = DeviceKey::new((other, 0x1400), serial, 0);
            let mut f = DevicesFile::default();
            f.remember(ours.clone(), "ours".into(), LayoutSource::Check);
            f.remember(theirs.clone(), "theirs".into(), LayoutSource::Check);
            f.set_switch(&ours, Some(jade()));
            let mut pale = jade();
            pale.gains = [1.0, 0.9, 0.9];
            f.set_switch(&theirs, Some(pale.clone()));

            let (mut back, dropped) = DevicesFile::from_json_report(&f.to_json().unwrap()).unwrap();
            assert!(dropped.is_empty(), "{dropped:?}");
            assert_eq!(back.find(&ours).unwrap().layout_id, "ours");
            assert_eq!(back.find(&theirs).unwrap().layout_id, "theirs");
            assert_eq!(back.switch_of(&ours), Some(&jade()));
            assert_eq!(back.switch_of(&theirs), Some(&pale));

            assert!(back.forget(&theirs));
            assert!(back.set_switch(&theirs, None));
            assert_eq!(back.find(&ours).unwrap().layout_id, "ours");
            assert_eq!(back.switch_of(&ours), Some(&jade()));
        }
    }

    #[test]
    fn remember_replaces_and_forget_removes() {
        let mut f = DevicesFile::default();
        let k = wooting(1, Some("S"), 0);
        f.remember(k.clone(), "a".into(), LayoutSource::Check);
        f.remember(k.clone(), "b".into(), LayoutSource::Manual);
        f.remember(wooting(1, None, 0), "c".into(), LayoutSource::Manual);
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
            wooting(0x1400, Some("S"), 0),
            "wooting-80he-iso".into(),
            LayoutSource::Check,
        );
        f.remember(
            wooting(0x1401, None, 1),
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
        let key = wooting(5120, Some("S"), 0);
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
        let key = wooting(5120, Some("S"), 0);
        let other = wooting(5121, None, 1);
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
        let key = wooting(5120, Some("S"), 0);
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
        let key = |n: u32| wooting(1, None, n);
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
            // A vendor id that is none: the entry names no board.
            r#"{"key":{"vid":70000,"by":"serial","pid":5120,"serial":"S"},"switch":{"id":"a/b","name":"n","gains":[1.0,0.7,0.7]}}"#,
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
