//! `cargo xtask layouts [--out <file>] [<file or folder>...]`: checks keyboard layouts and draws them all on one page to
//! open from disk (`target/layouts.html`). Without a file or folder it takes those of every provider crate.
//!
//! An error (two keys on one cell, a key outside the board) fails the command; an oddity (a gap, a model unlike its
//! sibling) is listed only. The rules for one layout are in `check.rs`, those between layouts in `compare.rs`, and what
//! has to be known of a brand in `brands.rs`. The page of the project site is made of the same parts (`page.rs`).

mod brands;
mod check;
mod compare;
mod page;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use led_core::Layout;

use check::{Board, Finding, Level};

type Res<T> = Result<T, Box<dyn Error>>;

const USAGE: &str = "usage: cargo xtask layouts [--out <file>] [<file or folder>...]";

/// The layouts that could be read, in the order they are shown in, and what the check says of all of them.
struct Checked {
    boards: Vec<Board>,
    findings: Vec<Finding>,
}

pub fn run(args: &[String]) -> Res<()> {
    let root = crate::site_task::root();
    let mut out = root.join("target").join("layouts.html");
    let mut paths = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next().ok_or(USAGE)?.into(),
            flag if flag.starts_with('-') => return Err(USAGE.into()),
            path => paths.push(PathBuf::from(path)),
        }
    }
    if paths.is_empty() {
        paths = provider_folders(&root)?;
    }
    let checked = check_all(&paths)?;

    for f in &checked.findings {
        println!("{:<6} {}: {}", f.level.name(), f.layout, f.text);
        if let Some(reason) = f.reason {
            println!("       known: {reason}");
        }
    }
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&out, page::for_disk(&root, &checked)?)?;

    let errors = checked.count(Level::Error);
    println!(
        "layouts: {}, errors: {errors}, oddities: {}; the drawings are in {}",
        checked.boards.len(),
        checked.count(Level::Oddity),
        out.display()
    );
    if errors > 0 {
        return Err(format!("the layouts have errors ({errors})").into());
    }
    Ok(())
}

/// The page of the project site: `site/keyboards.html` and what it loads, `site/gen/keyboards.json`. Returns their names
/// below `site/`. An error in a layout is shown on the page and stops nothing here.
pub fn write_site(root: &Path) -> Res<Vec<String>> {
    let checked = check_all(&provider_folders(root)?)?;
    let site = root.join("site");
    fs::write(site.join("gen/keyboards.json"), page::data(&checked))?;
    fs::write(site.join("keyboards.html"), page::for_site(root, &checked)?)?;
    Ok(vec!["gen/keyboards.json".into(), "keyboards.html".into()])
}

impl Checked {
    fn count(&self, level: Level) -> usize {
        self.findings.iter().filter(|f| f.level == level).count()
    }
}

/// `crates/provider-*/layouts`.
fn provider_folders(root: &Path) -> Res<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(root.join("crates"))? {
        let path = entry?.path();
        let provider = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("provider-"));
        let layouts = path.join("layouts");
        if provider && layouts.is_dir() {
            dirs.push(layouts);
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// The `.json` files at and below `path`.
fn json_files(path: &Path, out: &mut Vec<PathBuf>) -> Res<()> {
    if !path.is_dir() {
        out.push(path.into());
        return Ok(());
    }
    let mut entries = fs::read_dir(path)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort();
    for entry in entries {
        if entry.is_dir() || entry.extension().is_some_and(|e| e == "json") {
            json_files(&entry, out)?;
        }
    }
    Ok(())
}

fn check_all(paths: &[PathBuf]) -> Res<Checked> {
    let mut files = Vec::new();
    for path in paths {
        json_files(path, &mut files)?;
    }
    if files.is_empty() {
        return Err("no layout files there".into());
    }
    let (mut boards, mut findings) = (Vec::new(), Vec::new());
    let mut ids = BTreeSet::new();
    for file in &files {
        let shown = file.to_string_lossy().replace('\\', "/");
        let text = fs::read_to_string(file).map_err(|e| format!("{shown}: {e}"))?;
        let layout = match Layout::from_json(&text) {
            Ok(layout) => layout,
            Err(e) => {
                let text = format!("The file cannot be read: {e}.");
                findings.push(Finding::new(Level::Error, "file", &shown, &[], text));
                continue;
            }
        };
        // a layout's id is its folder and file name
        if !shown.ends_with(&format!("/{}.json", layout.id)) {
            let text = format!("The file is {shown}, which is not its id.");
            findings.push(Finding::new(Level::Error, "id", &layout.id, &[], text));
        }
        if !ids.insert(layout.id.clone()) {
            let text = "Two files have this id.".to_string();
            findings.push(Finding::new(Level::Error, "id", &layout.id, &[], text));
        }
        boards.push(Board {
            matrix: brands::matrix_size(&layout.model),
            layout,
        });
    }
    // brand by brand, the variants of a model together, the plain one first
    boards.sort_by(|a, b| {
        let key = |b: &Board| {
            let brand = b
                .layout
                .id
                .split('/')
                .next()
                .unwrap_or_default()
                .to_string();
            (brand, b.layout.model.clone(), b.layout.variant)
        };
        key(a).cmp(&key(b))
    });
    findings.extend(boards.iter().flat_map(Board::check));
    findings.extend(compare::compare(&boards));
    findings.sort_by(|a, b| (a.level, &a.layout).cmp(&(b.level, &b.layout)));
    Ok(Checked { boards, findings })
}
