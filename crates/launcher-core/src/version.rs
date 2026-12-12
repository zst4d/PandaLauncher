//! The parts of a Minecraft version json this launcher needs.
//!
//! Arguments are parsed and kept as data. Phase 3 does not build a command
//! line yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

use crate::error::Error;
use crate::library::Library;
use crate::rules::{is_allowed, Environment, Rule};

/// One file with a url, a size and a sha1.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Artifact {
    #[serde(default)]
    pub path: Option<String>,
    pub sha1: String,
    pub size: u64,
    pub url: String,
}

/// The asset index block of a version json.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AssetIndexRef {
    pub id: String,
    pub sha1: String,
    pub size: u64,
    pub url: String,
    #[serde(default, rename = "totalSize")]
    pub total_size: Option<u64>,
}

/// The Java runtime the version wants.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct JavaVersion {
    #[serde(default)]
    pub component: Option<String>,
    #[serde(rename = "majorVersion")]
    pub major_version: u32,
}

/// The `downloads` block of a version json.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Downloads {
    #[serde(default)]
    pub client: Option<Artifact>,
    #[serde(default)]
    pub server: Option<Artifact>,
}

/// One argument: a value or a list of values, plus the rules that gate it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub values: Vec<String>,
    pub rules: Vec<Rule>,
}

impl Argument {
    pub fn applies(&self, env: &Environment) -> bool {
        is_allowed(&self.rules, env)
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawArgument {
    Plain(String),
    Complex {
        #[serde(default)]
        rules: Vec<Rule>,
        value: ArgumentValue,
    },
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ArgumentValue {
    One(String),
    Many(Vec<String>),
}

impl ArgumentValue {
    fn into_values(self) -> Vec<String> {
        match self {
            ArgumentValue::One(value) => vec![value],
            ArgumentValue::Many(values) => values,
        }
    }
}

impl<'de> Deserialize<'de> for Argument {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match RawArgument::deserialize(deserializer)? {
            RawArgument::Plain(value) => Ok(Self {
                values: vec![value],
                rules: Vec::new(),
            }),
            RawArgument::Complex { rules, value } => Ok(Self {
                values: value.into_values(),
                rules,
            }),
        }
    }
}

/// The `arguments` block of a modern version json.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Argument>,
    #[serde(default)]
    pub jvm: Vec<Argument>,
}

impl Arguments {
    /// The game arguments that apply to the environment, in order.
    pub fn game_values(&self, env: &Environment) -> Vec<String> {
        self.game
            .iter()
            .filter(|argument| argument.applies(env))
            .flat_map(|argument| argument.values.clone())
            .collect()
    }

    /// The JVM arguments that apply to the environment, in order.
    pub fn jvm_values(&self, env: &Environment) -> Vec<String> {
        self.jvm
            .iter()
            .filter(|argument| argument.applies(env))
            .flat_map(|argument| argument.values.clone())
            .collect()
    }
}

/// A parsed version json, with only the fields this launcher uses.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct VersionJson {
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(rename = "mainClass", default)]
    pub main_class: Option<String>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(rename = "assetIndex", default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub downloads: Downloads,
    #[serde(rename = "javaVersion", default)]
    pub java_version: Option<JavaVersion>,
    #[serde(rename = "complianceLevel", default)]
    pub compliance_level: Option<u32>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
}

impl VersionJson {
    /// Parse a version json.
    pub fn parse(bytes: &[u8], source: &str) -> Result<Self, Error> {
        serde_json::from_slice(bytes)
            .map_err(|error| Error::BadMetadata(format!("{source}: {error}")))
    }

    /// Read a version json from disk.
    pub fn read(path: &std::path::Path) -> Result<Self, Error> {
        let bytes = crate::json::read_bytes(path)?;
        Self::parse(&bytes, &path.display().to_string())
    }

    /// The asset index this version wants, when it has one.
    pub fn asset_index(&self) -> Option<&AssetIndexRef> {
        self.asset_index.as_ref()
    }

    /// The client jar download.
    pub fn client(&self) -> Result<&Artifact, Error> {
        self.downloads
            .client
            .as_ref()
            .ok_or_else(|| Error::MissingDownload(format!("the client jar of {}", self.id)))
    }

    /// The Java major version the game needs.
    pub fn java_major(&self) -> Option<u32> {
        self.java_version.as_ref().map(|java| java.major_version)
    }

    /// The game arguments that apply, from `arguments` or the old string form.
    pub fn resolved_game_arguments(&self, env: &Environment) -> Vec<String> {
        if let Some(arguments) = &self.arguments {
            return arguments.game_values(env);
        }
        self.minecraft_arguments
            .as_deref()
            .map(|text| text.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// Library names in declaration order, for debugging and tests.
    pub fn library_names(&self) -> Vec<String> {
        self.libraries
            .iter()
            .map(|library| library.name.clone())
            .collect()
    }
}

/// Parse an asset index body.
pub fn parse_asset_index(bytes: &[u8], source: &str) -> Result<AssetIndexFile, Error> {
    serde_json::from_slice(bytes).map_err(|error| Error::BadMetadata(format!("{source}: {error}")))
}

/// One entry of an asset index.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

/// The asset index json.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct AssetIndexFile {
    #[serde(default)]
    pub objects: BTreeMap<String, AssetObject>,
    #[serde(default, rename = "map_to_resources")]
    pub map_to_resources: bool,
    #[serde(default, rename = "virtual")]
    pub virtual_index: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: &str = r#"{
        "id": "1.21.4",
        "type": "release",
        "mainClass": "net.minecraft.client.main.Main",
        "assets": "17",
        "assetIndex": {
            "id": "17",
            "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "size": 470000,
            "url": "https://example.test/17.json",
            "totalSize": 900000000
        },
        "downloads": {
            "client": {
                "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "size": 26000000,
                "url": "https://example.test/client.jar"
            },
            "server": {
                "sha1": "cccccccccccccccccccccccccccccccccccccccc",
                "size": 51000000,
                "url": "https://example.test/server.jar"
            }
        },
        "javaVersion": { "component": "java-runtime-delta", "majorVersion": 21 },
        "complianceLevel": 1,
        "libraries": [],
        "arguments": {
            "game": [
                "--username", "${auth_player_name}",
                { "rules": [ { "action": "allow", "features": { "is_demo_user": true } } ], "value": "--demo" },
                { "rules": [ { "action": "allow", "features": { "has_custom_resolution": true } } ],
                  "value": [ "--width", "${resolution_width}" ] }
            ],
            "jvm": [
                { "rules": [ { "action": "allow", "os": { "name": "osx" } } ], "value": "-XstartOnFirstThread" },
                "-Djava.library.path=${natives_directory}"
            ]
        }
    }"#;

    #[test]
    fn a_version_json_parses_the_parts_we_need() {
        let version = VersionJson::parse(VERSION.as_bytes(), "fixture").unwrap();
        assert_eq!(version.id, "1.21.4");
        assert_eq!(
            version.main_class.as_deref(),
            Some("net.minecraft.client.main.Main")
        );
        assert_eq!(version.assets.as_deref(), Some("17"));
        assert_eq!(version.java_major(), Some(21));
        assert_eq!(version.compliance_level, Some(1));
        assert_eq!(version.client().unwrap().size, 26_000_000);

        let index = version.asset_index().unwrap();
        assert_eq!(index.id, "17");
        assert_eq!(index.total_size, Some(900_000_000));
    }

    #[test]
    fn arguments_keep_their_rules() {
        let version = VersionJson::parse(VERSION.as_bytes(), "fixture").unwrap();
        let env = Environment::for_platform("linux", "x86_64");

        let game = version.resolved_game_arguments(&env);
        assert_eq!(game, vec!["--username", "${auth_player_name}"]);

        let jvm = version.arguments.as_ref().unwrap().jvm_values(&env);
        assert_eq!(jvm, vec!["-Djava.library.path=${natives_directory}"]);

        let mac = version
            .arguments
            .as_ref()
            .unwrap()
            .jvm_values(&Environment::for_platform("osx", "arm64"));
        assert_eq!(mac[0], "-XstartOnFirstThread");
    }

    #[test]
    fn features_gate_arguments() {
        let version = VersionJson::parse(VERSION.as_bytes(), "fixture").unwrap();
        let mut env = Environment::for_platform("linux", "x86_64");
        env.features.has_custom_resolution = true;
        let game = version.resolved_game_arguments(&env);
        assert!(game.contains(&"--width".to_string()));
        assert!(!game.contains(&"--demo".to_string()));
    }

    #[test]
    fn old_style_minecraft_arguments_still_work() {
        let text = r#"{"id":"1.6.4","minecraftArguments":"--username ${auth_player_name} --gameDir ${game_directory}"}"#;
        let version = VersionJson::parse(text.as_bytes(), "old").unwrap();
        let env = Environment::for_platform("linux", "x86_64");
        assert_eq!(
            version.resolved_game_arguments(&env),
            vec![
                "--username",
                "${auth_player_name}",
                "--gameDir",
                "${game_directory}"
            ]
        );
    }

    #[test]
    fn a_bad_version_json_names_the_source() {
        let error = VersionJson::parse(b"{\"id\": 5}", "broken.json").unwrap_err();
        let text = error.to_string();
        assert!(text.contains("broken.json"), "{text}");
    }

    #[test]
    fn an_asset_index_parses_and_reports_flags() {
        let text = r#"{
            "virtual": true,
            "objects": {
                "minecraft/sounds/a.ogg": { "hash": "abcdef0123456789abcdef0123456789abcdef01", "size": 42 }
            }
        }"#;
        let index = parse_asset_index(text.as_bytes(), "index").unwrap();
        assert!(index.virtual_index);
        assert!(!index.map_to_resources);
        assert_eq!(index.objects.len(), 1);
    }

    #[test]
    fn a_version_without_a_client_names_it() {
        let version = VersionJson::parse(br#"{"id":"x"}"#, "x").unwrap();
        assert!(version.client().is_err());
    }
}
