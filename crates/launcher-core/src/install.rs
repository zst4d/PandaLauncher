//! The per-version client store: metadata, client jar, libraries and assets.
//!
//! Everything a run needs is kept under `versions/<id>/` and in the shared
//! `libraries/` and `assets/` folders, so a second run does no network work.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::assets::{index_path, plan_assets};
use crate::download::{
    download_files, sha1_file, DownloadProgress, DownloadStats, FileFetcher, FileTask,
    DEFAULT_WORKERS,
};
use crate::error::Error;
use crate::json::{read_bytes, write_bytes_atomic};
use crate::library::{resolve_libraries, NativeJar, PlannedFile};
use crate::manifest::resolve_version_url;
use crate::paths::GamePaths;
use crate::rules::Environment;
use crate::version::{parse_asset_index, AssetIndexFile, VersionJson};

/// Files copied into `versions/<id>/` next to the metadata.
pub const ASSET_INDEX_COPY: &str = "assets_index.json";

/// The folder inside `versions/<id>/` that holds unpacked natives.
pub const NATIVES_DIR: &str = "natives";

/// Which part of a version is being prepared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Metadata,
    Client,
    Libraries,
    Assets,
    Natives,
    Done,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Metadata => "Reading version metadata",
            Stage::Client => "Downloading the client jar",
            Stage::Libraries => "Downloading libraries",
            Stage::Assets => "Downloading assets",
            Stage::Natives => "Unpacking native files",
            Stage::Done => "Ready",
        }
    }
}

/// One step of the progress a caller can show.
#[derive(Debug, Clone, PartialEq)]
pub struct StageProgress {
    pub stage: Stage,
    pub detail: String,
    pub done: usize,
    pub total: usize,
    pub fraction: f32,
}

impl StageProgress {
    fn stage(stage: Stage, detail: impl Into<String>) -> Self {
        Self {
            stage,
            detail: detail.into(),
            done: 0,
            total: 0,
            fraction: 0.0,
        }
    }
}

/// What is already on disk for one version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionStatus {
    pub id: String,
    pub metadata: bool,
    pub client: bool,
    pub libraries: bool,
    pub assets: bool,
}

impl VersionStatus {
    /// True when the game files are complete.
    pub fn complete(&self) -> bool {
        self.metadata && self.client && self.libraries && self.assets
    }

    /// The names of the parts that are missing.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if !self.metadata {
            missing.push("metadata");
        }
        if !self.client {
            missing.push("client jar");
        }
        if !self.libraries {
            missing.push("libraries");
        }
        if !self.assets {
            missing.push("assets");
        }
        missing
    }

    /// One line for the UI.
    pub fn summary(&self) -> String {
        if self.complete() {
            format!("All files for {} are on disk.", self.id)
        } else {
            format!("Missing: {}.", self.missing().join(", "))
        }
    }

    /// How many of the four parts are present.
    pub fn present(&self) -> usize {
        [self.metadata, self.client, self.libraries, self.assets]
            .iter()
            .filter(|present| **present)
            .count()
    }
}

/// The result of a successful [`VersionStore::prepare`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedVersion {
    pub version: VersionJson,
    pub client: PathBuf,
    pub classpath: Vec<PathBuf>,
    pub natives: Vec<NativeJar>,
    pub natives_dir: PathBuf,
    pub asset_index: Option<PathBuf>,
    pub stats: DownloadStats,
}

/// The versions folder and the shared libraries and assets folders.
#[derive(Debug, Clone)]
pub struct VersionStore {
    paths: GamePaths,
}

impl VersionStore {
    pub fn new(paths: GamePaths) -> Self {
        Self { paths }
    }

    pub fn paths(&self) -> &GamePaths {
        &self.paths
    }

    pub fn dir(&self, id: &str) -> PathBuf {
        self.paths.versions().join(id)
    }

    pub fn json_path(&self, id: &str) -> PathBuf {
        self.dir(id).join(format!("{id}.json"))
    }

    pub fn client_path(&self, id: &str) -> PathBuf {
        self.dir(id).join(format!("{id}.jar"))
    }

    pub fn natives_dir(&self, id: &str) -> PathBuf {
        self.dir(id).join(NATIVES_DIR)
    }

    /// The index path shared by every instance: `assets/indexes/<id>.json`.
    pub fn asset_index_path(&self, id: &str) -> PathBuf {
        index_path(&self.paths.assets(), id)
    }

    /// The index copy that lives with the version.
    pub fn asset_index_copy(&self, id: &str) -> PathBuf {
        self.dir(id).join(ASSET_INDEX_COPY)
    }

    /// The cached version json, when metadata was saved before.
    pub fn cached_json(&self, id: &str) -> Result<Option<VersionJson>, Error> {
        let path = self.json_path(id);
        if !path.is_file() {
            return Ok(None);
        }
        VersionJson::read(&path).map(Some)
    }

    /// The cached asset index, when it was saved before.
    pub fn cached_asset_index(&self, id: &str) -> Result<Option<AssetIndexFile>, Error> {
        let path = self.asset_index_path(id);
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = read_bytes(&path)?;
        parse_asset_index(&bytes, &path.display().to_string()).map(Some)
    }

    /// Check what is present for one version. This reads only local files.
    pub fn status(&self, id: &str) -> Result<VersionStatus, Error> {
        let mut status = VersionStatus {
            id: id.to_string(),
            ..VersionStatus::default()
        };
        let Some(version) = self.cached_json(id)? else {
            return Ok(status);
        };
        status.metadata = true;

        if let Ok(client) = version.client() {
            status.client = file_matches(&self.client_path(id), client.size, Some(&client.sha1));
        }

        let env = Environment::default();
        let plan = resolve_libraries(&version.libraries, &env, &self.paths.libraries())?;
        status.libraries = plan
            .files
            .iter()
            .all(|file| file_matches(&file.path, file.size, None));

        if let Some(index_ref) = version.asset_index() {
            let index_file = self.asset_index_path(&index_ref.id);
            status.assets = file_matches(&index_file, index_ref.size, Some(&index_ref.sha1));
            if status.assets {
                if let Ok(Some(index)) = self.cached_asset_index(&index_ref.id) {
                    let plan = plan_assets(&index, &index_ref.id, &self.paths.assets());
                    status.assets = plan
                        .objects
                        .iter()
                        .all(|object| file_matches(&object.path, object.size, None));
                }
            }
        } else {
            status.assets = true;
        }

        Ok(status)
    }

    /// Fetch and place every file of one version.
    ///
    /// `version_url` is only needed when the version json is not cached yet.
    pub fn prepare(
        &self,
        fetcher: &dyn FileFetcher,
        id: &str,
        version_url: Option<&str>,
        env: &Environment,
        progress: &(dyn Fn(StageProgress) + Send + Sync),
    ) -> Result<PreparedVersion, Error> {
        self.ensure_dirs()?;

        progress(StageProgress::stage(
            Stage::Metadata,
            format!("Reading {id}"),
        ));
        let version = match self.cached_json(id)? {
            Some(version) => version,
            None => {
                let url = version_url.ok_or_else(|| {
                    Error::BadMetadata(format!(
                        "no url for version {id}; the version manifest is needed"
                    ))
                })?;
                let fetched = fetcher.fetch(url, None)?;
                let body = fetched
                    .body
                    .ok_or_else(|| Error::BadMetadata(format!("{url} returned no data")))?;
                let version = VersionJson::parse(&body, url)?;
                write_bytes_atomic(&self.json_path(id), &body)?;
                version
            }
        };

        let mut stats = DownloadStats::default();

        // Client jar.
        progress(StageProgress::stage(
            Stage::Client,
            version.client()?.url.clone(),
        ));
        let client = version.client()?;
        let client_task = FileTask::new(
            resolve_version_url(version_url.unwrap_or_default(), &client.url),
            self.client_path(id),
            client.sha1.clone(),
            client.size,
        );
        stats += download_files(fetcher, &[client_task], 1, &|state| {
            progress(file_progress(Stage::Client, state))
        })?;

        // Libraries.
        let plan = resolve_libraries(&version.libraries, env, &self.paths.libraries())?;
        let library_tasks: Vec<FileTask> = plan.files.iter().map(PlannedFile::task).collect();
        progress(StageProgress::stage(
            Stage::Libraries,
            format!("{} files", library_tasks.len()),
        ));
        stats += download_files(fetcher, &library_tasks, DEFAULT_WORKERS, &|state| {
            progress(file_progress(Stage::Libraries, state))
        })?;

        // Asset index and objects.
        let mut asset_index = None;
        if let Some(index_ref) = version.asset_index() {
            let path = self.asset_index_path(&index_ref.id);
            if !file_matches(&path, index_ref.size, Some(&index_ref.sha1)) {
                let url = resolve_version_url(version_url.unwrap_or_default(), &index_ref.url);
                let fetched = fetcher.fetch(&url, None)?;
                let body = fetched
                    .body
                    .ok_or_else(|| Error::BadMetadata(format!("{url} returned no data")))?;
                verify_bytes(&path, &body, index_ref.size, &index_ref.sha1)?;
                write_bytes_atomic(&path, &body)?;
            }
            let bytes = read_bytes(&path)?;
            write_bytes_atomic(&self.asset_index_copy(id), &bytes)?;
            let index = parse_asset_index(&bytes, &path.display().to_string())?;
            let asset_plan = plan_assets(&index, &index_ref.id, &self.paths.assets());

            let tasks: Vec<FileTask> = asset_plan
                .objects
                .iter()
                .map(|object| FileTask::new(&object.url, &object.path, &object.sha1, object.size))
                .collect();
            progress(StageProgress::stage(
                Stage::Assets,
                format!("{} objects", tasks.len()),
            ));
            stats += download_files(fetcher, &tasks, DEFAULT_WORKERS, &|state| {
                progress(file_progress(Stage::Assets, state))
            })?;
            asset_index = Some(path);
        }

        // Natives.
        progress(StageProgress::stage(
            Stage::Natives,
            format!("{} jars", plan.natives.len()),
        ));
        let natives_dir = self.natives_dir(id);
        extract_natives(&plan.natives, &natives_dir)?;

        progress(StageProgress::stage(Stage::Done, format!("{id} is ready")));

        Ok(PreparedVersion {
            version,
            client: self.client_path(id),
            classpath: plan.classpath,
            natives: plan.natives,
            natives_dir,
            asset_index,
            stats,
        })
    }

    fn ensure_dirs(&self) -> Result<(), Error> {
        for dir in [
            self.paths.versions(),
            self.paths.libraries(),
            self.paths.assets().join("indexes"),
            self.paths.assets().join("objects"),
        ] {
            std::fs::create_dir_all(&dir).map_err(|error| Error::io(&dir, error))?;
        }
        Ok(())
    }
}

fn file_progress(stage: Stage, state: &DownloadProgress) -> StageProgress {
    StageProgress {
        stage,
        detail: if state.current.is_empty() {
            format!("{} of {} files", state.done_files, state.total_files)
        } else {
            state.current.clone()
        },
        done: state.done_files,
        total: state.total_files,
        fraction: state.fraction(),
    }
}

fn file_matches(path: &Path, size: u64, sha1: Option<&str>) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() != size {
        return false;
    }
    match sha1 {
        Some(expected) => sha1_file(path)
            .map(|actual| actual == expected.to_lowercase())
            .unwrap_or(false),
        None => true,
    }
}

fn verify_bytes(path: &Path, body: &[u8], size: u64, sha1: &str) -> Result<(), Error> {
    if body.len() as u64 != size {
        return Err(Error::SizeMismatch {
            path: path.to_path_buf(),
            expected: size,
            actual: body.len() as u64,
        });
    }
    let actual = crate::download::sha1_hex(body);
    if actual != sha1.to_lowercase() {
        return Err(Error::HashMismatch {
            path: path.to_path_buf(),
            expected: sha1.to_string(),
            actual,
        });
    }
    Ok(())
}

/// Unpack native jars into `dir`, skipping their excludes and metadata.
pub fn extract_natives(jars: &[NativeJar], dir: &Path) -> Result<usize, Error> {
    if jars.is_empty() {
        return Ok(0);
    }
    std::fs::create_dir_all(dir).map_err(|error| Error::io(dir, error))?;
    let mut written = 0;

    for jar in jars {
        let file = std::fs::File::open(&jar.path).map_err(|error| Error::io(&jar.path, error))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|error| {
            Error::BadMetadata(format!("could not open {}: {error}", jar.path.display()))
        })?;

        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|error| {
                Error::BadMetadata(format!("could not read {}: {error}", jar.path.display()))
            })?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().to_string();
            if name.starts_with("META-INF/") || name.starts_with('/') || name.contains("..") {
                continue;
            }
            if jar
                .excludes
                .iter()
                .any(|prefix| !prefix.is_empty() && name.starts_with(prefix))
            {
                continue;
            }
            let target = dir.join(&name);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| Error::io(parent, error))?;
            }
            let mut out =
                std::fs::File::create(&target).map_err(|error| Error::io(&target, error))?;
            std::io::copy(&mut entry, &mut out).map_err(|error| Error::io(&target, error))?;
            out.flush().map_err(|error| Error::io(&target, error))?;
            written += 1;
        }
    }

    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::MANIFEST_URL;
    use crate::test_support::{FakeFetcher, TempDir};

    const ASSET_BODY: &[u8] = b"asset bytes!";

    fn fixture() -> (String, Vec<u8>, Vec<u8>, Vec<u8>) {
        let client = b"client jar bytes".to_vec();
        let lib = b"library jar bytes".to_vec();
        let index = format!(
            r#"{{"objects":{{"minecraft/sounds/a.ogg":{{"hash":"{}","size":{}}}}}}}"#,
            crate::download::sha1_hex(ASSET_BODY),
            ASSET_BODY.len()
        )
        .into_bytes();
        let client_sha1 = crate::download::sha1_hex(&client);
        let lib_sha1 = crate::download::sha1_hex(&lib);
        let index_sha1 = crate::download::sha1_hex(&index);
        let version = format!(
            r#"{{
                "id": "1.21.4",
                "type": "release",
                "mainClass": "net.minecraft.client.main.Main",
                "assets": "17",
                "assetIndex": {{ "id": "17", "sha1": "{index_sha1}", "size": {}, "url": "https://example.test/17.json" }},
                "downloads": {{ "client": {{ "sha1": "{client_sha1}", "size": {}, "url": "https://example.test/client.jar" }} }},
                "javaVersion": {{ "component": "java-runtime-delta", "majorVersion": 21 }},
                "libraries": [
                    {{ "name": "com.mojang:logging:1.2.1", "downloads": {{ "artifact": {{
                        "path": "com/mojang/logging/1.2.1/logging-1.2.1.jar",
                        "sha1": "{lib_sha1}", "size": {}, "url": "https://example.test/logging.jar" }} }} }}
                ],
                "arguments": {{ "game": ["--username", "${{auth_player_name}}"], "jvm": [] }}
            }}"#,
            index.len(),
            client.len(),
            lib.len()
        )
        .into_bytes();
        (String::from_utf8(version).unwrap(), client, lib, index)
    }

    fn asset_url() -> String {
        crate::assets::object_url(&crate::download::sha1_hex(ASSET_BODY))
    }

    fn game(dir: &TempDir) -> GamePaths {
        GamePaths::new(dir.path().join("game"))
    }

    #[test]
    fn prepare_downloads_everything_then_reuses_it() {
        let dir = TempDir::new("prepare");
        let (version_text, client, lib, index) = fixture();
        let fetcher = FakeFetcher::new();
        fetcher.insert("https://example.test/1.21.4.json", version_text.as_bytes());
        fetcher.insert("https://example.test/client.jar", &client);
        fetcher.insert("https://example.test/logging.jar", &lib);
        fetcher.insert("https://example.test/17.json", &index);
        fetcher.insert(&asset_url(), ASSET_BODY);

        let paths = game(&dir);
        let store = VersionStore::new(paths.clone());
        let env = Environment::for_platform("linux", "x86_64");

        let prepared = store
            .prepare(
                &fetcher,
                "1.21.4",
                Some("https://example.test/1.21.4.json"),
                &env,
                &|_| {},
            )
            .unwrap();

        assert_eq!(
            prepared.version.main_class.as_deref(),
            Some("net.minecraft.client.main.Main")
        );
        assert_eq!(prepared.client, store.client_path("1.21.4"));
        assert!(prepared.classpath[0].ends_with("logging-1.2.1.jar"));
        assert!(store.json_path("1.21.4").is_file());
        assert!(store.asset_index_path("17").is_file());
        assert!(store.asset_index_copy("1.21.4").is_file());
        assert_eq!(
            std::fs::read(
                paths
                    .assets()
                    .join("objects")
                    .join(crate::assets::hash_prefix(&crate::download::sha1_hex(
                        ASSET_BODY
                    )))
                    .join(crate::download::sha1_hex(ASSET_BODY))
            )
            .unwrap(),
            ASSET_BODY
        );

        let status = store.status("1.21.4").unwrap();
        assert!(status.complete(), "{status:?}");
        assert_eq!(status.present(), 4);

        // A second run does no network work.
        let before = fetcher.request_count();
        store
            .prepare(&fetcher, "1.21.4", None, &env, &|_| {})
            .unwrap();
        assert_eq!(fetcher.request_count(), before);
    }

    #[test]
    fn a_bad_client_hash_fails_and_leaves_no_file() {
        let dir = TempDir::new("prepare-bad");
        let (version_text, _client, lib, index) = fixture();
        let fetcher = FakeFetcher::new();
        fetcher.insert("https://example.test/1.21.4.json", version_text.as_bytes());
        fetcher.insert("https://example.test/client.jar", b"other bytes");
        fetcher.insert("https://example.test/logging.jar", &lib);
        fetcher.insert("https://example.test/17.json", &index);

        let store = VersionStore::new(game(&dir));
        let error = store
            .prepare(
                &fetcher,
                "1.21.4",
                Some("https://example.test/1.21.4.json"),
                &Environment::for_platform("linux", "x86_64"),
                &|_| {},
            )
            .unwrap_err();
        assert!(matches!(error, Error::SizeMismatch { .. }), "{error}");
        assert!(!store.client_path("1.21.4").exists());
    }

    #[test]
    fn status_without_metadata_is_empty() {
        let dir = TempDir::new("status-empty");
        let store = VersionStore::new(game(&dir));
        let status = store.status("1.21.4").unwrap();
        assert!(!status.metadata);
        assert!(!status.complete());
        assert_eq!(
            status.missing(),
            vec!["metadata", "client jar", "libraries", "assets"]
        );
    }

    #[test]
    fn progress_reports_each_stage() {
        let dir = TempDir::new("prepare-stages");
        let (version_text, client, lib, index) = fixture();
        let fetcher = FakeFetcher::new();
        fetcher.insert("https://example.test/1.21.4.json", version_text.as_bytes());
        fetcher.insert("https://example.test/client.jar", &client);
        fetcher.insert("https://example.test/logging.jar", &lib);
        fetcher.insert("https://example.test/17.json", &index);
        fetcher.insert(&asset_url(), ASSET_BODY);

        let store = VersionStore::new(game(&dir));
        let stages = std::sync::Mutex::new(Vec::new());
        store
            .prepare(
                &fetcher,
                "1.21.4",
                Some("https://example.test/1.21.4.json"),
                &Environment::for_platform("linux", "x86_64"),
                &|progress| {
                    if let Ok(mut stages) = stages.lock() {
                        stages.push(progress.stage);
                    }
                },
            )
            .unwrap();

        let stages = stages.into_inner().unwrap();
        for stage in [
            Stage::Metadata,
            Stage::Client,
            Stage::Libraries,
            Stage::Assets,
            Stage::Natives,
            Stage::Done,
        ] {
            assert!(stages.contains(&stage), "missing {stage:?} in {stages:?}");
        }
    }

    #[test]
    fn natives_are_unpacked_and_excludes_are_skipped() {
        use std::io::Write as _;
        let dir = TempDir::new("natives");
        let jar_path = dir.path().join("natives.jar");
        {
            let file = std::fs::File::create(&jar_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options: zip::write::SimpleFileOptions = Default::default();
            writer.start_file("libpanda.so", options).unwrap();
            writer.write_all(b"native").unwrap();
            writer.start_file("META-INF/MANIFEST.MF", options).unwrap();
            writer.write_all(b"meta").unwrap();
            writer.start_file("../escape.so", options).unwrap();
            writer.write_all(b"bad").unwrap();
            writer.finish().unwrap();
        }

        let natives_dir = dir.path().join("natives");
        let count = extract_natives(
            &[NativeJar {
                path: jar_path,
                classifier: "natives-linux".to_string(),
                excludes: vec!["META-INF/".to_string()],
            }],
            &natives_dir,
        )
        .unwrap();

        assert_eq!(count, 1);
        assert_eq!(
            std::fs::read(natives_dir.join("libpanda.so")).unwrap(),
            b"native"
        );
        assert!(!natives_dir.join("META-INF/MANIFEST.MF").exists());
        assert!(!dir.path().join("escape.so").exists());
    }

    #[test]
    fn the_manifest_can_choose_the_target_version() {
        let manifest = crate::manifest::VersionManifest::parse(
            crate::manifest::tests::FIXTURE.as_bytes(),
            "fixture",
        )
        .unwrap();
        assert_eq!(manifest.latest_release(), "1.21.4");
        let entry = manifest.entry(manifest.latest_release()).unwrap();
        assert_eq!(entry.url, "https://example.test/versions/1.21.4.json");
        assert!(MANIFEST_URL.starts_with("https://piston-meta.mojang.com"));
    }
}
