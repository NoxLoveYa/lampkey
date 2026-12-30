//! A keyboard brand as the rest of the program sees it. `crates/brands` registers them.

use crate::{
    layout::Layout,
    provider::{LayoutChoice, ProviderFactory},
};

/// The layout files of one brand.
pub trait Layouts: Sync {
    /// The layout of the file with this id.
    fn get(&self, id: &str) -> Option<Layout>;
    /// Calls `visit` with the layout of every file.
    fn each(&self, visit: &mut dyn FnMut(&Layout));
}

/// A finding of `cargo xtask layouts` that somebody has looked at and that is right as it is: it stays on the list,
/// with its reason. A brand's factory tells its own ([`ProviderFactory::known_oddities`]).
pub struct KnownOddity {
    /// The layout ids it is about start with this.
    pub layouts: &'static str,
    /// The name of the check that finds it, as `xtask/src/layouts_task` gives it: `sibling`, `light`.
    pub check: &'static str,
    /// One of the keys the finding names; empty for any.
    pub key: &'static str,
    pub reason: &'static str,
}

pub struct Brand {
    /// The folder of its layout files, the first part of their ids: `wooting`.
    pub id: &'static str,
    pub factory: &'static dyn ProviderFactory,
    pub layouts: &'static dyn Layouts,
}

impl Brand {
    /// The layout with this id: one of the brand's files, or the grid a `generic-RxC` id names.
    pub fn layout(&self, id: &str) -> Option<Layout> {
        match Layout::parse_generic_id(id) {
            Some((rows, cols)) => Some(Layout::generic_grid(rows, cols)),
            None => self.layouts.get(id),
        }
    }

    /// What a board can be set to whose provider detected the layout `detected`, for the manual list and the layout
    /// check: the files of the same model, in the order of their variants. A grid is offered alone, and nothing when
    /// there is no layout `detected`.
    pub fn layout_choices(&self, detected: &str) -> Vec<LayoutChoice> {
        let Some(found) = self.layout(detected) else {
            return Vec::new();
        };
        let choice = |layout: &Layout, name: String| LayoutChoice {
            id: layout.id.clone(),
            name,
            variant: layout.variant,
            verified: layout.verified,
        };
        if Layout::parse_generic_id(detected).is_some() {
            return vec![choice(&found, found.name.clone())];
        }
        let mut choices = Vec::new();
        self.layouts.each(&mut |layout| {
            if layout.model == found.model {
                let name = format!("{} {}", layout.model, layout.variant.label());
                choices.push(choice(layout, name));
            }
        });
        choices.sort_by_key(|c| c.variant);
        choices
    }
}
