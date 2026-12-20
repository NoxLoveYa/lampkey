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
        let file_type = entry.file_type().map_err(read)?;
        // A link could point outside the folder (a key file, a runner secret) and have its target
        // read into a preset, an index entry and a commit.
        if file_type.is_symlink() {
            return Err(format!("presets/{rel}: symbolic links are not allowed"));
        }
        if file_type.is_dir() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symlinks_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let secret = tmp.path().join("secret.txt");
        fs::write(&secret, "token").unwrap();
        let dir = tmp.path().join("presets");
        fs::create_dir_all(dir.join("effect")).unwrap();
        fs::write(dir.join("effect/a.json"), "{}").unwrap();
        assert_eq!(load(&dir).unwrap().len(), 1);

        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&secret, dir.join("effect/b.json"));
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&secret, dir.join("effect/b.json"));
        if let Err(e) = linked {
            // Windows without Developer Mode or elevation cannot create one: nothing to test here.
            eprintln!("skipped: cannot create a symlink here ({e})");
            return;
        }
        let err = load(&dir).err().expect("the link is refused");
        assert_eq!(err, "presets/effect/b.json: symbolic links are not allowed");

        // A root file that `ROOT_FILES` would skip is refused too.
        fs::remove_file(dir.join("effect/b.json")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, dir.join("README.md")).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&secret, dir.join("README.md")).unwrap();
        assert!(load(&dir).is_err());
    }
}
