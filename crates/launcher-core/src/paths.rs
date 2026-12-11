//! Game directory locations.
//!
//! The paths are pure values: nothing is created until [`GamePaths::ensure`]
//! or a store write asks for it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::Error;

/// The platforms this launcher knows a default game directory for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Windows,
    MacOs,
}

impl Platform {
    /// The platform this binary was built for.
    pub const fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Platform::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Platform::MacOs
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            Platform::Linux
        }
    }
}

/// The default game directory for the current platform.
///
/// `PANDALAUNCHER_HOME` overrides it.
pub fn default_root() -> Result<PathBuf, Error> {
    if let Some(dir) = std::env::var_os("PANDALAUNCHER_HOME") {
        if !dir.is_empty() {
            return Ok(PathBuf::from(dir));
        }
    }
    default_root_for(
        Platform::current(),
        std::env::var_os("HOME"),
        std::env::var_os("APPDATA"),
    )
}

/// The default game directory for one platform, from explicit environment
/// values. Kept separate from [`default_root`] so all three platforms can be
/// tested on one machine.
pub fn default_root_for(
    platform: Platform,
    home: Option<OsString>,
    appdata: Option<OsString>,
) -> Result<PathBuf, Error> {
    match platform {
        Platform::Windows => {
            let appdata = appdata.filter(|value| !value.is_empty());
            let base = appdata.ok_or(Error::MissingEnv("APPDATA"))?;
            Ok(PathBuf::from(base).join("PandaLauncher"))
        }
        Platform::Linux => {
            let home = home.filter(|value| !value.is_empty());
            let base = home.ok_or(Error::MissingEnv("HOME"))?;
            Ok(PathBuf::from(base)
                .join(".local")
                .join("share")
                .join("pandalauncher"))
        }
        Platform::MacOs => {
            let home = home.filter(|value| !value.is_empty());
            let base = home.ok_or(Error::MissingEnv("HOME"))?;
            Ok(PathBuf::from(base)
                .join("Library")
                .join("Application Support")
                .join("PandaLauncher"))
        }
    }
}

/// The game directory and its fixed subdirectories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamePaths {
    root: PathBuf,
}

impl GamePaths {
    /// Use an explicit game directory.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Use the default game directory for this platform.
    pub fn from_default() -> Result<Self, Error> {
        Ok(Self::new(default_root()?))
    }

    /// Use `override_root` when given, otherwise the platform default.
    pub fn with_override(override_root: Option<PathBuf>) -> Result<Self, Error> {
        match override_root {
            Some(root) => Ok(Self::new(root)),
            None => Self::from_default(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn instances(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn versions(&self) -> PathBuf {
        self.root.join("versions")
    }

    pub fn assets(&self) -> PathBuf {
        self.root.join("assets")
    }

    pub fn libraries(&self) -> PathBuf {
        self.root.join("libraries")
    }

    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// Create the root and all fixed subdirectories. Call this only when a
    /// feature needs them (downloads, assets, logs).
    pub fn ensure(&self) -> Result<(), Error> {
        for dir in [
            self.root.clone(),
            self.instances(),
            self.versions(),
            self.assets(),
            self.libraries(),
            self.logs(),
        ] {
            std::fs::create_dir_all(&dir).map_err(|error| Error::io(&dir, error))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(value: &str) -> Option<OsString> {
        Some(OsString::from(value))
    }

    #[test]
    fn linux_default_is_lowercase_under_local_share() {
        let root = default_root_for(Platform::Linux, home("/home/panda"), None).unwrap();
        assert_eq!(
            root,
            PathBuf::from("/home/panda/.local/share/pandalauncher")
        );
    }

    #[test]
    fn windows_default_uses_appdata() {
        let root = default_root_for(
            Platform::Windows,
            home("C:\\Users\\panda"),
            home("C:\\Users\\panda\\AppData\\Roaming"),
        )
        .unwrap();
        assert_eq!(
            root,
            PathBuf::from("C:\\Users\\panda\\AppData\\Roaming").join("PandaLauncher")
        );
    }

    #[test]
    fn macos_default_uses_application_support() {
        let root = default_root_for(Platform::MacOs, home("/Users/panda"), None).unwrap();
        assert_eq!(
            root,
            PathBuf::from("/Users/panda/Library/Application Support/PandaLauncher")
        );
    }

    #[test]
    fn missing_environment_names_the_variable() {
        let error = default_root_for(Platform::Linux, None, None).unwrap_err();
        assert!(error.to_string().contains("HOME"), "{error}");
        let error = default_root_for(Platform::Windows, None, None).unwrap_err();
        assert!(error.to_string().contains("APPDATA"), "{error}");
    }

    #[test]
    fn override_wins_over_default() {
        let paths = GamePaths::with_override(Some(PathBuf::from("/tmp/custom"))).unwrap();
        assert_eq!(paths.root(), Path::new("/tmp/custom"));
        assert_eq!(paths.instances(), PathBuf::from("/tmp/custom/instances"));
    }

    #[test]
    fn subdirectories_are_fixed_names() {
        let paths = GamePaths::new("/games/panda");
        assert_eq!(paths.versions(), PathBuf::from("/games/panda/versions"));
        assert_eq!(paths.assets(), PathBuf::from("/games/panda/assets"));
        assert_eq!(paths.libraries(), PathBuf::from("/games/panda/libraries"));
        assert_eq!(paths.logs(), PathBuf::from("/games/panda/logs"));
    }

    #[test]
    fn nothing_is_created_until_ensure() {
        let dir = crate::test_support::TempDir::new("paths");
        let paths = GamePaths::new(dir.path().join("game"));
        assert!(!paths.root().exists());
        paths.ensure().unwrap();
        for path in [
            paths.root().to_path_buf(),
            paths.instances(),
            paths.versions(),
            paths.assets(),
            paths.libraries(),
            paths.logs(),
        ] {
            assert!(path.is_dir(), "{} must exist", path.display());
        }
    }
}
