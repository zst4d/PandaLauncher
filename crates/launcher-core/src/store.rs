//! The instance store: one folder per instance under the instances root.
//!
//! Layout of one instance:
//!
//! ```text
//! instances/<uuid>/instance.json
//! instances/<uuid>/minecraft/
//! instances/<uuid>/logs/
//! instances/<uuid>/mods/
//! ```
//!
//! Delete moves the folder to `.trash/<uuid>`; [`InstanceStore::purge_trash`]
//! removes it for good.

use std::fs;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::error::Error;
use crate::instance::{validate_id, validate_name, validate_version, Instance};
use crate::json::write_atomic;

/// The file that holds one instance.
pub const INSTANCE_FILE: &str = "instance.json";
/// The folder that holds deleted instances.
pub const TRASH_DIR: &str = ".trash";

/// The folders created inside every new instance.
pub const INSTANCE_DIRS: [&str; 3] = ["minecraft", "logs", "mods"];

/// Reads and writes instances under the instances root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceStore {
    root: PathBuf,
}

impl InstanceStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder of one instance. Rejects unsafe ids before touching the disk.
    pub fn instance_dir(&self, id: &str) -> Result<PathBuf, Error> {
        validate_id(id)?;
        Ok(self.root.join(id))
    }

    /// All instances, most recently updated first.
    ///
    /// A missing root is an empty list. Folders that are not UUIDs, dot
    /// folders and folders without `instance.json` are skipped.
    pub fn list(&self) -> Result<Vec<Instance>, Error> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(Error::io(&self.root, error)),
        };

        let mut instances = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| Error::io(&self.root, error))?;
            let file_type = entry
                .file_type()
                .map_err(|error| Error::io(entry.path(), error))?;
            if !file_type.is_dir() {
                continue;
            }
            let folder = entry.file_name().to_string_lossy().into_owned();
            if folder.starts_with('.') || Uuid::parse_str(&folder).is_err() {
                continue;
            }
            match self.load(&folder) {
                Ok(instance) => instances.push(instance),
                Err(Error::NotFound(_)) => continue,
                Err(error) => return Err(error),
            }
        }

        instances.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(instances)
    }

    /// Load one instance by id.
    pub fn load(&self, id: &str) -> Result<Instance, Error> {
        let path = self.instance_dir(id)?.join(INSTANCE_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::NotFound(id.to_string()))
            }
            Err(error) => return Err(Error::io(&path, error)),
        };
        serde_json::from_str(&text).map_err(|error| Error::json(&path, error))
    }

    /// Create an instance with the vanilla loader block.
    pub fn create(&self, name: &str, minecraft_version: &str) -> Result<Instance, Error> {
        self.create_with(Instance::new(name, minecraft_version)?)
    }

    /// Create an instance from a full model. Rejects duplicate ids.
    pub fn create_with(&self, instance: Instance) -> Result<Instance, Error> {
        validate_id(&instance.id)?;
        validate_name(&instance.name)?;
        validate_version(&instance.minecraft_version)?;

        let dir = self.instance_dir(&instance.id)?;
        if dir.exists() {
            return Err(Error::DuplicateId(instance.id));
        }

        fs::create_dir_all(&dir).map_err(|error| Error::io(&dir, error))?;
        for name in INSTANCE_DIRS {
            let path = dir.join(name);
            fs::create_dir_all(&path).map_err(|error| Error::io(&path, error))?;
        }
        self.write_instance(&instance)?;
        Ok(instance)
    }

    /// Save an existing instance and move `updated_at` to now.
    pub fn update(&self, instance: &mut Instance) -> Result<(), Error> {
        validate_id(&instance.id)?;
        validate_name(&instance.name)?;
        validate_version(&instance.minecraft_version)?;
        if !self.instance_dir(&instance.id)?.exists() {
            return Err(Error::NotFound(instance.id.clone()));
        }
        instance.touch();
        self.write_instance(instance)
    }

    /// Rename an instance and save it.
    pub fn rename(&self, id: &str, new_name: &str) -> Result<Instance, Error> {
        let mut instance = self.load(id)?;
        instance.name = validate_name(new_name)?.to_string();
        instance.touch();
        self.write_instance(&instance)?;
        Ok(instance)
    }

    /// Copy an instance, including its folders, under a new id and name.
    pub fn duplicate(&self, id: &str) -> Result<Instance, Error> {
        let source = self.load(id)?;
        let source_dir = self.instance_dir(id)?;

        let mut copy = source;
        copy.id = Uuid::new_v4().to_string();
        copy.name = copy_name(&copy.name)?;
        copy.created_at = crate::instance::now_iso8601();
        copy.updated_at = copy.created_at.clone();
        copy.play_time_seconds = 0;

        let target_dir = self.instance_dir(&copy.id)?;
        if target_dir.exists() {
            return Err(Error::DuplicateId(copy.id));
        }

        if let Err(error) = copy_dir_all(&source_dir, &target_dir) {
            let _ = fs::remove_dir_all(&target_dir);
            return Err(error);
        }
        self.write_instance(&copy)?;
        Ok(copy)
    }

    /// Move an instance folder to `.trash/<id>`.
    pub fn delete(&self, id: &str) -> Result<(), Error> {
        let dir = self.instance_dir(id)?;
        if !dir.exists() {
            return Err(Error::NotFound(id.to_string()));
        }

        let trash = self.root.join(TRASH_DIR);
        fs::create_dir_all(&trash).map_err(|error| Error::io(&trash, error))?;

        let mut target = trash.join(id);
        if target.exists() {
            target = trash.join(format!("{id}-{}", Uuid::new_v4()));
        }
        fs::rename(&dir, &target).map_err(|error| Error::io(&dir, error))
    }

    /// Remove everything in `.trash`. Returns how many entries were removed.
    pub fn purge_trash(&self) -> Result<usize, Error> {
        let trash = self.root.join(TRASH_DIR);
        let entries = match fs::read_dir(&trash) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(Error::io(&trash, error)),
        };

        let mut removed = 0;
        for entry in entries {
            let entry = entry.map_err(|error| Error::io(&trash, error))?;
            let path = entry.path();
            let result = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            result.map_err(|error| Error::io(&path, error))?;
            removed += 1;
        }

        match fs::remove_dir(&trash) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(Error::io(&trash, error)),
        }
        Ok(removed)
    }

    fn write_instance(&self, instance: &Instance) -> Result<(), Error> {
        let path = self.instance_dir(&instance.id)?.join(INSTANCE_FILE);
        write_atomic(&path, instance)
    }
}

/// `Name` -> `Name (copy)`, kept inside the name limit.
fn copy_name(name: &str) -> Result<String, Error> {
    const SUFFIX: &str = " (copy)";
    const SUFFIX_LEN: usize = 7;
    const LIMIT: usize = crate::instance::MAX_NAME_CHARS - SUFFIX_LEN;
    let mut base: String = name.trim().chars().take(LIMIT).collect();
    if base.is_empty() {
        base = "Instance".to_string();
    }
    let name = format!("{base}{SUFFIX}");
    validate_name(&name)?;
    Ok(name)
}

fn copy_dir_all(source: &Path, target: &Path) -> Result<(), Error> {
    fs::create_dir_all(target).map_err(|error| Error::io(target, error))?;
    let entries = fs::read_dir(source).map_err(|error| Error::io(source, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| Error::io(source, error))?;
        let path = entry.path();
        let destination = target.join(entry.file_name());
        if path.is_dir() {
            copy_dir_all(&path, &destination)?;
        } else {
            fs::copy(&path, &destination).map_err(|error| Error::io(&path, error))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::Loader;
    use crate::test_support::TempDir;

    fn store() -> (TempDir, InstanceStore) {
        let temp = TempDir::new("store");
        let store = InstanceStore::new(temp.path().join("instances"));
        (temp, store)
    }

    #[test]
    fn create_makes_the_instance_layout() {
        let (_temp, store) = store();
        let instance = store.create("Panda Survival", "1.21.4").unwrap();
        let dir = store.instance_dir(&instance.id).unwrap();
        assert!(dir.join(INSTANCE_FILE).is_file());
        for name in INSTANCE_DIRS {
            assert!(dir.join(name).is_dir(), "{name} must be a directory");
        }
        assert_eq!(store.load(&instance.id).unwrap(), instance);
    }

    #[test]
    fn list_is_empty_without_a_root() {
        let (_temp, store) = store();
        assert_eq!(store.list().unwrap(), Vec::new());
    }

    #[test]
    fn list_returns_instances_and_skips_other_folders() {
        let (_temp, store) = store();
        let first = store.create("First", "1.21.4").unwrap();
        let second = store.create("Second", "1.20.1").unwrap();
        fs::create_dir_all(store.root().join(".trash")).unwrap();
        fs::create_dir_all(store.root().join("stray")).unwrap();

        let mut names: Vec<String> = store
            .list()
            .unwrap()
            .into_iter()
            .map(|instance| instance.name)
            .collect();
        names.sort();
        assert_eq!(names, vec!["First".to_string(), "Second".to_string()]);
        assert_eq!(store.list().unwrap().len(), 2);
        assert!(first.id != second.id);
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let (_temp, store) = store();
        let instance = store.create("Panda", "1.21.4").unwrap();
        let error = store.create_with(instance).unwrap_err();
        assert!(matches!(error, Error::DuplicateId(_)), "{error}");
    }

    #[test]
    fn unsafe_ids_never_touch_the_disk() {
        let (_temp, store) = store();
        for id in ["../escape", "a/b", ".."] {
            assert!(store.load(id).is_err());
            assert!(store.delete(id).is_err());
        }
        assert!(!store.root().join("..").join("escape").exists());
    }

    #[test]
    fn create_rejects_unsafe_names() {
        let (_temp, store) = store();
        assert!(store.create("../escape", "1.21.4").is_err());
        assert!(store.create("a/b", "1.21.4").is_err());
        assert!(store.create("", "1.21.4").is_err());
    }

    #[test]
    fn rename_changes_the_name_and_timestamp() {
        let (_temp, store) = store();
        let instance = store.create("Old", "1.21.4").unwrap();
        let renamed = store.rename(&instance.id, "New Name").unwrap();
        assert_eq!(renamed.name, "New Name");
        assert_eq!(renamed.id, instance.id);
        assert!(renamed.updated_at >= instance.updated_at);
        assert_eq!(store.load(&instance.id).unwrap().name, "New Name");
    }

    #[test]
    fn rename_rejects_unsafe_names() {
        let (_temp, store) = store();
        let instance = store.create("Old", "1.21.4").unwrap();
        assert!(store.rename(&instance.id, "..").is_err());
        assert_eq!(store.load(&instance.id).unwrap().name, "Old");
    }

    #[test]
    fn update_saves_and_touches() {
        let (_temp, store) = store();
        let mut instance = store.create("Panda", "1.21.4").unwrap();
        instance.notes = "a note".into();
        instance.play_time_seconds = 42;
        store.update(&mut instance).unwrap();
        let loaded = store.load(&instance.id).unwrap();
        assert_eq!(loaded.notes, "a note");
        assert_eq!(loaded.play_time_seconds, 42);
    }

    #[test]
    fn update_missing_instance_fails() {
        let (_temp, store) = store();
        let mut instance = Instance::new("Ghost", "1.21.4").unwrap();
        assert!(matches!(
            store.update(&mut instance).unwrap_err(),
            Error::NotFound(_)
        ));
    }

    #[test]
    fn duplicate_copies_files_and_gets_a_new_identity() {
        let (_temp, store) = store();
        let source = store.create("Panda", "1.21.4").unwrap();
        let mods = store.instance_dir(&source.id).unwrap().join("mods");
        fs::write(mods.join("example.jar"), b"jar").unwrap();

        let copy = store.duplicate(&source.id).unwrap();
        assert_ne!(copy.id, source.id);
        assert_eq!(copy.name, "Panda (copy)");
        assert_eq!(copy.created_at, copy.updated_at);
        assert_eq!(copy.play_time_seconds, 0);

        let copy_dir = store.instance_dir(&copy.id).unwrap();
        assert_eq!(
            fs::read(copy_dir.join("mods").join("example.jar")).unwrap(),
            b"jar"
        );
        assert!(source.id != copy.id);
        assert_eq!(store.list().unwrap().len(), 2);
    }

    #[test]
    fn duplicate_name_stays_inside_the_limit() {
        let (_temp, store) = store();
        let long = "x".repeat(crate::instance::MAX_NAME_CHARS);
        let source = store.create(&long, "1.21.4").unwrap();
        let copy = store.duplicate(&source.id).unwrap();
        assert_eq!(copy.name.chars().count(), crate::instance::MAX_NAME_CHARS);
        assert!(copy.name.ends_with(" (copy)"));
    }

    #[test]
    fn delete_moves_to_trash() {
        let (_temp, store) = store();
        let instance = store.create("Panda", "1.21.4").unwrap();
        let dir = store.instance_dir(&instance.id).unwrap();
        store.delete(&instance.id).unwrap();
        assert!(!dir.exists());
        assert!(store.root().join(TRASH_DIR).join(&instance.id).is_dir());
        assert_eq!(store.list().unwrap(), Vec::new());
        assert!(matches!(
            store.load(&instance.id).unwrap_err(),
            Error::NotFound(_)
        ));
    }

    #[test]
    fn delete_keeps_an_older_trash_entry() {
        let (_temp, store) = store();
        let instance = store.create("Panda", "1.21.4").unwrap();
        let old = store.root().join(TRASH_DIR).join(&instance.id);
        fs::create_dir_all(&old).unwrap();
        store.delete(&instance.id).unwrap();
        let trash = store.root().join(TRASH_DIR);
        assert_eq!(fs::read_dir(trash).unwrap().count(), 2);
        assert_eq!(store.purge_trash().unwrap(), 2);
    }

    #[test]
    fn purge_trash_removes_everything() {
        let (_temp, store) = store();
        let one = store.create("One", "1.21.4").unwrap();
        let two = store.create("Two", "1.21.4").unwrap();
        store.delete(&one.id).unwrap();
        store.delete(&two.id).unwrap();
        assert_eq!(store.purge_trash().unwrap(), 2);
        assert!(!store.root().join(TRASH_DIR).exists());
        assert_eq!(store.purge_trash().unwrap(), 0);
    }

    #[test]
    fn corrupt_instance_json_is_an_error_not_a_panic() {
        let (_temp, store) = store();
        let instance = store.create("Panda", "1.21.4").unwrap();
        let path = store
            .instance_dir(&instance.id)
            .unwrap()
            .join(INSTANCE_FILE);
        fs::write(path, b"{ not json").unwrap();
        assert!(matches!(store.load(&instance.id), Err(Error::Json { .. })));
        assert!(matches!(store.list(), Err(Error::Json { .. })));
    }

    #[test]
    fn loader_data_survives_a_save() {
        let (_temp, store) = store();
        let instance = Instance::create(
            "Fabric",
            "1.21.4",
            Loader::new(crate::instance::LoaderKind::Fabric, Some("0.16.9".into())),
        )
        .unwrap();
        store.create_with(instance.clone()).unwrap();
        assert_eq!(store.load(&instance.id).unwrap().loader, instance.loader);
    }
}
