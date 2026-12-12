//! The Mojang version manifest and its on-disk cache.
//!
//! The manifest lists every game version with a url to its version json. It
//! is cached next to the versions folder, with an ETag and a fetch time, so a
//! start without network still works.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::download::{Fetched, FileFetcher};
use crate::error::Error;
use crate::json::{now_unix, write_atomic};

/// The official version manifest.
pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// Base for relative urls in a version json, when its own url cannot resolve
/// them.
pub const VERSION_BASE_URL: &str = "https://piston-meta.mojang.com/mc/game";

/// Base for asset objects.
pub const RESOURCES_URL: &str = "https://resources.download.minecraft.net";

/// File name of the cached manifest.
pub const MANIFEST_FILE: &str = "version_manifest_v2.json";

/// File name of the cache metadata.
pub const MANIFEST_META_FILE: &str = "version_manifest_v2.meta.json";

/// The newest release and snapshot ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LatestVersions {
    pub release: String,
    pub snapshot: String,
}

/// One version listed by the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "releaseTime")]
    pub release_time: String,
    pub url: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default, rename = "complianceLevel")]
    pub compliance_level: Option<u32>,
}

impl VersionEntry {
    /// True when this is a stable release.
    pub fn is_release(&self) -> bool {
        self.kind == "release"
    }
}

/// The parsed version manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionManifest {
    pub latest: LatestVersions,
    pub versions: Vec<VersionEntry>,
}

impl VersionManifest {
    /// Parse a manifest body and check that it looks whole.
    pub fn parse(bytes: &[u8], source: &str) -> Result<Self, Error> {
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|error| Error::BadMetadata(format!("{source}: {error}")))?;
        if manifest.latest.release.is_empty() {
            return Err(Error::BadMetadata(format!(
                "{source}: the latest release is missing"
            )));
        }
        if manifest.versions.is_empty() {
            return Err(Error::BadMetadata(format!(
                "{source}: the version list is empty"
            )));
        }
        Ok(manifest)
    }

    /// The entry for one id.
    pub fn entry(&self, id: &str) -> Option<&VersionEntry> {
        self.versions.iter().find(|entry| entry.id == id)
    }

    /// The newest release id.
    pub fn latest_release(&self) -> &str {
        &self.latest.release
    }
}

/// The cache metadata written next to the manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ManifestMeta {
    #[serde(default)]
    fetched_at: u64,
    #[serde(default)]
    etag: Option<String>,
}

/// The manifest and its cache under the versions folder.
#[derive(Debug, Clone)]
pub struct ManifestCache {
    dir: PathBuf,
    ttl: Duration,
}

impl ManifestCache {
    /// A cache under `dir`, refreshed after one hour by default.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            ttl: Duration::from_secs(3600),
        }
    }

    pub fn with_ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.dir.join(MANIFEST_FILE)
    }

    fn meta_path(&self) -> PathBuf {
        self.dir.join(MANIFEST_META_FILE)
    }

    /// The cached manifest, when one was saved before.
    pub fn cached(&self) -> Result<Option<VersionManifest>, Error> {
        let path = self.manifest_path();
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = crate::json::read_bytes(&path)?;
        VersionManifest::parse(&bytes, &path.display().to_string()).map(Some)
    }

    fn meta(&self) -> ManifestMeta {
        let path = self.meta_path();
        let Ok(bytes) = crate::json::read_bytes(&path) else {
            return ManifestMeta::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    /// True when the cache file is younger than the TTL.
    fn is_fresh(&self, meta: &ManifestMeta) -> bool {
        let now = now_unix();
        let ttl = self.ttl.as_secs();
        meta.fetched_at > 0 && now.saturating_sub(meta.fetched_at) < ttl
    }

    fn save_meta(&self, meta: &ManifestMeta) -> Result<(), Error> {
        write_atomic(&self.meta_path(), meta)
    }

    /// Load the manifest, from disk when possible and from the network when
    /// the cache is missing or stale.
    ///
    /// When the network fails and a cache exists, the cache is used.
    pub fn load(&self, fetcher: &dyn FileFetcher) -> Result<VersionManifest, Error> {
        let cached = self.cached().ok().flatten();
        let meta = self.meta();

        if let Some(cached) = &cached {
            if self.is_fresh(&meta) {
                return Ok(cached.clone());
            }
        }

        match fetcher.fetch(MANIFEST_URL, meta.etag.as_deref()) {
            Ok(Fetched { body: None, etag }) => {
                let Some(cached) = cached else {
                    return Err(Error::BadMetadata(
                        "the server said the manifest is unchanged, but no copy is saved"
                            .to_string(),
                    ));
                };
                let meta = ManifestMeta {
                    fetched_at: now_unix(),
                    etag: etag.or(meta.etag),
                };
                self.save_meta(&meta)?;
                Ok(cached)
            }
            Ok(Fetched {
                body: Some(body),
                etag,
            }) => {
                let manifest = VersionManifest::parse(&body, MANIFEST_URL)?;
                write_atomic(&self.manifest_path(), &manifest)?;
                self.save_meta(&ManifestMeta {
                    fetched_at: now_unix(),
                    etag: etag.or(meta.etag),
                })?;
                Ok(manifest)
            }
            Err(error) => cached.ok_or(error),
        }
    }
}

/// Resolve a possibly relative url against a base url.
pub fn resolve_url(base: &str, value: &str) -> String {
    if value.starts_with("http://") || value.starts_with("https://") {
        return value.to_string();
    }
    let base = base.trim_end_matches('/');
    format!("{base}/{}", value.trim_start_matches('/'))
}

/// Resolve a url in a version json: against the version json's own folder
/// first, then against [`VERSION_BASE_URL`].
pub fn resolve_version_url(version_url: &str, value: &str) -> String {
    if value.starts_with("http://") || value.starts_with("https://") {
        return value.to_string();
    }
    let folder = version_url.rsplit_once('/').map(|(folder, _)| folder);
    match folder {
        Some(folder) if folder.starts_with("http") => {
            resolve_url(folder, value.trim_start_matches('/'))
        }
        _ => resolve_url(VERSION_BASE_URL, value),
    }
}

/// Seconds since the Unix epoch.
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_support::{FakeFetcher, TempDir};

    pub(crate) const FIXTURE: &str = r#"{
        "latest": { "release": "1.21.4", "snapshot": "1.22-rc1" },
        "versions": [
            { "id": "1.21.4", "type": "release", "releaseTime": "2025-12-03T10:00:00+00:00",
              "url": "https://example.test/versions/1.21.4.json", "sha1": "1111111111111111111111111111111111111111", "complianceLevel": 1 },
            { "id": "1.22-rc1", "type": "snapshot", "releaseTime": "2026-01-01T10:00:00+00:00",
              "url": "https://example.test/versions/1.22-rc1.json" }
        ]
    }"#;

    fn cache(dir: &TempDir) -> ManifestCache {
        ManifestCache::new(dir.path().join("versions"))
    }

    #[test]
    fn a_manifest_parses_and_finds_entries() {
        let manifest = VersionManifest::parse(FIXTURE.as_bytes(), "fixture").unwrap();
        assert_eq!(manifest.latest_release(), "1.21.4");
        assert_eq!(manifest.latest.snapshot, "1.22-rc1");
        assert_eq!(manifest.versions.len(), 2);
        assert_eq!(manifest.entry("1.21.4").unwrap().kind, "release");
        assert!(manifest.entry("1.21.4").unwrap().is_release());
        assert!(manifest.entry("nope").is_none());
    }

    #[test]
    fn an_empty_manifest_is_rejected() {
        assert!(VersionManifest::parse(
            br#"{"latest":{"release":"","snapshot":""},"versions":[]}"#,
            "empty"
        )
        .is_err());
        assert!(VersionManifest::parse(b"not json", "bad").is_err());
    }

    #[test]
    fn the_manifest_is_cached_and_not_refetched() {
        let dir = TempDir::new("manifest");
        let fetcher = FakeFetcher::new();
        fetcher.insert(MANIFEST_URL, FIXTURE.as_bytes());
        fetcher.insert_etag(MANIFEST_URL, "\"v1\"");

        let cache = cache(&dir);
        let first = cache.load(&fetcher).unwrap();
        assert_eq!(first.latest_release(), "1.21.4");
        assert_eq!(fetcher.request_count(), 1);
        assert!(cache.manifest_path().is_file());

        let second = cache.load(&fetcher).unwrap();
        assert_eq!(second, first);
        assert_eq!(fetcher.request_count(), 1, "fresh cache must not refetch");
    }

    #[test]
    fn a_stale_cache_uses_the_etag_and_304_keeps_the_copy() {
        let dir = TempDir::new("manifest-etag");
        let fetcher = FakeFetcher::new();
        fetcher.insert(MANIFEST_URL, FIXTURE.as_bytes());
        fetcher.insert_etag(MANIFEST_URL, "\"v1\"");

        let cache = cache(&dir).with_ttl(Duration::from_secs(0));
        let first = cache.load(&fetcher).unwrap();
        assert_eq!(fetcher.request_count(), 1);

        let second = cache.load(&fetcher).unwrap();
        assert_eq!(second, first);
        assert_eq!(
            fetcher.request_count(),
            2,
            "stale cache must check the server"
        );
    }

    #[test]
    fn a_network_failure_falls_back_to_the_cache() {
        let dir = TempDir::new("manifest-offline");
        let fetcher = FakeFetcher::new();
        fetcher.insert(MANIFEST_URL, FIXTURE.as_bytes());

        let cache = cache(&dir).with_ttl(Duration::from_secs(0));
        let first = cache.load(&fetcher).unwrap();
        fetcher.remove(MANIFEST_URL);

        let offline = cache.load(&fetcher).unwrap();
        assert_eq!(offline, first);
    }

    #[test]
    fn a_network_failure_without_cache_is_an_error() {
        let dir = TempDir::new("manifest-nocache");
        let fetcher = FakeFetcher::new();
        let error = cache(&dir).load(&fetcher).unwrap_err();
        assert!(matches!(error, Error::Network { .. }), "{error}");
    }

    #[test]
    fn relative_urls_use_the_version_folder_then_the_base() {
        assert_eq!(
            resolve_version_url("https://example.test/versions/1.21.4.json", "client.jar"),
            "https://example.test/versions/client.jar"
        );
        assert_eq!(
            resolve_url(RESOURCES_URL, "/ab/abcdef"),
            "https://resources.download.minecraft.net/ab/abcdef"
        );
        assert_eq!(
            resolve_url("https://example.test/", "x.json"),
            "https://example.test/x.json"
        );
        assert_eq!(
            resolve_version_url(
                "https://example.test/versions/1.21.4.json",
                "https://cdn.test/a.jar"
            ),
            "https://cdn.test/a.jar"
        );
    }
}
