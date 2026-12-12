//! One error type for the whole data layer.
//!
//! Messages are plain sentences: they are shown to the user as they are.

use std::path::Path;

/// Everything that can go wrong in `launcher-core`.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not use {}: {source}", .path.display())]
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },

    #[error("could not read JSON in {}: {source}", .path.display())]
    Json {
        path: std::path::PathBuf,
        source: serde_json::Error,
    },

    #[error("instance not found: {0}")]
    NotFound(String),

    #[error("an instance with id {0} already exists")]
    DuplicateId(String),

    #[error("invalid name: {0}")]
    InvalidName(String),

    #[error("invalid id: {0}")]
    InvalidId(String),

    #[error("invalid Minecraft version: {0}")]
    InvalidVersion(String),

    #[error("{0} is not set")]
    MissingEnv(&'static str),

    #[error("settings schema version {0} is newer than this launcher supports")]
    UnsupportedSchema(u32),

    #[error("could not reach {url}: {detail}")]
    Network { url: String, detail: String },

    #[error("the server returned status {status} for {url}")]
    Http { url: String, status: u16 },

    #[error("{path} is {actual} bytes, the expected size is {expected}")]
    SizeMismatch {
        path: std::path::PathBuf,
        expected: u64,
        actual: u64,
    },

    #[error("{path} has the wrong sha1: expected {expected}, got {actual}")]
    HashMismatch {
        path: std::path::PathBuf,
        expected: String,
        actual: String,
    },

    #[error("version metadata is not valid: {0}")]
    BadMetadata(String),

    #[error("no download for {0}")]
    MissingDownload(String),

    #[error("{0}")]
    Message(String),
}

impl Error {
    /// Wrap an IO error with the path it happened on.
    pub fn io(path: impl AsRef<Path>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.as_ref().to_path_buf(),
            source,
        }
    }

    /// Wrap a JSON error with the path it happened on.
    pub fn json(path: impl AsRef<Path>, source: serde_json::Error) -> Self {
        Self::Json {
            path: path.as_ref().to_path_buf(),
            source,
        }
    }

    /// A plain message with no path or source.
    pub fn message(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}
