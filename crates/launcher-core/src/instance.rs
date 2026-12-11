//! Game instances: the unit a launcher starts.
//!
//! Phase 1 only defines the type and a set of realistic placeholders for the
//! UI. Loading, creating and storing instances comes in phase 2.

/// A mod loader that an instance can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loader {
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

impl Loader {
    /// Short display name, for example `Fabric`.
    pub fn label(self) -> &'static str {
        match self {
            Loader::Vanilla => "Vanilla",
            Loader::Fabric => "Fabric",
            Loader::Quilt => "Quilt",
            Loader::Forge => "Forge",
            Loader::NeoForge => "NeoForge",
        }
    }
}

/// One configured game instance.
///
/// The fields are owned strings so a later phase can fill them from disk
/// without changing the shape of the type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    /// Stable identifier. Later this becomes the folder name.
    pub id: String,
    /// Name that the user sees, for example `Panda Survival`.
    pub name: String,
    /// Minecraft version, for example `1.21.4`.
    pub minecraft_version: String,
    /// Loader family.
    pub loader: Loader,
    /// Loader version, for example `0.16.9`. `None` for vanilla.
    pub loader_version: Option<String>,
    /// Human readable last launch time, for example `2 hours ago`.
    pub last_played: Option<String>,
    /// Number of mods in the instance.
    pub mod_count: u32,
}

impl Instance {
    /// One line that summarises loader and game version.
    ///
    /// Example: `Fabric 0.16.9 - Minecraft 1.21.4`.
    pub fn version_line(&self) -> String {
        match (&self.loader, &self.loader_version) {
            (Loader::Vanilla, _) => format!("Minecraft {}", self.minecraft_version),
            (loader, Some(version)) => format!(
                "{} {} - Minecraft {}",
                loader.label(),
                version,
                self.minecraft_version
            ),
            (loader, None) => format!("{} - Minecraft {}", loader.label(), self.minecraft_version),
        }
    }

    /// One line for the card footer, for example `23 mods - 2 hours ago`.
    pub fn meta_line(&self) -> String {
        let mods = if self.mod_count == 0 {
            "No mods".to_string()
        } else if self.mod_count == 1 {
            "1 mod".to_string()
        } else {
            format!("{} mods", self.mod_count)
        };
        match &self.last_played {
            Some(when) => format!("{mods} - {when}"),
            None => mods,
        }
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

/// Realistic placeholder instances for the phase 1 shell.
///
/// These are fixed data, not files that exist on disk.
pub fn placeholder_instances() -> Vec<Instance> {
    vec![
        Instance {
            id: "panda-survival".to_string(),
            name: "Panda Survival".to_string(),
            minecraft_version: "1.21.4".to_string(),
            loader: Loader::Fabric,
            loader_version: Some("0.16.9".to_string()),
            last_played: Some("2 hours ago".to_string()),
            mod_count: 23,
        },
        Instance {
            id: "create-bamboo-works".to_string(),
            name: "Create: Bamboo Works".to_string(),
            minecraft_version: "1.20.1".to_string(),
            loader: Loader::Forge,
            loader_version: Some("47.3.0".to_string()),
            last_played: Some("yesterday".to_string()),
            mod_count: 64,
        },
        Instance {
            id: "vanilla-1-21-5".to_string(),
            name: "Vanilla Snapshot".to_string(),
            minecraft_version: "1.21.5".to_string(),
            loader: Loader::Vanilla,
            loader_version: None,
            last_played: Some("3 days ago".to_string()),
            mod_count: 0,
        },
        Instance {
            id: "skyblock-lab".to_string(),
            name: "SkyBlock Lab".to_string(),
            minecraft_version: "1.21.1".to_string(),
            loader: Loader::NeoForge,
            loader_version: Some("21.1.72".to_string()),
            last_played: Some("last week".to_string()),
            mod_count: 12,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_usable() {
        let instances = placeholder_instances();
        assert!(instances.len() >= 3);
        for instance in &instances {
            assert!(!instance.id.is_empty());
            assert!(!instance.name.is_empty());
            assert!(!instance.minecraft_version.is_empty());
            assert!(!instance.monogram().is_empty());
        }
    }

    #[test]
    fn placeholder_ids_are_unique() {
        let instances = placeholder_instances();
        let mut ids: Vec<&str> = instances.iter().map(|i| i.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), instances.len());
    }

    #[test]
    fn version_line_names_the_loader_and_the_game() {
        let vanilla = Instance {
            id: "v".into(),
            name: "Vanilla".into(),
            minecraft_version: "1.21.5".into(),
            loader: Loader::Vanilla,
            loader_version: None,
            last_played: None,
            mod_count: 0,
        };
        assert_eq!(vanilla.version_line(), "Minecraft 1.21.5");

        let fabric = &placeholder_instances()[0];
        assert_eq!(fabric.version_line(), "Fabric 0.16.9 - Minecraft 1.21.4");
    }

    #[test]
    fn meta_line_handles_zero_one_and_many_mods() {
        let mut instance = placeholder_instances()[0].clone();

        instance.mod_count = 0;
        instance.last_played = None;
        assert_eq!(instance.meta_line(), "No mods");

        instance.mod_count = 1;
        instance.last_played = Some("today".into());
        assert_eq!(instance.meta_line(), "1 mod - today");

        instance.mod_count = 9;
        assert_eq!(instance.meta_line(), "9 mods - today");
    }

    #[test]
    fn monogram_uses_the_first_letter() {
        let mut instance = placeholder_instances()[0].clone();
        instance.name = "  bamboo nights".into();
        assert_eq!(instance.monogram(), "B");
    }
}
