//! Game instances: the unit a launcher starts.
//!
//! The model is plain data and serialises to `instance.json`. Phase 2 stores
//! it on disk; launching still comes later.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::Error;

/// The name used when the user creates an instance with one click.
pub const DEFAULT_INSTANCE_NAME: &str = "New Instance";

/// The Minecraft version used for a new instance.
pub const DEFAULT_MINECRAFT_VERSION: &str = "1.21.4";

/// The longest accepted instance name, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// A mod loader family. Phase 2 stores the choice only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoaderKind {
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

impl LoaderKind {
    /// Short display name, for example `Fabric`.
    pub fn label(self) -> &'static str {
        match self {
            LoaderKind::Vanilla => "Vanilla",
            LoaderKind::Fabric => "Fabric",
            LoaderKind::Quilt => "Quilt",
            LoaderKind::Forge => "Forge",
            LoaderKind::NeoForge => "NeoForge",
        }
    }
}

/// Loader block: a kind and an optional loader version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loader {
    pub kind: LoaderKind,
    #[serde(default)]
    pub version: Option<String>,
}

impl Default for Loader {
    fn default() -> Self {
        Self {
            kind: LoaderKind::Vanilla,
            version: None,
        }
    }
}

impl Loader {
    pub fn vanilla() -> Self {
        Self::default()
    }

    pub fn new(kind: LoaderKind, version: Option<String>) -> Self {
        Self { kind, version }
    }
}

/// One configured game instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    /// UUID string. Also the folder name.
    pub id: String,
    pub name: String,
    pub minecraft_version: String,
    pub loader: Loader,
    /// Absolute game directory for this instance, when it differs from the
    /// launcher default.
    #[serde(default)]
    pub game_dir: Option<String>,
    /// UTC ISO-8601, for example `2026-12-11T12:00:00Z`.
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub play_time_seconds: u64,
    #[serde(default)]
    pub notes: String,
}

impl Instance {
    /// A new instance with a fresh UUID and the vanilla loader block.
    pub fn new(name: &str, minecraft_version: &str) -> Result<Self, Error> {
        Self::create(name, minecraft_version, Loader::vanilla())
    }

    /// A new instance with an explicit loader block.
    pub fn create(name: &str, minecraft_version: &str, loader: Loader) -> Result<Self, Error> {
        let name = validate_name(name)?.to_string();
        let minecraft_version = validate_version(minecraft_version)?.to_string();
        let now = now_iso8601();
        Ok(Self {
            id: Uuid::new_v4().to_string(),
            name,
            minecraft_version,
            loader,
            game_dir: None,
            created_at: now.clone(),
            updated_at: now,
            play_time_seconds: 0,
            notes: String::new(),
        })
    }

    /// Mark the instance as changed now.
    pub fn touch(&mut self) {
        self.updated_at = now_iso8601();
    }

    /// One line that summarises loader and game version.
    ///
    /// Example: `Fabric 0.16.9 - Minecraft 1.21.4`.
    pub fn version_line(&self) -> String {
        match (&self.loader.kind, &self.loader.version) {
            (LoaderKind::Vanilla, _) => format!("Minecraft {}", self.minecraft_version),
            (kind, Some(version)) => format!(
                "{} {} - Minecraft {}",
                kind.label(),
                version,
                self.minecraft_version
            ),
            (kind, None) => format!("{} - Minecraft {}", kind.label(), self.minecraft_version),
        }
    }

    /// Short card line, for example `1.21.4 • Fabric`.
    pub fn card_line(&self) -> String {
        format!("{} • {}", self.minecraft_version, self.loader.kind.label())
    }

    /// One or two characters for the card avatar.
    pub fn monogram(&self) -> String {
        self.name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "?".to_string())
    }
}

/// Check an instance name and return it trimmed.
///
/// A name may not be empty, may not contain a path separator or `..`, may not
/// contain control characters, and may not be longer than [`MAX_NAME_CHARS`].
pub fn validate_name(name: &str) -> Result<&str, Error> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(Error::InvalidName("the name is empty".to_string()));
    }
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(Error::InvalidName(format!(
            "the name is longer than {MAX_NAME_CHARS} characters"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(Error::InvalidName(
            "the name has control characters".to_string(),
        ));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(Error::InvalidName("the name is a path segment".to_string()));
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(Error::InvalidName(
            "the name has a path separator".to_string(),
        ));
    }
    Ok(trimmed)
}

/// Check that an id is a UUID. This also blocks `..` and separators, because
/// no such string parses as a UUID.
pub fn validate_id(id: &str) -> Result<Uuid, Error> {
    Uuid::parse_str(id).map_err(|_| Error::InvalidId(id.to_string()))
}

/// Check a Minecraft version string.
pub fn validate_version(version: &str) -> Result<&str, Error> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return Err(Error::InvalidVersion("the version is empty".to_string()));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed == ".." {
        return Err(Error::InvalidVersion(
            "the version has a path separator".to_string(),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(Error::InvalidVersion(
            "the version has control characters".to_string(),
        ));
    }
    Ok(trimmed)
}

/// The current UTC time as ISO-8601, for example `2026-12-11T12:00:00Z`.
pub fn now_iso8601() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    iso8601_from_unix(seconds)
}

/// Format Unix seconds as UTC ISO-8601 with second precision.
pub fn iso8601_from_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let time = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3600,
        (time % 3600) / 60,
        time % 60
    )
}

/// Convert days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_instance_is_valid() {
        let instance = Instance::new("Panda Survival", "1.21.4").unwrap();
        assert!(Uuid::parse_str(&instance.id).is_ok());
        assert_eq!(instance.name, "Panda Survival");
        assert_eq!(instance.minecraft_version, "1.21.4");
        assert_eq!(instance.loader, Loader::vanilla());
        assert_eq!(instance.game_dir, None);
        assert_eq!(instance.play_time_seconds, 0);
        assert_eq!(instance.notes, "");
        assert!(instance.created_at.ends_with('Z'));
        assert_eq!(instance.created_at, instance.updated_at);
        assert_eq!(instance.created_at.len(), 20);
    }

    #[test]
    fn names_are_trimmed() {
        let instance = Instance::new("  Bamboo Nights  ", "1.21.4").unwrap();
        assert_eq!(instance.name, "Bamboo Nights");
    }

    #[test]
    fn unsafe_names_are_rejected() {
        for name in [
            "",
            "   ",
            ".",
            "..",
            "../escape",
            "a/b",
            "a\\b",
            "bad\tname",
            &"x".repeat(MAX_NAME_CHARS + 1),
        ] {
            let error = Instance::new(name, "1.21.4").unwrap_err();
            assert!(
                matches!(error, Error::InvalidName(_)),
                "{name:?} gave {error}"
            );
        }
    }

    #[test]
    fn unsafe_ids_are_rejected() {
        for id in ["", "..", "../x", "a/b", "a\\b", "not-a-uuid"] {
            assert!(validate_id(id).is_err(), "{id:?} must be rejected");
        }
    }

    #[test]
    fn unsafe_versions_are_rejected() {
        for version in ["", "..", "1/2", "1\\2", "1\t2"] {
            assert!(
                Instance::new("name", version).is_err(),
                "{version:?} must be rejected"
            );
        }
    }

    #[test]
    fn timestamps_are_utc_iso8601() {
        assert_eq!(iso8601_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601_from_unix(1_704_067_200), "2024-01-01T00:00:00Z");
        assert_eq!(iso8601_from_unix(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(iso8601_from_unix(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso8601_from_unix(86_399), "1970-01-01T23:59:59Z");
    }

    #[test]
    fn touch_moves_updated_at_forward() {
        let mut instance = Instance::new("Panda", "1.21.4").unwrap();
        let created = instance.created_at.clone();
        instance.touch();
        assert_eq!(instance.created_at, created);
        assert!(instance.updated_at >= created);
    }

    #[test]
    fn version_line_names_the_loader_and_the_game() {
        let vanilla = Instance::new("Vanilla", "1.21.5").unwrap();
        assert_eq!(vanilla.version_line(), "Minecraft 1.21.5");

        let fabric = Instance::create(
            "Fabric",
            "1.21.4",
            Loader::new(LoaderKind::Fabric, Some("0.16.9".to_string())),
        )
        .unwrap();
        assert_eq!(fabric.version_line(), "Fabric 0.16.9 - Minecraft 1.21.4");

        let bare =
            Instance::create("Forge", "1.21.4", Loader::new(LoaderKind::Forge, None)).unwrap();
        assert_eq!(bare.version_line(), "Forge - Minecraft 1.21.4");
    }

    #[test]
    fn card_line_is_short() {
        let fabric = Instance::create(
            "Fabric",
            "1.21.4",
            Loader::new(LoaderKind::Fabric, Some("0.16.9".to_string())),
        )
        .unwrap();
        assert_eq!(fabric.card_line(), "1.21.4 • Fabric");
    }

    #[test]
    fn monogram_uses_the_first_letter() {
        let mut instance = Instance::new("Panda", "1.21.4").unwrap();
        instance.name = "  bamboo nights".into();
        assert_eq!(instance.monogram(), "B");
    }

    #[test]
    fn instance_json_round_trips() {
        let instance = Instance::new("Round Trip", "1.21.4").unwrap();
        let text = serde_json::to_string(&instance).unwrap();
        let parsed: Instance = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, instance);
    }

    #[test]
    fn loader_kinds_serialise_in_lowercase() {
        let loader = Loader::new(LoaderKind::NeoForge, Some("21.1.72".to_string()));
        let text = serde_json::to_string(&loader).unwrap();
        assert!(text.contains("\"neoforge\""), "{text}");
        assert!(text.contains("\"version\":\"21.1.72\""));
    }

    #[test]
    fn defaults_are_valid() {
        assert!(validate_name(DEFAULT_INSTANCE_NAME).is_ok());
        assert!(validate_version(DEFAULT_MINECRAFT_VERSION).is_ok());
    }
}
