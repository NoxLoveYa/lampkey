//! `in-use.json` in the data folder: the profiles the GUI made from presets that the user has not touched.
//!
//! The one on the keyboard is the preset in use; any other is left over and is deleted at the next card. Each entry
//! keeps the profile as it was made, and only a profile that still equals it is ever deleted: an edited, renamed or
//! saved one is the user's. Losing this file (or an entry) only makes a profile show up in My looks.

use std::{
    fs, io,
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
        in_use.reload();
        in_use
    }

    /// Reads the file again: a second window may have changed it. A file that cannot be read counts as empty.
    pub fn reload(&mut self) {
        let read = catalog::read_limited(&self.path, LIMIT).and_then(|bytes| {
            let file: File = serde_json::from_slice(&bytes)?;
            if file.schema != SCHEMA {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown schema"));
            }
            Ok(file.made)
        });
        match read {
            Ok(made) => self.made = made,
            // Not there: nothing was written yet, or a write failed and what is held here stands.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                log::warn!("cannot read {}: {e}", self.path.display());
                self.made.clear();
            }
        }
    }

    /// True on a first run: nothing was ever remembered.
    pub fn never_written(&self) -> bool {
        !self.path.exists() && self.made.is_empty()
    }

    /// Writes the file as it is: the first run is over.
    pub fn remember(&self) {
        self.write();
    }

    pub fn all(&self) -> &[Made] {
        &self.made
    }

    pub fn get(&self, id: &ProfileId) -> Option<&Made> {
        self.made.iter().find(|m| &m.profile.id == id)
    }

    pub fn add(&mut self, made: Made) {
        self.reload();
        self.made.retain(|m| m.profile.id != made.profile.id);
        self.made.push(made);
        self.write();
    }

    /// The profile is the user's from now on (or gone).
    pub fn forget(&mut self, id: &ProfileId) {
        self.reload();
        if self.get(id).is_some() {
            self.made.retain(|m| &m.profile.id != id);
            self.write();
        }
    }

    /// A write that fails removes the file: an old entry left there could get a kept look deleted later.
    fn write(&self) {
        let file = File {
            schema: SCHEMA,
            made: self.made.clone(),
        };
        let written = serde_json::to_vec(&file)
            .map_err(io::Error::other)
            .and_then(|json| catalog::write_atomic(&self.path, &json));
        if let Err(e) = written {
            log::warn!("cannot write {}: {e}", self.path.display());
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_made_is_remembered_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let mut in_use = InUse::load(dir.path());
        assert!(in_use.never_written());
        let made = Made {
            key: "effect/candy".into(),
            name: "Candy".into(),
            profile: Profile::new(ProfileId::new("p1").unwrap(), "Candy 2"),
        };
        in_use.add(made.clone());
        assert_eq!(InUse::load(dir.path()).all(), std::slice::from_ref(&made));
        in_use.forget(&made.profile.id);
        let again = InUse::load(dir.path());
        assert!(again.all().is_empty() && !again.never_written());
        fs::write(dir.path().join("in-use.json"), "junk").unwrap();
        assert!(InUse::load(dir.path()).all().is_empty());
    }
}
