//! What the install flow runs on: where catalogs come from, how bytes download, and which folder holds the SDKs.
//! The real thing is [`Backend::native`]; tests build their own with a fake transport and a temp folder.

use std::{
    io::{self, Read},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use catalog::{
    Catalog, CatalogError, FetchError, Http, Installs, Response, Transport, load, refresh,
};

/// Set by the dialog's Cancel; the download stops at its next chunk.
pub type Cancel = Arc<AtomicBool>;

pub trait Catalogs: Send + Sync {
    /// The catalog in force without the network: the verified cache, else the copy embedded in the exe.
    fn current(&self) -> Catalog;
    /// A fresh signed catalog from the network, stored in the cache when it verifies.
    fn refresh(&self) -> Result<Catalog, CatalogError>;
}

/// The signed catalog of the project, fetched with `transport` into `dir`.
pub struct Signed {
    pub transport: Arc<dyn Transport + Send + Sync>,
    pub dir: PathBuf,
}

impl Catalogs for Signed {
    fn current(&self) -> Catalog {
        load(&self.dir)
    }

    fn refresh(&self) -> Result<Catalog, CatalogError> {
        refresh(self.transport.as_ref(), &self.dir)
    }
}

pub struct Backend {
    pub installs: Installs,
    pub catalogs: Arc<dyn Catalogs>,
    pub transport: Arc<dyn Transport + Send + Sync>,
    /// Where the "last checked" stamp of the daily update check lives (next to the catalog cache).
    pub stamp_dir: PathBuf,
}

impl Backend {
    /// The user's folders (`LED_SETTER_SDK_DIR` moves them) and the real HTTP client. `None` when the OS tells no
    /// home folder.
    pub fn native() -> Option<Self> {
        let paths = platform::paths::Paths::discover()?;
        let transport: Arc<dyn Transport + Send + Sync> = Arc::new(Http::new());
        Some(Self {
            installs: Installs::new(paths.providers_dir()),
            catalogs: Arc::new(Signed {
                transport: transport.clone(),
                dir: paths.catalog_dir(),
            }),
            transport,
            stamp_dir: paths.catalog_dir(),
        })
    }
}

/// A transport whose bodies end with an error once `cancel` is set.
pub(crate) struct Cancellable<'a> {
    pub inner: &'a dyn Transport,
    pub cancel: Cancel,
}

impl Transport for Cancellable<'_> {
    fn get(&self, url: &str) -> Result<Response, FetchError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(FetchError::Network("cancelled".into()));
        }
        let response = self.inner.get(url)?;
        Ok(Response {
            content_length: response.content_length,
            body: Box::new(Stoppable {
                body: response.body,
                cancel: self.cancel.clone(),
            }),
        })
    }
}

struct Stoppable {
    body: Box<dyn Read + Send>,
    cancel: Cancel,
}

impl Read for Stoppable {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other("cancelled"));
        }
        self.body.read(buf)
    }
}
