//! The files of the `presets/` folder.

use std::{fs, path::Path};

/// A file below `presets/`: its path with `/` separators, and its bytes.
pub struct SourceFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Root files that are not presets. Dot files (`.gitattributes`) at the root are skipped too.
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
