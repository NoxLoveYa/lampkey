//! Every keyboard brand, one line each. The app, the daemon, the window, `xtask` and the site read what there is to
//! know of the brands from here: a new one is its crate, its line below and its line in `Cargo.toml`.

mod packed;

pub use led_core::Brand;
use led_core::Layout;
use packed::PackedLayouts;
pub use packed::files;

macro_rules! brands {
    ($($folder:literal => $provider:ident),+ $(,)?) => {
        /// Every brand, in the order they are registered.
        pub static BRANDS: &[Brand] = &[$(Brand {
            id: $folder,
            factory: $provider::factory(),
            layouts: {
                static LAYOUTS: PackedLayouts = PackedLayouts::new($folder);
                &LAYOUTS
            },
        }),+];
    };
}

// layout folder => provider crate
brands! {
    "wooting" => provider_wooting,
}

/// The layout with this id, of the brand its folder names, or a generic grid; `None` when no build knows it.
pub fn layout(id: &str) -> Option<Layout> {
    if let Some((rows, cols)) = Layout::parse_generic_id(id) {
        return Some(Layout::generic_grid(rows, cols));
    }
    let (folder, _) = id.split_once('/')?;
    BRANDS.iter().find(|b| b.id == folder)?.layout(id)
}

/// A model name without its maker, as a person says it: "60HE+" for "Wooting 60HE+".
pub fn short_model(model: &str) -> &str {
    BRANDS
        .iter()
        .find_map(|b| model.strip_prefix(b.factory.name())?.strip_prefix(' '))
        .unwrap_or(model)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use super::*;

    fn entries(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .map(|all| all.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default()
    }

    /// `crates/provider-*/layouts/<brand>/<name>.json`, as `(id, path)`.
    fn on_disk() -> Vec<(String, PathBuf)> {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let part = |p: &Path| p.file_stem().unwrap().to_string_lossy().into_owned();
        entries(&crates)
            .into_iter()
            .filter(|p| part(p).starts_with("provider-"))
            .flat_map(|p| entries(&p.join("layouts")))
            .flat_map(|folder| entries(&folder))
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .map(|p| (format!("{}/{}", part(p.parent().unwrap()), part(&p)), p))
            .collect()
    }

    /// The layouts are not parsed when the program starts, so this is where a broken one is found, and a brand folder
    /// that is not registered.
    #[test]
    fn every_layout_file_of_a_provider_loads_from_its_brand() {
        let files = on_disk();
        for brand in BRANDS {
            let prefix = format!("{}/", brand.id);
            assert!(
                files.iter().any(|(id, _)| id.starts_with(&prefix)),
                "{} has no layout file",
                brand.id
            );
        }
        for (id, path) in files {
            let shown = path.display();
            let text = fs::read_to_string(&path).unwrap();
            let file = Layout::from_json(&text).unwrap_or_else(|e| panic!("{shown}: {e}"));
            assert_eq!(
                layout(&id),
                Some(file),
                "{shown}: not valid, not under its id, or its folder is not registered"
            );
        }
    }

    #[test]
    fn choices_are_the_variants_of_the_detected_model_in_order() {
        let wooting = BRANDS.iter().find(|b| b.id == "wooting").unwrap();
        let names = |detected: &str| -> Vec<String> {
            let choices = wooting.layout_choices(detected);
            choices.into_iter().map(|c| c.name).collect()
        };
        assert_eq!(
            names("wooting/60he-v2-iso-split"),
            [
                "Wooting 60HE V2 ANSI",
                "Wooting 60HE V2 ISO",
                "Wooting 60HE V2 ANSI, split space bar",
                "Wooting 60HE V2 ISO, split space bar",
            ]
        );
        assert_eq!(
            names("wooting/80he-jis"),
            ["Wooting 80HE ANSI", "Wooting 80HE ISO", "Wooting 80HE JIS"]
        );
        assert_eq!(names("generic-6x14"), ["Generic grid 6 x 14"]);
        assert!(names("wooting/nope-ansi").is_empty());
    }
}
