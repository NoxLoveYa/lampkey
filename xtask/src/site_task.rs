//! `cargo xtask site`: builds the effects as WebAssembly and gathers what the project site loads
//! into `site/gen/` (never committed): `effects.wasm`, the keyboard layouts (the generic boards of
//! `site/layouts` first, then the vendors') with an index, the list of brands `brands.json`, and the
//! repo's `presets/` folder when it has one, its index with what each preset is made of, and the
//! list of effects (`site_data.rs`). It also writes the pages of the site, one HTML file per
//! section of `site/template.html` (`site_pages.rs`), next to the template, and the page with the
//! drawings of all keyboards (`layouts_task`); they are not committed either.

use std::{
    error::Error,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use brands::Brand;

type Res<T> = Result<T, Box<dyn Error>>;

const TARGET: &str = "wasm32-unknown-unknown";

pub(crate) fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub fn run() -> Res<()> {
    let root = root();
    check_target()?;
    let wasm = build_wasm(&root)?;

    let gen_dir = root.join("site").join("gen");
    if gen_dir.exists() {
        fs::remove_dir_all(&gen_dir)?;
    }
    fs::create_dir_all(&gen_dir)?;

    let mut written = Vec::new();
    fs::copy(&wasm, gen_dir.join("effects.wasm"))?;
    written.push("effects.wasm".to_string());
    written.extend(copy_layouts(&root, &gen_dir)?);
    // The brands the page names, in "Which keyboards work?" and over their layouts.
    fs::write(
        gen_dir.join("brands.json"),
        brands_json(brands::BRANDS).to_string(),
    )?;
    written.push("brands.json".to_string());
    copy_dir(
        &presets_source(&root),
        &gen_dir.join("presets"),
        "presets",
        &mut written,
    )?;
    fs::write(
        gen_dir.join("presets").join("index.json"),
        crate::site_data::preset_index(&presets_source(&root))?.to_string(),
    )?;
    fs::write(
        gen_dir.join("effects.json"),
        crate::site_data::effects().to_string(),
    )?;
    written.push("effects.json".to_string());

    let mut pages = crate::site_pages::write_pages(&root.join("site"))?;
    pages.extend(crate::layouts_task::write_site(&root)?);

    for name in &written {
        println!("site/gen/{name}");
    }
    for name in &pages {
        println!("site/{name}");
    }
    println!(
        "wrote {} files; effects.wasm is {} bytes",
        written.len() + pages.len(),
        fs::metadata(gen_dir.join("effects.wasm"))?.len()
    );
    Ok(())
}

pub(crate) fn check_target() -> Res<()> {
    // No rustup (a distro toolchain): let the build report what is missing.
    let Ok(out) = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
    else {
        return Ok(());
    };
    if String::from_utf8_lossy(&out.stdout)
        .lines()
        .any(|l| l.trim() == TARGET)
    {
        return Ok(());
    }
    Err(format!("the {TARGET} target is not installed: run `rustup target add {TARGET}`").into())
}

/// Release build of `effects-wasm`; returns the `.wasm` path cargo reports, wherever the target
/// folder is.
pub(crate) fn build_wasm(root: &Path) -> Res<PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut child = Command::new(cargo)
        .current_dir(root)
        .args([
            "build",
            "--release",
            "--locked",
            "-p",
            "effects-wasm",
            "--target",
            TARGET,
            "--message-format=json-render-diagnostics",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut wasm = None;
    for line in BufReader::new(child.stdout.take().ok_or("no cargo output")?).lines() {
        let msg: serde_json::Value = serde_json::from_str(&line?)?;
        if msg["reason"] == "compiler-artifact" && msg["target"]["name"] == "effects_wasm" {
            let files = msg["filenames"].as_array().into_iter().flatten();
            if let Some(f) = files
                .filter_map(|f| f.as_str())
                .find(|f| f.ends_with(".wasm"))
            {
                wasm = Some(PathBuf::from(f));
            }
        }
    }
    if !child.wait()?.success() {
        return Err("cargo build of effects-wasm failed".into());
    }
    wasm.ok_or_else(|| "cargo built no effects_wasm .wasm file".into())
}

/// `gen/brands.json`: of every registered brand, the folder of its layouts and its name, in the registry's order. Not
/// the catalog's vendors: a brand without a vendor library has no entry there.
fn brands_json(brands: &[Brand]) -> serde_json::Value {
    let list: Vec<_> = brands
        .iter()
        .map(|b| serde_json::json!({ "id": b.id, "name": b.factory.name() }))
        .collect();
    serde_json::json!({ "brands": list })
}

/// Folder of the vendor-neutral boards; their ids start with this.
const GENERIC: &str = "generic";

/// Copies every layout file as `layouts/<id>.json` and writes `layouts/index.json`: the generic
/// boards first (the largest board first, so the default full-size one leads), then the brands' layouts sorted by name.
fn copy_layouts(root: &Path, gen_dir: &Path) -> Res<Vec<String>> {
    let dst = gen_dir.join("layouts");
    let mut written = Vec::new();
    let mut entries: Vec<(bool, usize, String, String)> = Vec::new(); // (vendor layout, rank, name, id)
    for (id, shown, text) in layout_files(root)? {
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("{shown}: {e}"))?;
        if json["id"] != id.as_str() {
            return Err(format!("{shown}: its id is {}, not {id}", json["id"]).into());
        }
        let name = json["name"]
            .as_str()
            .ok_or_else(|| format!("{shown}: no name"))?;
        let vendor = !id.starts_with(&format!("{GENERIC}/"));
        // generic boards: the more keys, the earlier; vendor layouts all tie and go by name
        let rank = if vendor {
            0
        } else {
            usize::MAX - json["keys"].as_array().map_or(0, Vec::len)
        };
        entries.push((vendor, rank, name.to_string(), id.clone()));
        let out = dst.join(format!("{id}.json"));
        fs::create_dir_all(out.parent().unwrap())?;
        fs::write(&out, text)?;
        written.push(format!("layouts/{id}.json"));
    }
    entries.sort();
    let list: Vec<_> = entries
        .iter()
        .map(|(_, _, name, id)| serde_json::json!({ "id": id, "name": name }))
        .collect();
    fs::write(
        dst.join("index.json"),
        serde_json::to_string(&serde_json::json!({ "layouts": list }))?,
    )?;
    written.push("layouts/index.json".to_string());
    Ok(written)
}

/// `(id, what an error calls it, text)` of every layout file: the site's own boards in `site/layouts`, then those of
/// the brands.
fn layout_files(root: &Path) -> Res<Vec<(String, String, String)>> {
    let mut files = Vec::new();
    for provider in sorted_entries(&root.join("site/layouts"))? {
        if !provider.is_dir() {
            continue;
        }
        let provider_name = provider.file_name().unwrap().to_string_lossy().into_owned();
        for file in sorted_entries(&provider)? {
            if file.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let id = format!(
                "{provider_name}/{}",
                file.file_stem().unwrap().to_string_lossy()
            );
            files.push((id, file.display().to_string(), fs::read_to_string(&file)?));
        }
    }
    for brand in brands::BRANDS {
        for (id, text) in brands::files(brand.id) {
            files.push((id.to_owned(), id.to_owned(), text));
        }
    }
    Ok(files)
}

/// Sorted so the output (and the printed list) is the same on every machine.
fn sorted_entries(dir: &Path) -> Res<Vec<PathBuf>> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.sort();
    Ok(paths)
}

/// The repo's `presets/` folder; until it exists, the samples the site ships, so the page always
/// loads `gen/presets/index.json`.
fn presets_source(root: &Path) -> PathBuf {
    let presets = root.join("presets");
    let real_dir = fs::symlink_metadata(&presets).is_ok_and(|m| m.is_dir());
    if real_dir {
        presets
    } else {
        root.join("site").join("samples")
    }
}

/// Copies the `.json` files below `src`, keeping the folders. Symlinks and every other kind of
/// file are skipped: preset folders take community pull requests, and the output is published.
fn copy_dir(src: &Path, dst: &Path, shown: &str, written: &mut Vec<String>) -> Res<()> {
    fs::create_dir_all(dst)?;
    for path in sorted_entries(src)? {
        let kind = fs::symlink_metadata(&path)?.file_type();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if kind.is_dir() {
            copy_dir(&path, &dst.join(&name), &format!("{shown}/{name}"), written)?;
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "json") {
            fs::copy(&path, dst.join(&name))?;
            written.push(format!("{shown}/{name}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_index_lists_generic_boards_first_largest_first_then_vendors_sorted_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let gen_dir = dir.path().join("gen");
        let written = copy_layouts(&root(), &gen_dir).unwrap();
        assert!(written.contains(&"layouts/wooting/60he-ansi.json".to_string()));
        for board in ["ansi-full", "ansi-tkl", "ansi-75", "ansi-60"] {
            assert!(written.contains(&format!("layouts/generic/{board}.json")));
        }
        let index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(gen_dir.join("layouts/index.json")).unwrap())
                .unwrap();
        let layouts = index["layouts"].as_array().unwrap();
        let ids: Vec<&str> = layouts.iter().map(|l| l["id"].as_str().unwrap()).collect();
        let generic = ids.iter().take_while(|i| i.starts_with("generic/")).count();
        assert_eq!(generic, 4, "the generic boards come first: {ids:?}");
        assert!(ids[generic..].iter().all(|i| !i.starts_with("generic/")));
        assert_eq!(
            ids[..generic],
            [
                "generic/ansi-full",
                "generic/ansi-tkl",
                "generic/ansi-75",
                "generic/ansi-60"
            ],
            "the generic boards go by key count, the largest first"
        );
        let names: Vec<&str> = layouts[generic..]
            .iter()
            .map(|l| l["name"].as_str().unwrap())
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        assert_eq!(written.len(), layouts.len() + 1);
    }

    #[test]
    fn the_brand_list_of_the_site_has_every_brand_it_is_given() {
        use led_core::testing::NamedBrand;
        static ACME: NamedBrand = NamedBrand {
            id: "acme-hid",
            name: "Acme",
            keys: false,
        };
        let wooting = brands::BRANDS.iter().find(|b| b.id == "wooting").unwrap();
        let all = [Brand { ..*wooting }, ACME.brand("acme")];
        assert_eq!(
            brands_json(&all),
            serde_json::json!({ "brands": [
                { "id": "wooting", "name": "Wooting" },
                { "id": "acme", "name": "Acme" },
            ]})
        );
    }

    #[test]
    fn generic_boards_are_valid_layouts_with_the_documented_key_counts() {
        use led_core::Layout;
        let dir = root().join("site/layouts/generic");
        for (board, keys) in [
            ("ansi-full", 104),
            ("ansi-tkl", 87),
            ("ansi-75", 81),
            ("ansi-60", 61),
        ] {
            let file = dir.join(format!("{board}.json"));
            let layout = Layout::from_json(&fs::read_to_string(&file).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            assert_eq!(layout.id, format!("generic/{board}"));
            assert_eq!(layout.keys.len(), keys, "{board}");
            layout
                .validate(8, 24)
                .unwrap_or_else(|e| panic!("{board}: {e}"));
        }
    }

    #[test]
    fn copy_dir_keeps_json_files_and_folders_and_skips_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
        fs::create_dir_all(src.join("profile")).unwrap();
        fs::write(src.join("index.json"), "{}").unwrap();
        fs::write(src.join("README.md"), "text").unwrap();
        fs::write(src.join("profile/a.json"), "{}").unwrap();
        fs::write(src.join("profile/a.json.bak"), "{}").unwrap();
        #[cfg(unix)]
        {
            let secret = dir.path().join("secret.json");
            fs::write(&secret, "{}").unwrap();
            std::os::unix::fs::symlink(&secret, src.join("link.json")).unwrap();
            std::os::unix::fs::symlink(dir.path(), src.join("link-dir")).unwrap();
        }
        let mut written = Vec::new();
        copy_dir(&src, &dst, "presets", &mut written).unwrap();
        assert_eq!(written, ["presets/index.json", "presets/profile/a.json"]);
        assert!(dst.join("profile/a.json").is_file());
        assert!(!dst.join("README.md").exists());
        assert!(!dst.join("link.json").exists() && !dst.join("link-dir").exists());
    }

    #[test]
    fn presets_come_from_the_repo_folder_else_from_the_samples() {
        let root = tempfile::tempdir().unwrap();
        let samples = root.path().join("site").join("samples");
        fs::create_dir_all(&samples).unwrap();
        assert_eq!(presets_source(root.path()), samples);
        fs::create_dir(root.path().join("presets")).unwrap();
        assert_eq!(presets_source(root.path()), root.path().join("presets"));
    }
}
