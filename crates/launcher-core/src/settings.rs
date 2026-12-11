//! Launcher settings: one JSON file at the game dir root.
//!
//! Writes are atomic (temp file then rename). A corrupt file is moved to
//! `.bak` and the launcher starts from defaults. There is a schema version and
//! a migration hook for older files.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Error;
use crate::json::{read_value, write_atomic};

/// The settings file name.
pub const SETTINGS_FILE: &str = "settings.json";

/// The schema version this launcher writes.
pub const SCHEMA_VERSION: u32 = 1;

/// User settings that are not tied to one instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    pub language: String,
    pub memory_mb: u32,
    pub close_on_launch: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            language: "en".to_string(),
            memory_mb: 2048,
            close_on_launch: false,
        }
    }
}

impl Settings {
    /// Upgrade older JSON to the current shape.
    ///
    /// Version 0 had no `schema_version` field; everything else was already
    /// optional and takes its default.
    fn migrate(mut value: Value) -> Result<Value, Error> {
        let version = value
            .get("schema_version")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;

        if version > SCHEMA_VERSION {
            return Err(Error::UnsupportedSchema(version));
        }

        if version < 1 {
            match value.as_object_mut() {
                Some(object) => {
                    object.insert("schema_version".into(), Value::from(1));
                }
                None => value = serde_json::json!({ "schema_version": 1 }),
            }
        }

        Ok(value)
    }
}

/// Reads and writes `settings.json` in the game dir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    /// `game_root` is the game directory, not the settings file.
    pub fn new(game_root: impl AsRef<Path>) -> Self {
        Self {
            path: game_root.as_ref().join(SETTINGS_FILE),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load settings. A missing file gives defaults. A corrupt file is moved
    /// to `.bak` and defaults are returned. A newer schema is an error.
    pub fn load(&self) -> Result<Settings, Error> {
        let value = match read_value(&self.path) {
            Ok(value) => value,
            Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Settings::default())
            }
            Err(Error::Json { .. }) => return self.recover_from_corrupt_file(),
            Err(error) => return Err(error),
        };

        let migrated = Settings::migrate(value)?;
        match serde_json::from_value::<Settings>(migrated) {
            Ok(settings) => Ok(settings),
            Err(_) => self.recover_from_corrupt_file(),
        }
    }

    /// Save settings with the current schema version.
    pub fn save(&self, settings: &Settings) -> Result<(), Error> {
        let mut settings = settings.clone();
        settings.schema_version = SCHEMA_VERSION;
        write_atomic(&self.path, &settings)
    }

    fn recover_from_corrupt_file(&self) -> Result<Settings, Error> {
        let backup = self.path.with_extension("json.bak");
        if backup.exists() {
            fs::remove_file(&backup).map_err(|error| Error::io(&backup, error))?;
        }
        fs::rename(&self.path, &backup).map_err(|error| Error::io(&self.path, error))?;
        Ok(Settings::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn store() -> (TempDir, SettingsStore) {
        let temp = TempDir::new("settings");
        let store = SettingsStore::new(temp.path().join("game"));
        (temp, store)
    }

    #[test]
    fn missing_file_gives_defaults() {
        let (_temp, store) = store();
        assert_eq!(store.load().unwrap(), Settings::default());
        assert!(!store.path().exists());
    }

    #[test]
    fn save_then_load_round_trips() {
        let (_temp, store) = store();
        let settings = Settings {
            schema_version: 99,
            language: "de".to_string(),
            memory_mb: 4096,
            close_on_launch: true,
        };
        store.save(&settings).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.language, "de");
        assert_eq!(loaded.memory_mb, 4096);
        assert!(loaded.close_on_launch);
        assert_eq!(loaded.schema_version, SCHEMA_VERSION);
        assert!(!store.path().with_extension("json.tmp").exists());
    }

    #[test]
    fn save_leaves_no_temp_files() {
        let (temp, store) = store();
        store.save(&Settings::default()).unwrap();
        let leftovers: Vec<_> = fs::read_dir(temp.path().join("game"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn corrupt_file_moves_to_bak_and_defaults() {
        let (temp, store) = store();
        let root = temp.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::write(store.path(), b"{ not json").unwrap();

        let settings = store.load().unwrap();
        assert_eq!(settings, Settings::default());
        assert!(!store.path().exists());
        assert!(root.join("settings.json.bak").exists());
    }

    #[test]
    fn wrong_types_are_treated_as_corrupt() {
        let (temp, store) = store();
        let root = temp.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::write(store.path(), br#"{ "memory_mb": "lots" }"#).unwrap();

        assert_eq!(store.load().unwrap(), Settings::default());
        assert!(root.join("settings.json.bak").exists());
    }

    #[test]
    fn old_schema_is_migrated() {
        let (temp, store) = store();
        let root = temp.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::write(store.path(), br#"{ "language": "fr", "memory_mb": 1024 }"#).unwrap();

        let settings = store.load().unwrap();
        assert_eq!(settings.schema_version, SCHEMA_VERSION);
        assert_eq!(settings.language, "fr");
        assert_eq!(settings.memory_mb, 1024);
        assert!(!settings.close_on_launch);
        assert!(!root.join("settings.json.bak").exists());
    }

    #[test]
    fn newer_schema_is_an_error() {
        let (temp, store) = store();
        let root = temp.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::write(store.path(), br#"{ "schema_version": 99 }"#).unwrap();

        assert!(matches!(
            store.load().unwrap_err(),
            Error::UnsupportedSchema(99)
        ));
        assert!(store.path().exists(), "the newer file must be kept");
    }

    #[test]
    fn empty_file_is_corrupt_not_a_crash() {
        let (temp, store) = store();
        let root = temp.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::write(store.path(), b"").unwrap();

        assert_eq!(store.load().unwrap(), Settings::default());
        assert!(root.join("settings.json.bak").exists());
    }
}
