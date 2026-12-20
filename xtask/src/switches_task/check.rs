//! The files of the `switches/` folder and what is checked about each (`docs/SWITCHES.md` A4.1).

use std::{fs, path::Path};

use led_core::switches::{SwitchFile, valid_switch_id};

/// A file below `switches/`: its path with `/` separators, and its bytes.
pub struct SourceFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// One refused file: `path` is empty for a problem with the folder as a whole.
#[derive(Debug, PartialEq, Eq)]
pub struct Problem {
    pub path: String,
    pub reason: String,
}

/// Root files that are not switches. Dot files (`.gitattributes`) at the root are skipped too.
const ROOT_FILES: [&str; 3] = ["README.md", "LICENSE", "index.json"];

/// Every file below `dir` except the root files above, sorted by path.
pub fn load(dir: &Path) -> Result<Vec<SourceFile>, String> {
    let mut files = Vec::new();
    walk(dir, "", &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<SourceFile>) -> Result<(), String> {
    let read = |e: std::io::Error| format!("{}: {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(read)? {
        let entry = entry.map_err(read)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if entry.file_type().map_err(read)?.is_dir() {
            walk(&entry.path(), &rel, out)?;
        } else if !prefix.is_empty()
            || !(ROOT_FILES.contains(&name.as_str()) || name.starts_with('.'))
        {
            let bytes =
                fs::read(entry.path()).map_err(|e| format!("{}: {e}", entry.path().display()))?;
            out.push(SourceFile { path: rel, bytes });
        }
    }
    Ok(())
}

/// The valid switch files, in path order, and a [`Problem`] for every other file.
pub fn check(files: &[SourceFile]) -> (Vec<SwitchFile>, Vec<Problem>) {
    let (mut good, mut problems) = (Vec::new(), Vec::new());
    for file in files {
        match check_one(file) {
            Ok(switch) => good.push(switch),
            Err(reason) => problems.push(Problem {
                path: file.path.clone(),
                reason,
            }),
        }
    }
    (good, problems)
}

fn check_one(file: &SourceFile) -> Result<SwitchFile, String> {
    let id = file
        .path
        .strip_suffix(".json")
        .filter(|id| valid_switch_id(id))
        .ok_or("a switch goes in <maker>/<slug>.json, each part 1 to 48 characters of a-z, 0-9 and '-'")?;
    let text = std::str::from_utf8(&file.bytes).map_err(|_| "the file is not UTF-8 text")?;
    let switch = SwitchFile::parse(text).map_err(|e| e.to_string())?;
    if switch.id != id {
        return Err(format!(
            "`id` is \"{}\" but the file is switches/{}: they must match",
            switch.id, file.path
        ));
    }
    Ok(switch)
}
