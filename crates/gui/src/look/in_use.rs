//! `in-use.json` in the data folder: the profiles the GUI made from presets that the user has not touched.
//!
//! The one on the keyboard is the preset in use; any other is left over and is deleted at the next card. Each entry
//! keeps the profile as it was made, and only a profile that still equals it is ever deleted: an edited, renamed or
//! saved one is the user's. Losing this file (or an entry) only makes a profile show up in My looks. A file that
//! cannot be read now, or that a newer led-setter wrote, is never written over.

use std::{
    io,
    path::{Path, PathBuf},
};

use led_core::{Profile, ProfileId, profile::PROFILE_JSON_LIMIT};
use serde::{Deserialize, Serialize};

const SCHEMA: u32 = 1;
const LIMIT: usize = 8 * PROFILE_JSON_LIMIT;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Made {
    /// The preset's id in the list it came from. Empty for the daemon's own first profile.
    pub key: String,
    /// The preset's name, without the " 2" the daemon may have added to the profile.
    pub name: String,
    pub profile: Profile,
}

#[derive(Serialize, Deserialize)]
struct File {
    schema: u32,
    made: Vec<Made>,
}

pub struct InUse {
    path: PathBuf,
    made: Vec<Made>,
}

impl InUse {
    pub fn load(data_dir: &Path) -> Self {
        let mut in_use = Self {
            path: data_dir.join("in-use.json"),
            made: Vec::new(),
        };
        // Logged; every change reads the file again first.
        let _ = in_use.reload();
        in_use
    }

    /// Reads the file again: a second window may have changed it. A damaged file counts as empty; one that cannot be
    /// read now is an error, and what is held here stands.
    pub fn reload(&mut self) -> io::Result<()> {
        let damaged = |e: serde_json::Error| io::Error::new(io::ErrorKind::InvalidData, e);
        let read = catalog::read_limited(&self.path, LIMIT).and_then(|bytes| {
            let file: File = serde_json::from_slice(&bytes).map_err(damaged)?;
            match file.schema {
                SCHEMA => Ok(file.made),
                newer if newer > SCHEMA => Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "a newer led-setter wrote it",
                )),
                _ => Err(io::Error::new(io::ErrorKind::InvalidData, "unknown schema")),
            }
        });
        match read {
            Ok(made) => self.made = made,
            // Not there: nothing was written yet.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                log::warn!("cannot read {}: {e}", self.path.display());
                if e.kind() != io::ErrorKind::InvalidData {
                    return Err(e);
                }
                self.made.clear();
            }
        }
        Ok(())
    }

    /// True on a first run: nothing was ever remembered.
    pub fn never_written(&self) -> bool {
        !self.path.exists() && self.made.is_empty()
    }

    /// Writes the file as it is: the first run is over.
    pub fn remember(&self) -> io::Result<()> {
        self.write(&self.made)
    }

    pub fn all(&self) -> &[Made] {
        &self.made
    }

    pub fn get(&self, id: &ProfileId) -> Option<&Made> {
        self.made.iter().find(|m| &m.profile.id == id)
    }

    /// On an error the entry is held for this run only.
    pub fn add(&mut self, made: Made) -> io::Result<()> {
        let read = self.reload();
        self.made.retain(|m| m.profile.id != made.profile.id);
        self.made.push(made);
        read.and_then(|()| self.write(&self.made))
    }

    /// The profile is the user's from now on (or gone). On an error the entry stays, here and in the file.
    pub fn forget(&mut self, id: &ProfileId) -> io::Result<()> {
        let read = self.reload();
        if self.get(id).is_none() {
            return Ok(());
        }
        read?;
        let left: Vec<Made> = self
            .made
            .iter()
            .filter(|m| &m.profile.id != id)
            .cloned()
            .collect();
        self.write(&left)?;
        self.made = left;
        Ok(())
    }

    fn write(&self, made: &[Made]) -> io::Result<()> {
        let file = File {
            schema: SCHEMA,
            made: made.to_vec(),
        };
        serde_json::to_vec(&file)
            .map_err(io::Error::other)
            .and_then(|json| catalog::write_atomic(&self.path, &json))
            .inspect_err(|e| log::warn!("cannot write {}: {e}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn made() -> Made {
        Made {
            key: "effect/candy".into(),
            name: "Candy".into(),
            profile: Profile::new(ProfileId::new("p1").unwrap(), "Candy 2"),
        }
    }

    #[test]
    fn what_was_made_is_remembered_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let mut in_use = InUse::load(dir.path());
        assert!(in_use.never_written());
        in_use.add(made()).unwrap();
        assert_eq!(
            InUse::load(dir.path()).all(),
            std::slice::from_ref(&made())
        );
        in_use.forget(&made().profile.id).unwrap();
        let again = InUse::load(dir.path());
        assert!(again.all().is_empty() && !again.never_written());
        fs::write(dir.path().join("in-use.json"), "junk").unwrap();
        assert!(InUse::load(dir.path()).all().is_empty());
    }

    #[test]
    fn a_newer_file_is_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("in-use.json");
        let newer = r#"{"schema":2,"made":[]}"#;
        fs::write(&path, newer).unwrap();
        let mut in_use = InUse::load(dir.path());
        assert!(in_use.add(made()).is_err());
        assert!(in_use.forget(&made().profile.id).is_err());
        assert!(in_use.get(&made().profile.id).is_some(), "held for this run");
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
    }
}
