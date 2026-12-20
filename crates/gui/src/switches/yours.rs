//! Yours: the user's own switch files in `%APPDATA%\led-setter\switches\<slug>.json` (`docs/SWITCHES.md` §4.2).
//! One file per switch, id `yours/<slug>`, written whole (temp file, then rename). Every file read here is
//! untrusted: it is limited in size, parsed and validated like a file from the internet.

use std::{
    fs, io,
    io::Read,
    path::{Path, PathBuf},
};

use led_core::switches::{SWITCH_FILE_LIMIT, SwitchError, SwitchFile, slugify};

use super::lists::Entry;

const AUTHOR_FILE: &str = "author.txt";

/// Most files read from the folder: the picker stays quick however full it gets.
pub const MAX_FILES: usize = 256;

#[derive(Debug, thiserror::Error)]
pub enum YoursError {
    #[error("can't read the file: {0}")]
    Read(#[source] io::Error),
    #[error("{0}")]
    Invalid(#[from] SwitchError),
    #[error("Yours already holds {MAX_FILES} switches")]
    Full,
    #[error("can't save the switch: {0}")]
    Write(#[source] io::Error),
}

/// What the folder holds: the switches, and the names of the files that could not be used.
#[derive(Debug, Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    pub broken: Vec<String>,
}

pub struct Store {
    dir: PathBuf,
}

/// The text of a file of at most [`SWITCH_FILE_LIMIT`] bytes: a bigger one is refused without being read whole.
fn read_limited(path: &Path) -> Result<String, YoursError> {
    let file = fs::File::open(path).map_err(YoursError::Read)?;
    let mut text = String::new();
    file.take(SWITCH_FILE_LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|e| match e.kind() {
            io::ErrorKind::InvalidData => {
                YoursError::Invalid(SwitchError::Json("the file is not text".into()))
            }
            _ => YoursError::Read(e),
        })?;
    Ok(text)
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The author the user last gave a calibration (`author.txt` next to the switch files); empty when none.
    pub fn author(&self) -> String {
        fs::read_to_string(self.dir.join(AUTHOR_FILE))
            .map(|text| text.trim().to_owned())
            .unwrap_or_default()
    }

    /// Remembers `author` for the next calibration. Best effort: a failure only means it is not remembered.
    pub fn set_author(&self, author: &str) {
        let written = fs::create_dir_all(&self.dir)
            .and_then(|()| fs::write(self.dir.join(AUTHOR_FILE), author));
        if let Err(e) = written {
            log::warn!("cannot remember the author: {e}");
        }
    }

    fn files(&self) -> Vec<PathBuf> {
        let Ok(read) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = read
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
                    && p.is_file()
            })
            .collect();
        files.sort();
        files
    }

    /// Every valid file of the folder (at most [`MAX_FILES`] are looked at). A file whose id is not `yours/<its
    /// file name>`, or that does not parse, is listed in `broken` and left out.
    pub fn list(&self) -> Listing {
        let mut out = Listing::default();
        for path in self.files().into_iter().take(MAX_FILES) {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let stem = path
                .file_stem()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let entry = read_limited(&path)
                .and_then(|text| SwitchFile::parse(&text).map_err(YoursError::from))
                .ok()
                .filter(|f| f.id == format!("yours/{stem}"))
                .map(|f| Entry::from_file(&f));
            match entry {
                Some(e) => out.entries.push(e),
                None => out.broken.push(name),
            }
        }
        out
    }

    /// Copies the switch file at `source` into Yours: the file is read within the size limit and validated first,
    /// then stored as `yours/<slug of its name>` (a copy of a file already there is not stored twice; another
    /// switch with the same name gets `-2`, `-3`, ...).
    pub fn import(&self, source: &Path) -> Result<Entry, YoursError> {
        let file = SwitchFile::parse(&read_limited(source)?)?;
        self.save(file)
    }

    /// Stores `file` under a fresh `yours/<slug>` id taken from its name.
    pub fn save(&self, mut file: SwitchFile) -> Result<Entry, YoursError> {
        let base = slugify(&file.name);
        for n in 1.. {
            let slug = if n == 1 {
                base.clone()
            } else {
                // Keep the whole id within 48 characters per part.
                let suffix = format!("-{n}");
                let keep = base.len().min(48 - suffix.len());
                format!("{}{suffix}", base[..keep].trim_end_matches('-'))
            };
            file.id = format!("yours/{slug}");
            let path = self.dir.join(format!("{slug}.json"));
            let json = file.to_json()?;
            match fs::read_to_string(&path) {
                Ok(existing) if existing == json => return Ok(Entry::from_file(&file)),
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    if self.files().len() >= MAX_FILES {
                        return Err(YoursError::Full);
                    }
                    self.write(&path, &json).map_err(YoursError::Write)?;
                    return Ok(Entry::from_file(&file));
                }
                Err(e) => return Err(YoursError::Write(e)),
            }
        }
        unreachable!("the loop ends by return")
    }

    fn write(&self, path: &Path, json: &str) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    }
}

#[cfg(test)]
mod tests {
    use led_core::switches::{Calibration, How, SWITCH_SCHEMA, Status};

    use super::*;

    fn file(name: &str, calibrations: usize) -> SwitchFile {
        SwitchFile {
            schema: SWITCH_SCHEMA,
            id: "gateron/whatever".into(),
            name: name.into(),
            maker: "Gateron".into(),
            housing: "PC top".into(),
            wootility: None,
            calibrations: (0..calibrations)
                .map(|_| Calibration {
                    author: "me".into(),
                    gains: [1.0, 0.8, 0.75],
                    how: How::Eye3x3,
                    instrument: None,
                    board: "wooting/60he-ansi".into(),
                    date: "2026-12-21".into(),
                })
                .collect(),
        }
    }

    fn setup() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("switches"));
        (dir, store)
    }

    fn write_source(dir: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn a_missing_folder_is_an_empty_list() {
        let (_dir, store) = setup();
        let l = store.list();
        assert!(l.entries.is_empty() && l.broken.is_empty());
    }

    #[test]
    fn import_copies_a_valid_file_into_yours_under_a_yours_id() {
        let (dir, store) = setup();
        let src = write_source(
            &dir,
            "shared.json",
            &file("Magnetic Jade", 1).to_json().unwrap(),
        );
        let e = store.import(&src).unwrap();
        assert_eq!(e.id, "yours/magnetic-jade");
        assert!(e.yours);
        assert_eq!(e.status, Status::Unverified);
        assert_eq!(e.gains, Some([1.0, 0.8, 0.75]));
        let listed = store.list();
        assert_eq!(listed.entries, [e]);
        // The copy reads back as the file of its id, and the source stays.
        assert!(src.exists());
        assert!(
            !dir.path()
                .join("switches")
                .join("magnetic-jade.json.tmp")
                .exists()
        );
    }

    #[test]
    fn importing_twice_stores_once_and_another_switch_of_the_same_name_gets_a_suffix() {
        let (dir, store) = setup();
        let a = write_source(&dir, "a.json", &file("Jade", 1).to_json().unwrap());
        assert_eq!(store.import(&a).unwrap().id, "yours/jade");
        assert_eq!(store.import(&a).unwrap().id, "yours/jade");
        let mut other = file("Jade", 1);
        other.housing = "other housing".into();
        let b = write_source(&dir, "b.json", &other.to_json().unwrap());
        assert_eq!(store.import(&b).unwrap().id, "yours/jade-2");
        assert_eq!(store.list().entries.len(), 2);
    }

    #[test]
    fn an_unmeasured_file_is_listed_as_unmeasured() {
        let (dir, store) = setup();
        let src = write_source(&dir, "u.json", &file("Fresh", 0).to_json().unwrap());
        let e = store.import(&src).unwrap();
        assert_eq!((e.status, e.gains), (Status::Unmeasured, None));
    }

    #[test]
    fn bad_imports_are_refused_with_a_reason_and_store_nothing() {
        let (dir, store) = setup();
        let valid = file("Jade", 1).to_json().unwrap();
        let cases = [
            ("garbage.json", "not json at all".to_owned()),
            (
                "schema.json",
                valid.replace("\"schema\": 1", "\"schema\": 9"),
            ),
            ("gains.json", valid.replace("0.8,", "0.1,")),
            (
                "big.json",
                format!("{valid}{}", " ".repeat(SWITCH_FILE_LIMIT)),
            ),
        ];
        for (name, text) in cases {
            let src = write_source(&dir, name, &text);
            assert!(
                matches!(store.import(&src), Err(YoursError::Invalid(_))),
                "{name}"
            );
        }
        let binary = dir.path().join("bin.json");
        fs::write(&binary, [0xff, 0xfe, 0x00, 0x80]).unwrap();
        assert!(matches!(store.import(&binary), Err(YoursError::Invalid(_))));
        assert!(matches!(
            store.import(&dir.path().join("missing.json")),
            Err(YoursError::Read(_))
        ));
        assert!(store.list().entries.is_empty());
        assert!(!dir.path().join("switches").exists());
    }

    #[test]
    fn broken_and_misnamed_files_are_listed_apart() {
        let (_dir, store) = setup();
        let good = store.save(file("Good", 1)).unwrap();
        let folder = store.dir.clone();
        fs::write(folder.join("junk.json"), "{").unwrap();
        // Valid, but its id says another file name: not trusted as a file of Yours.
        let mut renamed = file("Other", 1);
        renamed.id = "yours/not-this".into();
        fs::write(folder.join("moved.json"), renamed.to_json().unwrap()).unwrap();
        fs::write(folder.join("notes.txt"), "ignored").unwrap();
        let huge = vec![b' '; SWITCH_FILE_LIMIT * 4];
        fs::write(folder.join("huge.json"), huge).unwrap();
        let l = store.list();
        assert_eq!(l.entries, [good]);
        assert_eq!(l.broken, ["huge.json", "junk.json", "moved.json"]);
    }

    #[test]
    fn the_folder_is_capped() {
        let (_dir, store) = setup();
        fs::create_dir_all(&store.dir).unwrap();
        for i in 0..MAX_FILES {
            fs::write(store.dir.join(format!("s{i}.json")), "x").unwrap();
        }
        assert!(matches!(
            store.save(file("One more", 1)),
            Err(YoursError::Full)
        ));
        // Listing never looks at more than the cap either.
        fs::write(store.dir.join("zzz.json"), "x").unwrap();
        assert_eq!(store.list().broken.len(), MAX_FILES);
    }

    #[test]
    fn a_name_that_is_a_windows_device_name_still_saves() {
        let (_dir, store) = setup();
        for (name, id) in [
            ("NUL", "yours/nul-file"),
            ("Con", "yours/con-file"),
            ("com1", "yours/com1-file"),
            ("Nulls", "yours/nulls"),
        ] {
            let saved = store.save(file(name, 1)).unwrap();
            assert_eq!(saved.id, id, "{name}");
            assert!(store.list().entries.iter().any(|e| e.id == id), "{name}");
        }
    }

    #[test]
    fn a_long_name_gets_a_suffix_that_still_fits_the_id() {
        let (_dir, store) = setup();
        let long = "a".repeat(60);
        let first = store.save(file(&long, 1)).unwrap();
        assert_eq!(first.id.len(), "yours/".len() + 48);
        let mut other = file(&long, 1);
        other.housing = "x".into();
        let second = store.save(other).unwrap();
        assert!(second.id.ends_with("-2") && second.id.len() <= "yours/".len() + 48);
        assert_eq!(store.list().entries.len(), 2);
    }
}
