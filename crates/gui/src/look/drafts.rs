//! Unsaved changes on disk: `drafts/<id>.json` in the data folder, one file per look, written atomically by the GUI.
//!
//! A draft holds the saved look it was made from (`base`) next to the edited one, so a look that changed somewhere
//! else (tray, second window) is noticed. Such a draft never overwrites the newer saved look: Save makes a new look
//! of it ("Name 2"), and Undo changes shows the newer one. A draft whose look was deleted elsewhere becomes a look
//! of its own. A file that cannot be read is renamed `<name>.bad`, never deleted.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use led_core::{Profile, ProfileId, profile::PROFILE_JSON_LIMIT};
use serde::{Deserialize, Serialize};

const SCHEMA: u32 = 1;
/// Two profiles and the wrapper.
const LIMIT: usize = 2 * PROFILE_JSON_LIMIT + 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Unsaved {
    /// The saved look the changes started from.
    pub base: Profile,
    /// The look as edited. Same id as `base`.
    pub edited: Profile,
}

#[derive(Serialize, Deserialize)]
struct File {
    schema: u32,
    base: Profile,
    edited: Profile,
}

pub struct Drafts {
    dir: PathBuf,
}

impl Drafts {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("drafts"),
        }
    }

    /// Every draft, and the names of the files that could not be read (now `.bad`). No folder is no draft.
    pub fn load(&self) -> (Vec<Unsaved>, Vec<String>) {
        let (mut drafts, mut broken) = (Vec::new(), Vec::new());
        let Ok(files) = fs::read_dir(&self.dir) else {
            return (drafts, broken);
        };
        for path in files.filter_map(Result::ok).map(|e| e.path()) {
            if path.extension().is_none_or(|x| x != "json") {
                continue;
            }
            match read(&path) {
                Ok(draft) => drafts.push(draft),
                Err(e) => {
                    log::warn!("unreadable draft {}: {e}", path.display());
                    let mut bad = path.clone().into_os_string();
                    bad.push(".bad");
                    if let Err(e) = fs::rename(&path, bad) {
                        log::warn!("cannot set {} aside: {e}", path.display());
                    }
                    broken.extend(path.file_name().map(|n| n.to_string_lossy().into_owned()));
                }
            }
        }
        (drafts, broken)
    }

    pub fn write(&self, draft: &Unsaved) -> io::Result<()> {
        let file = File {
            schema: SCHEMA,
            base: draft.base.clone(),
            edited: draft.edited.clone(),
        };
        let json = serde_json::to_vec(&file).map_err(io::Error::other)?;
        catalog::write_atomic(&self.path(&draft.base.id), &json)
    }

    /// No file is fine: the draft may not have been written yet.
    pub fn remove(&self, id: &ProfileId) -> io::Result<()> {
        match fs::remove_file(self.path(id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn path(&self, id: &ProfileId) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
}

fn read(path: &Path) -> io::Result<Unsaved> {
    let invalid = |why: String| io::Error::new(io::ErrorKind::InvalidData, why);
    let bytes = catalog::read_limited(path, LIMIT)?;
    let file: File = serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    let named = path.file_stem().is_some_and(|s| s == file.base.id.as_str());
    if file.schema != SCHEMA || !named || file.base.id != file.edited.id {
        return Err(invalid("not the draft its file name says".to_owned()));
    }
    for profile in [&file.base, &file.edited] {
        profile.validate().map_err(|e| invalid(e.to_string()))?;
    }
    Ok(Unsaved {
        base: file.base,
        edited: file.edited,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(id: &str) -> Unsaved {
        let base = Profile::new(ProfileId::new(id).unwrap(), "Desk");
        let mut edited = base.clone();
        edited.brightness = 0.5;
        Unsaved { base, edited }
    }

    #[test]
    fn a_draft_is_read_back_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let drafts = Drafts::new(dir.path());
        drafts.write(&draft("a")).unwrap();
        assert_eq!(drafts.load(), (vec![draft("a")], vec![]));
        drafts.remove(&ProfileId::new("a").unwrap()).unwrap();
        drafts.remove(&ProfileId::new("a").unwrap()).unwrap();
        assert_eq!(drafts.load(), (vec![], vec![]));
    }

    #[test]
    fn a_broken_file_is_set_aside_and_the_others_load() {
        let dir = tempfile::tempdir().unwrap();
        let drafts = Drafts::new(dir.path());
        drafts.write(&draft("a")).unwrap();
        let folder = dir.path().join("drafts");
        fs::write(folder.join("b.json"), "{ half").unwrap();
        // A file under another look's name is not that look's draft.
        fs::copy(folder.join("a.json"), folder.join("c.json")).unwrap();
        let (read, mut broken) = drafts.load();
        broken.sort();
        assert_eq!(read, vec![draft("a")]);
        assert_eq!(broken, ["b.json", "c.json"]);
        assert!(folder.join("b.json.bad").exists() && !folder.join("b.json").exists());
    }
}
