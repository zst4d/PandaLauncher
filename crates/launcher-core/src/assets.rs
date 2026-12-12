//! Asset resolution: from an asset index to files and their paths.
//!
//! Objects live under `assets/objects/<xx>/<hash>`. The legacy `virtual` and
//! `map_to_resources` mappings are described in the plan, never copied here.

use std::path::{Path, PathBuf};

use crate::manifest::RESOURCES_URL;
use crate::version::{AssetIndexFile, AssetObject};

/// One asset object to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetFile {
    pub url: String,
    /// The path under `assets/objects`.
    pub path: PathBuf,
    pub sha1: String,
    pub size: u64,
}

/// One legacy mapping entry: a game path name and the object behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyEntry {
    pub name: String,
    pub path: PathBuf,
}

/// The legacy folder an old game version reads assets from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyPlan {
    pub root: PathBuf,
    pub entries: Vec<LegacyEntry>,
}

/// Everything needed to place one asset index on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetPlan {
    /// `assets/indexes/<id>.json`.
    pub index_path: PathBuf,
    pub objects: Vec<AssetFile>,
    /// Set when the index asks for `virtual/legacy` or `legacy` mapping.
    pub legacy: Option<LegacyPlan>,
    /// Objects that have an unsafe hash.
    pub rejected: Vec<String>,
}

/// The url of one object.
pub fn object_url(hash: &str) -> String {
    format!("{RESOURCES_URL}/{}/{}", hash_prefix(hash), hash)
}

/// The first two hex characters of a hash, the fan-out folder.
pub fn hash_prefix(hash: &str) -> &str {
    hash.get(0..2).unwrap_or("00")
}

/// The path of one object under `assets/objects`.
pub fn object_path(assets_root: &Path, hash: &str) -> PathBuf {
    assets_root
        .join("objects")
        .join(hash_prefix(hash))
        .join(hash)
}

/// The path of an asset index under `assets/indexes`.
pub fn index_path(assets_root: &Path, id: &str) -> PathBuf {
    assets_root.join("indexes").join(format!("{id}.json"))
}

/// A hash is only used when it is plain lowercase hex of even length.
fn safe_hash(hash: &str) -> bool {
    hash.len() >= 2
        && hash.len().is_multiple_of(2)
        && hash.chars().all(|c| c.is_ascii_hexdigit())
        && hash == hash.to_lowercase()
}

/// Build the plan for one asset index.
pub fn plan_assets(index: &AssetIndexFile, index_id: &str, assets_root: &Path) -> AssetPlan {
    let mut plan = AssetPlan {
        index_path: index_path(assets_root, index_id),
        ..AssetPlan::default()
    };

    for (name, object) in &index.objects {
        if !safe_hash(&object.hash) {
            plan.rejected.push(name.clone());
            continue;
        }
        plan.objects.push(AssetFile {
            url: object_url(&object.hash),
            path: object_path(assets_root, &object.hash),
            sha1: object.hash.clone(),
            size: object.size,
        });
    }

    // Duplicate objects (one file, several names) are downloaded once.
    plan.objects
        .sort_by(|left, right| left.path.cmp(&right.path));
    plan.objects.dedup_by(|left, right| left.path == right.path);

    if index.map_to_resources || index.virtual_index {
        let root = if index.map_to_resources {
            assets_root.join("legacy")
        } else {
            assets_root.join("virtual").join("legacy")
        };
        let mut entries = Vec::new();
        for (name, object) in &index.objects {
            if !safe_hash(&object.hash) {
                continue;
            }
            if !safe_relative(name) {
                plan.rejected.push(name.clone());
                continue;
            }
            entries.push(LegacyEntry {
                name: name.clone(),
                path: root.join(name),
            });
        }
        plan.legacy = Some(LegacyPlan { root, entries });
    }

    plan
}

/// The object behind one index entry, when the hash is safe.
pub fn object_for<'a>(index: &'a AssetIndexFile, name: &str) -> Option<&'a AssetObject> {
    index.objects.get(name)
}

fn safe_relative(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.split('/').any(|part| part == ".." || part == ".")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(text: &str) -> AssetIndexFile {
        crate::version::parse_asset_index(text.as_bytes(), "fixture").unwrap()
    }

    const MODERN: &str = r#"{
        "objects": {
            "minecraft/sounds/mob/panda.ogg": { "hash": "abcdef0123456789abcdef0123456789abcdef01", "size": 1000 },
            "minecraft/lang/en_us.json": { "hash": "00112233445566778899aabbccddeeff00112233", "size": 500 },
            "minecraft/icon.png": { "hash": "00112233445566778899aabbccddeeff00112233", "size": 500 }
        }
    }"#;

    #[test]
    fn objects_use_the_two_letter_folders() {
        let plan = plan_assets(&index(MODERN), "17", Path::new("/game/assets"));
        assert_eq!(
            plan.index_path,
            PathBuf::from("/game/assets/indexes/17.json")
        );
        assert_eq!(plan.objects.len(), 2, "one hash is downloaded once");
        let panda = plan
            .objects
            .iter()
            .find(|file| file.sha1.starts_with("ab"))
            .unwrap();
        assert_eq!(
            panda.path,
            PathBuf::from("/game/assets/objects/ab/abcdef0123456789abcdef0123456789abcdef01")
        );
        assert_eq!(
            panda.url,
            "https://resources.download.minecraft.net/ab/abcdef0123456789abcdef0123456789abcdef01"
        );
        assert!(plan.legacy.is_none());
    }

    #[test]
    fn a_virtual_index_plans_the_legacy_mapping() {
        let text = r#"{
            "virtual": true,
            "objects": {
                "minecraft/sounds/a.ogg": { "hash": "abcdef0123456789abcdef0123456789abcdef01", "size": 42 }
            }
        }"#;
        let plan = plan_assets(&index(text), "legacy", Path::new("/game/assets"));
        let legacy = plan.legacy.unwrap();
        assert_eq!(legacy.root, PathBuf::from("/game/assets/virtual/legacy"));
        assert_eq!(legacy.entries.len(), 1);
        assert_eq!(
            legacy.entries[0].path,
            PathBuf::from("/game/assets/virtual/legacy/minecraft/sounds/a.ogg")
        );
    }

    #[test]
    fn map_to_resources_uses_the_legacy_folder() {
        let text = r#"{
            "map_to_resources": true,
            "objects": {
                "sound/a.ogg": { "hash": "abcdef0123456789abcdef0123456789abcdef01", "size": 1 }
            }
        }"#;
        let plan = plan_assets(&index(text), "pre-1.7", Path::new("/game/assets"));
        assert_eq!(
            plan.legacy.unwrap().root,
            PathBuf::from("/game/assets/legacy")
        );
    }

    #[test]
    fn unsafe_hashes_and_names_are_rejected() {
        let text = r#"{
            "objects": {
                "safe": { "hash": "abcdef0123456789abcdef0123456789abcdef01", "size": 1 },
                "../escape": { "hash": "not/a/hash", "size": 1 },
                "bad-name": { "hash": "zzzz", "size": 1 }
            }
        }"#;
        let plan = plan_assets(&index(text), "x", Path::new("/game/assets"));
        assert_eq!(plan.objects.len(), 1);
        assert_eq!(plan.rejected.len(), 2);
    }

    #[test]
    fn legacy_entries_with_unsafe_names_are_rejected() {
        let text = r#"{
            "virtual": true,
            "objects": {
                "../escape.txt": { "hash": "abcdef0123456789abcdef0123456789abcdef01", "size": 1 }
            }
        }"#;
        let plan = plan_assets(&index(text), "legacy", Path::new("/game/assets"));
        assert!(plan.legacy.unwrap().entries.is_empty());
        assert_eq!(plan.rejected, vec!["../escape.txt".to_string()]);
    }

    #[test]
    fn an_object_can_be_looked_up_by_name() {
        let index = index(MODERN);
        let object = object_for(&index, "minecraft/lang/en_us.json").unwrap();
        assert_eq!(object.size, 500);
        assert!(object_for(&index, "missing").is_none());
    }
}
