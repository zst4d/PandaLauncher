//! Shared test helpers. Only compiled for tests.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use uuid::Uuid;

use crate::download::{Fetched, FileFetcher};
use crate::error::Error;

/// A unique directory under the system temp dir, removed on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pandalauncher-{tag}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// An in-memory [`FileFetcher`]. No test reaches the network.
pub struct FakeFetcher {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    etags: Mutex<BTreeMap<String, String>>,
    calls: Mutex<Vec<String>>,
}

impl FakeFetcher {
    pub fn new() -> Self {
        Self {
            files: Mutex::new(BTreeMap::new()),
            etags: Mutex::new(BTreeMap::new()),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Add a body for one url.
    pub fn insert(&self, url: &str, body: &[u8]) {
        if let Ok(mut files) = self.files.lock() {
            files.insert(url.to_string(), body.to_vec());
        }
    }

    /// Add an ETag. A conditional request with this ETag gets `304`.
    pub fn insert_etag(&self, url: &str, etag: &str) {
        if let Ok(mut etags) = self.etags.lock() {
            etags.insert(url.to_string(), etag.to_string());
        }
    }

    pub fn remove(&self, url: &str) {
        if let Ok(mut files) = self.files.lock() {
            files.remove(url);
        }
    }

    pub fn request_count(&self) -> usize {
        self.calls.lock().map(|calls| calls.len()).unwrap_or(0)
    }
}

impl Default for FakeFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl FileFetcher for FakeFetcher {
    fn fetch(&self, url: &str, etag: Option<&str>) -> Result<Fetched, Error> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(url.to_string());
        }

        let known_etag = self
            .etags
            .lock()
            .ok()
            .and_then(|etags| etags.get(url).cloned());

        if let (Some(sent), Some(known)) = (etag, known_etag) {
            if sent == known {
                return Ok(Fetched {
                    body: None,
                    etag: Some(known),
                });
            }
        }

        let files = self
            .files
            .lock()
            .map_err(|_| Error::message("fake lock poisoned"))?;
        let Some(body) = files.get(url) else {
            return Err(Error::Network {
                url: url.to_string(),
                detail: "no such fixture".to_string(),
            });
        };

        Ok(Fetched {
            body: Some(body.clone()),
            etag: self
                .etags
                .lock()
                .ok()
                .and_then(|etags| etags.get(url).cloned()),
        })
    }
}
