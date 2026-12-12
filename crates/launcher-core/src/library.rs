//! Library resolution: from version json libraries to files on disk.
//!
//! The plan keeps the classpath order of the version json, picks the native
//! classifier for the target OS, and lists the native jars to extract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::download::FileTask;
use crate::error::Error;
use crate::rules::{is_allowed, Environment, Rule};
use crate::version::Artifact;

/// The default place old-style libraries come from.
pub const LIBRARIES_URL: &str = "https://libraries.minecraft.net";

/// The `downloads` block of a library.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: BTreeMap<String, Artifact>,
}

/// Which files of a native jar to leave out when unpacking.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// One library entry of a version json.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    /// Map from `os.name` to a classifier, for example `natives-linux`.
    #[serde(default)]
    pub natives: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub extract: Option<Extract>,
    /// Base url for library versions that have no `downloads` block.
    #[serde(default)]
    pub url: Option<String>,
}

impl Library {
    /// True when the library's rules allow it on this environment.
    pub fn applies(&self, env: &Environment) -> bool {
        is_allowed(&self.rules, env)
    }
}

/// A file the plan wants on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub url: String,
    pub path: PathBuf,
    pub sha1: String,
    pub size: u64,
}

impl PlannedFile {
    pub fn task(&self) -> FileTask {
        FileTask::new(
            self.url.clone(),
            self.path.clone(),
            self.sha1.clone(),
            self.size,
        )
    }
}

/// A native jar to unpack into the version's natives folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeJar {
    pub path: PathBuf,
    pub classifier: String,
    /// Entry prefixes to skip, normally `META-INF/`.
    pub excludes: Vec<String>,
}

/// The resolved library set for one environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryPlan {
    /// Jar paths, in the order the version json lists them.
    pub classpath: Vec<PathBuf>,
    pub files: Vec<PlannedFile>,
    pub natives: Vec<NativeJar>,
    /// Libraries skipped by their rules or by a missing OS classifier.
    pub skipped: Vec<String>,
}

/// Turn a version's library list into files to download and natives to unpack.
pub fn resolve_libraries(
    libraries: &[Library],
    env: &Environment,
    libraries_root: &Path,
) -> Result<LibraryPlan, Error> {
    let mut plan = LibraryPlan::default();

    for library in libraries {
        if !library.applies(env) {
            plan.skipped.push(library.name.clone());
            continue;
        }

        let mut classifier_artifact = None;
        let mut classifier_name = None;

        if let Some(natives) = &library.natives {
            let Some(pattern) = natives.get(&env.os.name) else {
                plan.skipped.push(library.name.clone());
                continue;
            };
            let classifier = pattern.replace("${arch}", native_arch(&env.os.arch));
            let artifact = library
                .downloads
                .as_ref()
                .and_then(|downloads| downloads.classifiers.get(&classifier))
                .cloned();
            let Some(artifact) = artifact else {
                return Err(Error::MissingDownload(format!(
                    "native {} ({classifier})",
                    library.name
                )));
            };
            classifier_artifact = Some(artifact);
            classifier_name = Some(classifier);
        }

        let artifact = match library.downloads.as_ref().and_then(|d| d.artifact.clone()) {
            Some(artifact) => Some(artifact),
            None => legacy_artifact(library)?,
        };

        if let Some(artifact) = artifact {
            let path = match artifact.path.as_deref() {
                Some(path) => safe_join(libraries_root, path)?,
                None => safe_join(libraries_root, &maven_path(&library.name)?)?,
            };
            if is_jar(&path) {
                plan.classpath.push(path.clone());
            }
            plan.files.push(PlannedFile {
                url: artifact.url,
                path,
                sha1: artifact.sha1,
                size: artifact.size,
            });
        }

        if let Some(artifact) = classifier_artifact {
            let path = match artifact.path.as_deref() {
                Some(path) => safe_join(libraries_root, path)?,
                None => {
                    let classifier = classifier_name.as_deref().unwrap_or_default();
                    safe_join(libraries_root, &maven_path_with(&library.name, classifier)?)?
                }
            };
            plan.files.push(PlannedFile {
                url: artifact.url,
                path: path.clone(),
                sha1: artifact.sha1,
                size: artifact.size,
            });
            plan.natives.push(NativeJar {
                path,
                classifier: classifier_name.unwrap_or_default(),
                excludes: library
                    .extract
                    .as_ref()
                    .map(|extract| extract.exclude.clone())
                    .unwrap_or_default(),
            });
        }
    }

    Ok(plan)
}

fn legacy_artifact(library: &Library) -> Result<Option<Artifact>, Error> {
    let Some(base) = library.url.as_deref() else {
        return Ok(None);
    };
    if base.is_empty() {
        return Ok(None);
    }
    // Old-style libraries have no hashes. The downloader needs a sha1, so a
    // caller with such a json gets a clear error instead of a silent skip.
    Err(Error::MissingDownload(format!(
        "{} has no sha1 for its files",
        library.name
    )))
}
fn is_jar(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.eq_ignore_ascii_case("jar"))
        .unwrap_or(false)
}

/// `32` or `64`, the value Mojang puts into `${arch}`.
fn native_arch(arch: &str) -> &'static str {
    if arch.ends_with("64") || arch == "arm64" {
        "64"
    } else {
        "32"
    }
}

/// The maven repository path of `group:artifact:version[:classifier]`.
pub fn maven_path(coordinate: &str) -> Result<String, Error> {
    maven_path_with(coordinate, "")
}

fn maven_path_with(coordinate: &str, extra_classifier: &str) -> Result<String, Error> {
    let (coords, extension) = match coordinate.split_once('@') {
        Some((coords, extension)) => (coords, extension),
        None => (coordinate, "jar"),
    };
    let parts: Vec<&str> = coords.split(':').collect();
    if parts.len() < 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(Error::BadMetadata(format!(
            "library name {coordinate} is not group:artifact:version"
        )));
    }
    let group = parts[0];
    let artifact = parts[1];
    let version = parts[2];
    let classifier = if !extra_classifier.is_empty() {
        Some(extra_classifier)
    } else {
        parts.get(3).copied()
    };

    let mut file = format!("{artifact}-{version}");
    if let Some(classifier) = classifier {
        file.push('-');
        file.push_str(classifier);
    }
    file.push('.');
    file.push_str(extension);

    Ok(format!(
        "{}/{artifact}/{version}/{file}",
        group.replace('.', "/")
    ))
}

/// Join a relative path under a root, refusing `..` and absolute paths.
pub fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, Error> {
    let relative_path = Path::new(relative);
    if relative_path.is_absolute() {
        return Err(Error::BadMetadata(format!(
            "path {relative} must be relative"
        )));
    }
    let mut path = root.to_path_buf();
    for component in relative_path.components() {
        match component {
            std::path::Component::Normal(part) => path.push(part),
            std::path::Component::CurDir => {}
            _ => {
                return Err(Error::BadMetadata(format!(
                    "path {relative} leaves the game directory"
                )))
            }
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const FIXTURE: &str = r#"[
        {
            "name": "com.mojang:logging:1.2.1",
            "downloads": {
                "artifact": {
                    "path": "com/mojang/logging/1.2.1/logging-1.2.1.jar",
                    "sha1": "1111111111111111111111111111111111111111",
                    "size": 15000,
                    "url": "https://example.test/logging.jar"
                }
            }
        },
        {
            "name": "org.lwjgl:lwjgl:3.3.3",
            "downloads": {
                "artifact": {
                    "path": "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar",
                    "sha1": "2222222222222222222222222222222222222222",
                    "size": 700000,
                    "url": "https://example.test/lwjgl.jar"
                }
            }
        },
        {
            "name": "org.lwjgl:lwjgl:3.3.3:natives-linux",
            "natives": { "linux": "natives-linux", "windows": "natives-windows", "osx": "natives-macos" },
            "extract": { "exclude": ["META-INF/"] },
            "downloads": {
                "classifiers": {
                    "natives-linux": {
                        "path": "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar",
                        "sha1": "3333333333333333333333333333333333333333",
                        "size": 90000,
                        "url": "https://example.test/lwjgl-natives-linux.jar"
                    },
                    "natives-windows": {
                        "path": "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar",
                        "sha1": "4444444444444444444444444444444444444444",
                        "size": 120000,
                        "url": "https://example.test/lwjgl-natives-windows.jar"
                    }
                }
            }
        },
        {
            "name": "org.lwjgl:lwjgl:3.3.3:natives-windows-arm64",
            "natives": { "windows": "natives-windows-${arch}" },
            "rules": [ { "action": "allow", "os": { "arch": "arm64" } } ],
            "downloads": {
                "classifiers": {
                    "natives-windows-64": {
                        "path": "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows-arm64.jar",
                        "sha1": "5555555555555555555555555555555555555555",
                        "size": 130000,
                        "url": "https://example.test/lwjgl-natives-windows-arm64.jar"
                    }
                }
            }
        },
        {
            "name": "com.example:only-on-mac:1.0",
            "rules": [ { "action": "allow", "os": { "name": "osx" } } ],
            "downloads": {
                "artifact": {
                    "sha1": "6666666666666666666666666666666666666666",
                    "size": 10,
                    "url": "https://example.test/mac.jar"
                }
            }
        }
    ]"#;

    fn libraries() -> Vec<Library> {
        serde_json::from_str(FIXTURE).unwrap()
    }

    #[test]
    fn linux_gets_linux_natives_and_classpath_order() {
        let env = Environment::for_platform("linux", "x86_64");
        let plan = resolve_libraries(&libraries(), &env, Path::new("/game/libraries")).unwrap();

        assert_eq!(
            plan.classpath,
            vec![
                PathBuf::from("/game/libraries/com/mojang/logging/1.2.1/logging-1.2.1.jar"),
                PathBuf::from("/game/libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar"),
            ]
        );
        assert_eq!(plan.natives.len(), 1);
        assert_eq!(
            plan.natives[0].path,
            PathBuf::from("/game/libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar")
        );
        assert_eq!(plan.natives[0].excludes, vec!["META-INF/".to_string()]);
        assert!(plan
            .skipped
            .contains(&"com.example:only-on-mac:1.0".to_string()));
        assert_eq!(plan.files.len(), 3);
    }

    #[test]
    fn windows_gets_windows_natives() {
        let env = Environment::for_platform("windows", "x86_64");
        let plan = resolve_libraries(&libraries(), &env, Path::new("/game/libraries")).unwrap();
        assert_eq!(plan.natives.len(), 1);
        assert_eq!(
            plan.natives[0].path,
            PathBuf::from("/game/libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar")
        );
        assert!(!plan.classpath.contains(&PathBuf::from(
            "/game/libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-windows.jar"
        )));
    }

    #[test]
    fn windows_arm64_uses_the_arch_pattern() {
        let env = Environment::for_platform("windows", "arm64");
        let plan = resolve_libraries(&libraries(), &env, Path::new("/game/libraries")).unwrap();
        assert!(plan
            .natives
            .iter()
            .any(|native| native.classifier == "natives-windows-64"));
    }

    #[test]
    fn maven_paths_follow_the_repository_layout() {
        assert_eq!(
            maven_path("com.mojang:logging:1.2.1").unwrap(),
            "com/mojang/logging/1.2.1/logging-1.2.1.jar"
        );
        assert_eq!(
            maven_path("org.lwjgl:lwjgl:3.3.3:natives-linux").unwrap(),
            "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar"
        );
        assert_eq!(
            maven_path("net.java:jinput:2.0.5@zip").unwrap(),
            "net/java/jinput/2.0.5/jinput-2.0.5.zip"
        );
    }

    #[test]
    fn unsafe_library_paths_are_rejected() {
        assert!(safe_join(Path::new("/game"), "../escape.jar").is_err());
        assert!(safe_join(Path::new("/game"), "/abs.jar").is_err());
        assert!(maven_path("nonsense").is_err());
    }

    #[test]
    fn a_native_without_the_os_classifier_skips_the_library() {
        let text = r#"[{
            "name": "x:y:1",
            "natives": { "linux": "natives-linux" },
            "downloads": { "classifiers": {} }
        }]"#;
        let libs: Vec<Library> = serde_json::from_str(text).unwrap();
        let plan = resolve_libraries(
            &libs,
            &Environment::for_platform("windows", "x86_64"),
            Path::new("/libs"),
        )
        .unwrap();
        assert!(plan.natives.is_empty());
        assert_eq!(plan.skipped.len(), 1);
    }
}
