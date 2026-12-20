//! What the GUI knows about SDKs: the catalog in force and which versions are installed. Plain data.

use std::collections::BTreeMap;

use catalog::{Catalog, ProviderEntry, version_key};
use led_core::device::SdkOffer;

use super::backend::Backend;

#[derive(Debug, Clone)]
pub struct Library {
    pub catalog: Catalog,
    /// Provider id to the installed version, from `installed.json`.
    pub installed: BTreeMap<String, String>,
}

/// An installed SDK the catalog has a newer build of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub provider: String,
    pub name: String,
    pub from: String,
    pub to: String,
}

fn installed_of(backend: &Backend) -> BTreeMap<String, String> {
    match backend.installs.read() {
        Ok(file) => file
            .providers
            .into_iter()
            .map(|p| (p.id, p.version))
            .collect(),
        Err(e) => {
            log::warn!("cannot read the installed SDKs: {e}");
            BTreeMap::new()
        }
    }
}

impl Library {
    pub fn read(backend: &Backend) -> Self {
        Self {
            catalog: backend.catalogs.current(),
            installed: installed_of(backend),
        }
    }

    /// The installed versions again, after a job or a daemon event.
    pub fn reread(&mut self, backend: &Backend) {
        self.installed = installed_of(backend);
    }

    /// Providers with a build for this computer: the ones the SDK section lists.
    pub fn listed(&self) -> impl Iterator<Item = (&ProviderEntry, SdkOffer)> {
        self.catalog
            .providers
            .iter()
            .filter_map(|p| Some((p, catalog::offer(&self.catalog, &p.id)?)))
    }

    pub fn offer(&self, provider: &str) -> Option<SdkOffer> {
        catalog::offer(&self.catalog, provider)
    }

    pub fn update_for(&self, provider: &str) -> Option<Update> {
        let have = self.installed.get(provider)?;
        let offer = self.offer(provider)?;
        (version_key(&offer.version) > version_key(have)).then(|| Update {
            provider: provider.to_owned(),
            name: offer.name,
            from: have.clone(),
            to: offer.version,
        })
    }

    pub fn updates(&self) -> Vec<Update> {
        self.listed()
            .filter_map(|(p, _)| self.update_for(&p.id))
            .collect()
    }
}
