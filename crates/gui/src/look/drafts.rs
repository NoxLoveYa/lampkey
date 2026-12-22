//! Unsaved changes on disk: `drafts/<id>.json` in the data folder, one file per look, written atomically by the GUI.
//!
//! A draft holds the saved look it was made from (`base`) next to the edited one, so a look that changed somewhere
//! else (tray, second window) is noticed. Such a draft never overwrites the newer saved look: Save makes a new look
//! of it ("Name 2"), and Undo changes shows the newer one. A draft whose look was deleted elsewhere becomes a look
//! of its own. A damaged file is renamed `<name>.bad`, never deleted. One that cannot be read now, or that a newer
//! led-setter wrote, stays where it is; it is moved aside the same way only when new changes need its name.

use std::{
    collections::HashSet,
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
    /// Ids whose file was read or written here. Any other file under a draft's name is not ours to overwrite.
    ours: HashSet<ProfileId>,
}

impl Drafts {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("drafts"),
            ours: HashSet::new(),
        }
    }

    /// Every draft, and the names of the damaged files (now `.bad`). No folder is no draft.
    pub fn load(&mut self) -> (Vec<Unsaved>, Vec<String>) {
        let (mut drafts, mut broken) = (Vec::new(), Vec::new());
        let files = match fs::read_dir(&self.dir) {
            Ok(files) => files,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    log::warn!("cannot read {}: {e}", self.dir.display());
                }
                return (drafts, broken);
            }
        };
        for path in files.filter_map(Result::ok).map(|e| e.path()) {
            if path.extension().is_none_or(|x| x != "json") {
                continue;
            }
            match read(&path) {
                Ok(draft) => {
                    self.ours.insert(draft.base.id.clone());
                    drafts.push(draft);
                }
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    log::warn!("unreadable draft {}: {e}", path.display());
                    if let Err(e) = set_aside(&path) {
                        log::warn!("cannot set {} aside: {e}", path.display());
                    }
                    broken.extend(path.file_name().map(|n| n.to_string_lossy().into_owned()));
                }
                Err(e) => log::warn!("draft {} is left alone: {e}", path.display()),
            }
        }
        broken.sort();
        (drafts, broken)
    }

    pub fn write(&mut self, draft: &Unsaved) -> io::Result<()> {
        let file = File {
            schema: SCHEMA,
            base: draft.base.clone(),
            edited: draft.edited.clone(),
        };
        let json = serde_json::to_vec(&file).map_err(io::Error::other)?;
        let id = &draft.base.id;
        let path = self.path(id);
        if !self.ours.contains(id) {
            match set_aside(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        catalog::write_atomic(&path, &json)?;
        self.ours.insert(id.clone());
        Ok(())
    }

    /// Removes a file that is ours. No file is fine: the draft may not have been written yet.
    pub fn remove(&mut self, id: &ProfileId) -> io::Result<()> {
        if !self.ours.contains(id) {
            return Ok(());
        }
        match fs::remove_file(self.path(id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// A file is there under the name of `id`.
    pub fn has(&self, id: &ProfileId) -> bool {
        self.path(id).exists()
    }

    fn path(&self, id: &ProfileId) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
}

/// Renames to the first free of `<name>.bad`, `<name>.bad.1`, ...
fn set_aside(path: &Path) -> io::Result<()> {
    let named = |suffix: String| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    let free = std::iter::once(named(".bad".to_owned()))
        .chain((1..).map(|n| named(format!(".bad.{n}"))))
        .find(|p| !p.exists())
        .expect("an unbounded range has a free name");
    fs::rename(path, free)
}

/// `InvalidData`: damaged. Any other error: it cannot be read now, or a newer led-setter wrote it.
fn read(path: &Path) -> io::Result<Unsaved> {
    #[derive(Deserialize)]
    struct Head {
        schema: u32,
    }
    let invalid = |why: String| io::Error::new(io::ErrorKind::InvalidData, why);
    let bytes = catalog::read_limited(path, LIMIT)?;
    // The schema first: a newer file may have changed shape.
    let head: Head = serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    if head.schema > SCHEMA {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("schema {} is newer than this build", head.schema),
        ));
    }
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
        let mut drafts = Drafts::new(dir.path());
        drafts.write(&draft("a")).unwrap();
        assert_eq!(drafts.load(), (vec![draft("a")], vec![]));
        drafts.remove(&ProfileId::new("a").unwrap()).unwrap();
        drafts.remove(&ProfileId::new("a").unwrap()).unwrap();
        assert_eq!(drafts.load(), (vec![], vec![]));
    }

    #[test]
    fn a_broken_file_is_set_aside_and_the_others_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut drafts = Drafts::new(dir.path());
        drafts.write(&draft("a")).unwrap();
        let folder = dir.path().join("drafts");
        fs::write(folder.join("b.json"), "{ half").unwrap();
        // A file under another look's name is not that look's draft.
        fs::copy(folder.join("a.json"), folder.join("c.json")).unwrap();
        let (read, broken) = drafts.load();
        assert_eq!(read, vec![draft("a")]);
        assert_eq!(broken, ["b.json", "c.json"]);
        assert!(folder.join("b.json.bad").exists() && !folder.join("b.json").exists());
        // A second one of the same name does not replace the first.
        fs::write(folder.join("b.json"), "{ other").unwrap();
        drafts.load();
        let bad = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(
            (bad("b.json.bad"), bad("b.json.bad.1")),
            ("{ half".into(), "{ other".into())
        );
    }

    #[test]
    fn a_newer_draft_stays_until_its_name_is_needed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("drafts");
        fs::create_dir_all(&folder).unwrap();
        let newer = r#"{"schema":2,"base":"changed shape"}"#;
        fs::write(folder.join("a.json"), newer).unwrap();
        let mut drafts = Drafts::new(dir.path());
        assert_eq!(drafts.load(), (vec![], vec![]));
        drafts.remove(&ProfileId::new("a").unwrap()).unwrap();
        assert_eq!(fs::read_to_string(folder.join("a.json")).unwrap(), newer);
        drafts.write(&draft("a")).unwrap();
        assert_eq!(
            fs::read_to_string(folder.join("a.json.bad")).unwrap(),
            newer
        );
        assert_eq!(drafts.load(), (vec![draft("a")], vec![]));
    }
}
