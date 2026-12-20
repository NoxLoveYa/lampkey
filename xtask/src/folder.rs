//! The files of a data folder of the repository (`presets/`, `switches/`).

use std::{fs, path::Path};

/// A file below the folder: its path with `/` separators, and its bytes.
pub struct SourceFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Root files that are not data. Dot files (`.gitattributes`) at the root are skipped too.
const ROOT_FILES: [&str; 3] = ["README.md", "LICENSE", "index.json"];

/// Every file below `dir` except the root files above, sorted by path. `name` (`presets`) is the folder as
/// messages call it.
pub fn load(dir: &Path, name: &str) -> Result<Vec<SourceFile>, String> {
    let mut files = Vec::new();
    walk(dir, name, "", &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn walk(dir: &Path, name: &str, prefix: &str, out: &mut Vec<SourceFile>) -> Result<(), String> {
    let read = |e: std::io::Error| format!("{}: {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(read)? {
        let entry = entry.map_err(read)?;
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            file_name.clone()
        } else {
            format!("{prefix}/{file_name}")
        };
        let file_type = entry.file_type().map_err(read)?;
        // A link could point outside the folder (a key file, a runner secret) and have its target
        // read into a file of the list, an index entry and a commit.
        if file_type.is_symlink() {
            return Err(format!("{name}/{rel}: symbolic links are not allowed"));
        }
        if file_type.is_dir() {
            walk(&entry.path(), name, &rel, out)?;
        } else if !prefix.is_empty()
            || !(ROOT_FILES.contains(&file_name.as_str()) || file_name.starts_with('.'))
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
    fn root_files_are_skipped_and_the_rest_is_sorted() {
        let tmp = tempfile::tempdir().unwrap();
        for (path, text) in [
            ("b/z.json", "1"),
            ("a/y.json", "2"),
            ("README.md", "x"),
            ("LICENSE", "x"),
            ("index.json", "x"),
            (".gitattributes", "x"),
            ("notes.json", "{}"),
            ("a/README.md", "kept: only the root ones are skipped"),
        ] {
            let to = tmp.path().join(path);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, text).unwrap();
        }
        let paths: Vec<_> = load(tmp.path(), "switches")
            .unwrap()
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(paths, ["a/README.md", "a/y.json", "b/z.json", "notes.json"]);
    }

    #[test]
    fn symlinks_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let secret = tmp.path().join("secret.txt");
        fs::write(&secret, "token").unwrap();
        let dir = tmp.path().join("presets");
        fs::create_dir_all(dir.join("effect")).unwrap();
        fs::write(dir.join("effect/a.json"), "{}").unwrap();
        assert_eq!(load(&dir, "presets").unwrap().len(), 1);

        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&secret, dir.join("effect/b.json"));
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&secret, dir.join("effect/b.json"));
        if let Err(e) = linked {
            // Windows without Developer Mode or elevation cannot create one: nothing to test here.
            eprintln!("skipped: cannot create a symlink here ({e})");
            return;
        }
        let err = load(&dir, "presets").err().expect("the link is refused");
        assert_eq!(err, "presets/effect/b.json: symbolic links are not allowed");

        // A root file that `ROOT_FILES` would skip is refused too.
        fs::remove_file(dir.join("effect/b.json")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, dir.join("README.md")).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&secret, dir.join("README.md")).unwrap();
        assert!(load(&dir, "switches").is_err());
        assert!(
            load(&dir, "switches")
                .err()
                .unwrap()
                .starts_with("switches/README.md")
        );
    }
}
