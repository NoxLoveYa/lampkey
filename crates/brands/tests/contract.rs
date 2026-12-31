//! The contract of a keyboard brand: what every one of `BRANDS` keeps. No brand is named here, so a new one is held to
//! it with no line of its own. Each failure says what to do. How a brand without a vendor library treats a keyboard is
//! for its own tests, with `led_core::testing::hid_rules`.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use brands::{BRANDS, Brand, CRATES, LEFT_OUT};
use led_core::{
    Layout, ProviderError,
    hid::{HidAsking, HidBoard, HidBus, LightHid},
    preset::valid_layout_id,
    provider::UsbMatch,
    testing::StandBus,
};

#[track_caller]
fn keeps(problems: Vec<String>) {
    assert!(problems.is_empty(), "\n\n{}\n\n", problems.join("\n"));
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map(|all| all.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    paths.sort();
    paths
}

/// The `.json` files at any depth below `dir`.
fn json_files(dir: &Path) -> Vec<PathBuf> {
    entries(dir)
        .into_iter()
        .flat_map(|path| match path.is_dir() {
            true => json_files(&path),
            false if path.extension().is_some_and(|x| x == "json") => vec![path],
            false => Vec::new(),
        })
        .collect()
}

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The folder of a crate named in code: `provider_wooting` is in `crates/provider-wooting`.
fn folder(name: &str) -> String {
    name.replace('_', "-")
}

#[test]
fn every_provider_folder_is_a_registered_brand() {
    let left_out = LEFT_OUT.iter().map(|(_, name, _)| name);
    let registered: BTreeSet<String> = CRATES
        .iter()
        .chain(left_out)
        .map(|name| folder(name))
        .collect();
    let problems = entries(&crates_dir())
        .iter()
        .filter(|path| path.is_dir())
        .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
        .filter(|dir| dir.starts_with("provider-") && !registered.contains(dir))
        .map(|dir| {
            let name = dir.replace('-', "_");
            format!(
                "crates/{dir} is not registered. Add `\"<its layouts folder>\" => {name},` to `brands!` in \
                 crates/brands/src/lib.rs (below `untested:` while no board of it was tried on real hardware), and \
                 the crate to [dependencies] in crates/brands/Cargo.toml."
            )
        })
        .collect();
    keeps(problems);
}

/// A build without `untested-boards`, as a release is, has nothing of a brand that is below `untested:`.
#[test]
fn a_brand_left_out_has_nothing_in_this_build() {
    let mut problems = Vec::new();
    for &(id, name, factory) in LEFT_OUT {
        if !factory.usb_matches().is_empty() {
            problems.push(format!(
                "{id}: it is below `untested:` in crates/brands/src/lib.rs, yet its crate has USB ids without the \
                 feature `untested-boards`, so a board of it was tried: move its line above `untested:`. If not, \
                 gate the model with that feature."
            ));
        }
        if !brands::files(id).is_empty() {
            problems.push(format!(
                "{id}: this build leaves the brand out and still packs its layout files. Those of boards nobody has \
                 tried go in crates/{}/layouts-untested/{id}/.",
                folder(name)
            ));
        }
    }
    keeps(problems);
}

#[test]
fn brand_ids_are_valid_and_unique() {
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    for brand in BRANDS {
        let (id, provider, name) = (brand.id, brand.factory.id(), brand.factory.name());
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if id.is_empty() || !id.bytes().all(plain) {
            problems.push(format!(
                "Brand \"{id}\": its layouts folder is the first part of every layout id. Name it in a-z, 0-9 \
                 and '-', under layouts/ and in `brands!`."
            ));
        }
        if !catalog::is_provider_id(provider) {
            problems.push(format!(
                "{id}: ProviderFactory::id() is \"{provider}\". Use 1 to 64 of A-Z, a-z, 0-9, '-' and '_'."
            ));
        }
        for (what, value) in [
            ("layouts folder", id),
            ("ProviderFactory::id()", provider),
            ("ProviderFactory::name()", name),
        ] {
            if !seen.insert((what, value)) {
                problems.push(format!(
                    "Two brands have the {what} \"{value}\". Give the new one its own."
                ));
            }
        }
    }
    keeps(problems);
}

#[test]
fn every_usb_id_starts_one_brand_at_most() {
    let mut problems = Vec::new();
    for (i, brand) in BRANDS.iter().enumerate() {
        let mine = brand.factory.usb_matches();
        if mine.is_empty() {
            problems.push(format!(
                "{}: usb_matches() is empty, so the daemon never starts this brand. List the USB ids of its \
                 boards.",
                brand.id
            ));
        }
        for other in &BRANDS[i + 1..] {
            for a in mine {
                for b in other.factory.usb_matches() {
                    if a.vid == b.vid && (a.pid ^ b.pid) & a.pid_mask & b.pid_mask == 0 {
                        let pid = a.pid & a.pid_mask | b.pid & b.pid_mask;
                        problems.push(format!(
                            "{} and {} both match the USB id {:04x}:{pid:04x}, so the daemon would start both \
                             for one keyboard. Match your own boards only: their product ids, with pid_mask \
                             0xFFFF.",
                            brand.id, other.id, a.vid
                        ));
                    }
                }
            }
        }
    }
    keeps(problems);
}

/// What is wrong with one layout file of `brand`, whose files belong in one of `homes`.
fn check_layout(brand: &Brand, homes: &[PathBuf], file: &Path) -> Result<(), String> {
    let folder = brand.id;
    if !homes.iter().any(|home| file.parent() == Some(home)) {
        return Err(format!(
            "The program does not read it there. The layout files of this brand go in layouts/{folder}/, the \
             folder it has in `brands!`."
        ));
    }
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let id = format!("{folder}/{stem}");
    let text = fs::read_to_string(file).map_err(|e| format!("Cannot be read: {e}."))?;
    let layout = Layout::from_json(&text).map_err(|e| {
        format!("Does not parse: {e}. Compare it with the layout file of another board.")
    })?;
    if layout.id != id {
        return Err(format!(
            "Its \"id\" is \"{}\". The id is the folder and the file name: set it to \"{id}\", or rename the \
             file.",
            layout.id
        ));
    }
    if !valid_layout_id(&id) {
        return Err(format!(
            "\"{id}\" is not a layout id. Name the file in a-z, 0-9 and '-'."
        ));
    }
    let (model, maker) = (&layout.model, brand.factory.name());
    let named = model
        .strip_prefix(maker)
        .and_then(|rest| rest.strip_prefix(' '));
    if named.is_none() {
        return Err(format!(
            "Its \"model\" is \"{model}\". It begins with the brand's name, as ProviderFactory::name() gives it: \
             \"{maker} <model>\"."
        ));
    }
    let (rows, cols) = brand.factory.matrix_size(model).ok_or_else(|| {
        format!(
            "ProviderFactory::matrix_size(\"{model}\") is None. Answer with the (rows, columns) of that model's \
             light matrix, so that the cells of the file are checked, or correct its \"model\"."
        )
    })?;
    layout.validate(rows, cols).map_err(|e| {
        format!("Is not valid: {e}. `cargo xtask layouts` draws the board with what is wrong.")
    })?;
    // The program has its own packed copy of the files.
    if brands::layout(&id) != Some(layout) {
        return Err(
            "The program does not have it as it is here: see crates/brands/build.rs, which packs the \
             files."
                .into(),
        );
    }
    Ok(())
}

#[test]
fn every_layout_file_is_right() {
    // As crates/brands/build.rs packs them.
    let mut roots = vec!["layouts"];
    if cfg!(feature = "untested-boards") {
        roots.push("layouts-untested");
    }
    let mut problems = Vec::new();
    for (brand, name) in BRANDS.iter().zip(CRATES) {
        let dir = folder(name);
        let provider = crates_dir().join(&dir);
        let layouts: Vec<PathBuf> = roots.iter().map(|root| provider.join(root)).collect();
        let homes: Vec<PathBuf> = layouts.iter().map(|path| path.join(brand.id)).collect();
        let files: Vec<PathBuf> = layouts.iter().flat_map(|path| json_files(path)).collect();
        if !homes
            .iter()
            .any(|home| files.iter().any(|file| file.parent() == Some(home)))
        {
            problems.push(format!(
                "{id}: no layout file. A brand has at least one: crates/{dir}/layouts/{id}/<model>-<variant>.json.",
                id = brand.id
            ));
        }
        for file in files {
            if let Err(wrong) = check_layout(brand, &homes, &file) {
                let below = file.strip_prefix(&provider).unwrap_or(&file);
                let below = below.to_string_lossy().replace('\\', "/");
                problems.push(format!("crates/{dir}/{below}: {wrong}"));
            }
        }
    }
    keeps(problems);
}

/// `vid:pid` of exact ids, `vid:pid/mask` of others.
fn shown(matches: &[UsbMatch]) -> BTreeSet<String> {
    let shown = |m: &UsbMatch| match m.pid_mask {
        0xFFFF => format!("{:04x}:{:04x}", m.vid, m.pid),
        mask => format!("{:04x}:{:04x}/{mask:04x}", m.vid, m.pid),
    };
    matches.iter().map(shown).collect()
}

#[test]
fn a_brand_of_the_catalog_has_the_same_usb_ids_there() {
    let mut problems = Vec::new();
    for brand in BRANDS {
        let Some(entry) = catalog::embedded().provider(brand.factory.id()) else {
            continue;
        };
        let (here, there) = (
            shown(brand.factory.usb_matches()),
            shown(&entry.usb_matches()),
        );
        if here != there {
            problems.push(format!(
                "{}: the \"match\" of \"{}\" in catalog/catalog.json and usb_matches() differ. Only in \
                 usb_matches(): {:?}. Only in the catalog: {:?}. Make them the same (the catalog is signed after \
                 the merge).",
                brand.id,
                entry.id,
                here.difference(&there).collect::<Vec<_>>(),
                there.difference(&here).collect::<Vec<_>>()
            ));
        }
    }
    keeps(problems);
}

/// The stand-in bus with no keyboard on it, which notes the ids it is asked for.
struct Asked {
    bus: &'static StandBus<()>,
    ids: Mutex<Vec<UsbMatch>>,
}

impl HidBus for Asked {
    fn boards(&self, hid: &LightHid) -> io::Result<Vec<HidBoard>> {
        let exact = hid.hid.boards.iter().map(|board| UsbMatch {
            vid: board.usb.0,
            pid: board.usb.1,
            pid_mask: 0xFFFF,
        });
        self.ids.lock().unwrap().extend(exact);
        self.bus.boards(hid)
    }

    fn still_there(&self, hid: &LightHid, board: &HidBoard) -> io::Result<bool> {
        self.bus.still_there(hid, board)
    }

    fn open(&self, hid: &LightHid, board: &HidBoard) -> io::Result<HidAsking> {
        self.bus.open(hid, board)
    }
}

/// A brand that is not in the catalog has no vendor library: it loads without one, and reaches its boards over HID,
/// where the ids it opens are the ones that start it.
fn check_without_library(brand: &Brand) -> Result<(), String> {
    let (id, provider) = (brand.id, brand.factory.id());
    let bus: &'static Asked = Box::leak(Box::new(Asked {
        bus: StandBus::leak(|_, _| None),
        ids: Mutex::default(),
    }));
    let mut loaded = brand.factory.load(None, bus).map_err(|e| match e {
        ProviderError::NotInstalled => format!(
            "{id}: load(None, ..) answers NotInstalled, but catalog/catalog.json has no \"{provider}\", so the app \
             has nothing to install. With a vendor library, add its entry (catalog/README.md); without one, \
             ignore `lib` and return the provider."
        ),
        e => format!(
            "{id}: load(None, ..) fails: {e}. A brand with no catalog entry returns its provider without one, and \
             without a keyboard."
        ),
    })?;
    loaded.devices().map_err(|e| {
        format!("{id}: devices() fails with no keyboard: {e}. The answer is an empty list.")
    })?;
    let opened = shown(&bus.ids.lock().unwrap());
    if opened.is_empty() {
        return Err(format!(
            "{id}: devices() asked the HID bus for no boards. A brand with no catalog entry reaches its boards \
             through `hid`: return a led_core::HidProvider."
        ));
    }
    let started = shown(brand.factory.usb_matches());
    if started != opened {
        return Err(format!(
            "{id}: usb_matches() and hid().boards must name the same ids, each exact (pid_mask 0xFFFF). Only in \
             usb_matches(): {:?}. Only in hid(): {:?}. The daemon starts the brand for the first and opens the \
             second.",
            started.difference(&opened).collect::<Vec<_>>(),
            opened.difference(&started).collect::<Vec<_>>()
        ));
    }
    Ok(())
}

#[test]
fn a_brand_without_a_catalog_entry_loads_and_opens_what_it_matches() {
    let problems = BRANDS
        .iter()
        .filter(|brand| catalog::embedded().provider(brand.factory.id()).is_none())
        .filter_map(|brand| check_without_library(brand).err())
        .collect();
    keeps(problems);
}
