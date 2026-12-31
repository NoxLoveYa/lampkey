//! Every keyboard brand, one line each. The app, the daemon, the window, `xtask` and the site read what there is to
//! know of the brands from here: a new one is its crate, its line below and its line in `Cargo.toml`.

mod packed;

pub use led_core::Brand;
use led_core::{Layout, provider::ProviderFactory};
use packed::PackedLayouts;
pub use packed::files;

macro_rules! brand {
    ($folder:literal, $provider:ident) => {
        Brand {
            id: $folder,
            factory: $provider::factory(),
            layouts: {
                static LAYOUTS: PackedLayouts = PackedLayouts::new($folder);
                &LAYOUTS
            },
        }
    };
}

macro_rules! brands {
    (
        $($folder:literal => $provider:ident,)+
        untested: $($new_folder:literal => $new:ident,)*
    ) => {
        /// Every brand of this build, in the order they are registered.
        pub static BRANDS: &[Brand] = &[
            $(brand!($folder, $provider),)+
            $(#[cfg(feature = "untested-boards")] brand!($new_folder, $new),)*
        ];

        /// The crate of each of [`BRANDS`], in the same order, as it is named in code: `provider_wooting`. For the
        /// contract test, which looks for a provider folder that is not registered.
        pub static CRATES: &[&str] = &[
            $(stringify!($provider),)+
            $(#[cfg(feature = "untested-boards")] stringify!($new),)*
        ];

        /// The registered brands that this build leaves out, as (layouts folder, crate, factory), for the contract
        /// test.
        pub static LEFT_OUT: &[(&str, &str, &dyn ProviderFactory)] = &[
            $(#[cfg(not(feature = "untested-boards"))] ($new_folder, stringify!($new), $new::factory()),)*
        ];
    };
}

// layout folder => provider crate. Below `untested:` are the brands of which no board has been tried on real hardware:
// only a build with the feature `untested-boards` has them, which no release is. With the first board of one that was
// tried, move its line up.
brands! {
    "wooting" => provider_wooting,
    untested:
    "akko" => provider_akko,
}

/// The layout with this id, of the brand its folder names, or a generic grid; `None` when no build knows it.
pub fn layout(id: &str) -> Option<Layout> {
    if let Some((rows, cols)) = Layout::parse_generic_id(id) {
        return Some(Layout::generic_grid(rows, cols));
    }
    let (folder, _) = id.split_once('/')?;
    BRANDS.iter().find(|b| b.id == folder)?.layout(id)
}

/// The factory with this id ([`led_core::provider::ProviderFactory::id`]), as a listed board names its brand.
pub fn factory(id: &str) -> Option<&'static dyn ProviderFactory> {
    BRANDS.iter().map(|b| b.factory).find(|f| f.id() == id)
}

/// `brands` as the choice a sentence offers: "Wooting", "Wooting or Acme", "Wooting, Acme or Zed".
pub fn any_of<'a>(brands: impl IntoIterator<Item = &'a Brand>) -> String {
    let mut names: Vec<_> = brands.into_iter().map(|b| b.factory.name()).collect();
    match names.pop() {
        Some(last) if names.is_empty() => last.to_owned(),
        Some(last) => format!("{} or {last}", names.join(", ")),
        None => String::new(),
    }
}

/// A model name without its maker, as a person says it: "60HE+" for "Wooting 60HE+".
pub fn short_model(model: &str) -> &str {
    BRANDS
        .iter()
        .find_map(|b| model.strip_prefix(b.factory.name())?.strip_prefix(' '))
        .unwrap_or(model)
}

// What every brand has to keep is in `tests/contract.rs`.
#[cfg(test)]
mod tests {
    use super::*;
    use led_core::preset_index::REFERENCE_LAYOUT;

    #[test]
    fn the_reference_and_generic_ids_load_and_others_do_not() {
        assert!(layout(REFERENCE_LAYOUT).is_some_and(|l| !l.keys.is_empty()));
        assert_eq!(layout("generic-2x3").map(|l| l.keys.len()), Some(6));
        assert!(layout("nobody/never").is_none());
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
