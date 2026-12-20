//! `devices.json`: layout choices remembered per physical board, so the layout check runs once.
//! The daemon is the only writer (atomic write: `devices.json.tmp`, then rename).

use serde::{Deserialize, Serialize};

pub const DEVICES_SCHEMA: u32 = 1;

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

#[derive(Debug, thiserror::Error)]
pub enum DevicesFileError {
    #[error("devices.json: {0}")]
    Json(#[from] serde_json::Error),
    /// Newer than this build understands: the daemon skips the file and never overwrites it.
    #[error("devices.json has schema {0}, this build reads {DEVICES_SCHEMA}")]
    UnknownSchema(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicesFile {
    pub schema: u32,
    pub devices: Vec<RememberedDevice>,
}

impl Default for DevicesFile {
    fn default() -> Self {
        Self {
            schema: DEVICES_SCHEMA,
            devices: Vec::new(),
        }
    }
}

impl DevicesFile {
    /// Reads only the schema first: a newer file whose other fields changed shape is `UnknownSchema`, not a parse error.
    pub fn from_json(json: &str) -> Result<Self, DevicesFileError> {
        #[derive(Deserialize)]
        struct Head {
            schema: u32,
        }
        let head: Head = serde_json::from_str(json)?;
        if head.schema != DEVICES_SCHEMA {
            return Err(DevicesFileError::UnknownSchema(head.schema));
        }
        Ok(serde_json::from_str(json)?)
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

    #[test]
    fn newer_schema_and_garbage_are_errors() {
        assert!(matches!(
            DevicesFile::from_json(r#"{"schema": 2, "devices": []}"#),
            Err(DevicesFileError::UnknownSchema(2))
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
