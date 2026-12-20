//! Error types of the catalog crate. Each message is shown to the user as it is, so it says what went wrong and
//! with which value.

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("catalog is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Newer than this build understands: it is skipped, never used or overwritten.
    #[error("catalog has schema {0}, this build reads {supported}", supported = crate::SCHEMA)]
    UnknownSchema(u32),
    #[error("catalog: {0}")]
    Invalid(String),
    #[error("catalog signature is not valid: {0}")]
    BadSignature(String),
    /// Rollback protection: a catalog never goes back to a lower serial.
    #[error("catalog serial {got} is lower than the known serial {known}")]
    SerialTooLow { got: u64, known: u64 },
    /// A signed catalog may change only with a higher serial: the same serial with other content is a replay or a
    /// signing mistake.
    #[error("catalog serial {0} is already known with other content")]
    SameSerialOtherContent(u64),
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("cannot store the catalog cache: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// Refused before any request was made.
    #[error("{0} is not an https:// URL")]
    NotHttps(String),
    #[error("network error: {0}")]
    Network(String),
    /// The server answered 404: the file is not there (a state of its own for a list that may not exist yet).
    #[error("not found")]
    NotFound,
    #[error("download is over the {limit} byte limit")]
    TooLarge { limit: u64 },
    #[error("download failed: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    /// `installed.json` was written by a newer build: this one reads it as empty and never overwrites it.
    #[error("installed.json has schema {0}, this build reads {supported}", supported = crate::INSTALLED_SCHEMA)]
    UnknownSchema(u32),
    #[error("installed.json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("installed.json: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("catalog entry {0} is not valid: {1}")]
    BadEntry(String, String),
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("the downloaded archive has SHA-256 {got}, expected {expected}")]
    ArchiveHash { got: String, expected: String },
    #[error("the archive is not safe to unpack: {0}")]
    UnsafeArchive(String),
    #[error("the archive has no file {0}")]
    MissingEntry(String),
    #[error("{entry} has SHA-256 {got}, expected {expected}")]
    EntryHash {
        entry: String,
        got: String,
        expected: String,
    },
    #[error("cannot read the archive: {0}")]
    Zip(String),
    #[error(transparent)]
    State(#[from] StateError),
    #[error("{0} is not installed")]
    NotInstalled(String),
    #[error("file error: {0}")]
    Io(#[from] io::Error),
}
