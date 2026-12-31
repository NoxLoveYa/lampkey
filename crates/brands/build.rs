//! Packs the layout files, `crates/provider-*/layouts/<brand>/<name>.json`: per `<brand>` folder, its files deflated as
//! one, and the id and length of each (src/packed.rs reads them). Those of boards that nobody has tried on real hardware
//! are in `layouts-untested/` instead, and are packed with the feature `untested-boards` only.

use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

use flate2::{Compression, write::DeflateEncoder};

fn main() {
    // A new brand's crate comes with its dependency line.
    println!("cargo::rerun-if-changed=Cargo.toml");
    let mut roots = vec!["layouts"];
    if env::var_os("CARGO_FEATURE_UNTESTED_BOARDS").is_some() {
        roots.push("layouts-untested");
    }
    // Brand folder -> layout id -> file.
    let mut brands: BTreeMap<String, BTreeMap<String, PathBuf>> = BTreeMap::new();
    for provider in entries(Path::new("..")) {
        if !provider.is_dir() || !name(&provider).starts_with("provider-") {
            continue;
        }
        // A folder is watched with all below it, so a file added, changed or removed is seen. A provider that has no
        // layouts yet is watched as a whole for the folder to come.
        if !provider.join("layouts").is_dir() {
            println!("cargo::rerun-if-changed={}", provider.display());
        }
        let layouts = roots.iter().map(|root| provider.join(root));
        let folders = layouts.filter(|path| path.is_dir()).flat_map(|path| {
            println!("cargo::rerun-if-changed={}", path.display());
            entries(&path)
        });
        for folder in folders.filter(|p| p.is_dir()) {
            // Each brand's folder is watched itself too: on NTFS a listing of its parent can still give its old time
            // after a file was removed from it.
            println!("cargo::rerun-if-changed={}", folder.display());
            let brand = name(&folder);
            for file in entries(&folder) {
                if file.extension().is_some_and(|x| x == "json") {
                    let stem = file.file_stem().expect("a file has a name");
                    let id = format!("{brand}/{}", stem.to_string_lossy());
                    let files = brands.entry(brand.clone()).or_default();
                    if let Some(first) = files.insert(id, file.clone()) {
                        panic!("{} and {} have one id", first.display(), file.display());
                    }
                }
            }
        }
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it"));
    let mut table = String::from("&[\n");
    for (brand, files) in &brands {
        let mut packer = DeflateEncoder::new(Vec::new(), Compression::best());
        let mut listed = String::new();
        for (id, file) in files {
            let text = fs::read_to_string(file)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
            packer
                .write_all(text.as_bytes())
                .expect("deflate into memory");
            listed.push_str(&format!("({id:?}, {}),", text.len()));
        }
        let packed = format!("{brand}.deflate");
        fs::write(
            out.join(&packed),
            packer.finish().expect("deflate into memory"),
        )
        .expect("write the packed layouts");
        table.push_str(&format!(
            "({brand:?}, &[{listed}], include_bytes!(concat!(env!(\"OUT_DIR\"), {:?}))),\n",
            format!("/{packed}")
        ));
    }
    table.push(']');
    fs::write(out.join("packed.rs"), table).expect("write the table of packed layouts");
}

/// What is in `dir`, sorted so that the program is the same on every machine.
fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .map(|entry| entry.expect("cannot list a folder").path())
        .collect();
    paths.sort();
    paths
}

fn name(path: &Path) -> String {
    path.file_name()
        .expect("a listed entry has a name")
        .to_string_lossy()
        .into_owned()
}
