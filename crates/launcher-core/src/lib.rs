#![forbid(unsafe_code)]

//! Core logic and types for PandaLauncher.
//!
//! This crate has no UI dependencies. Everything here can be unit tested
//! without a window or a graphics stack.

pub mod assets;
pub mod download;
pub mod error;
pub mod install;
pub mod instance;
pub(crate) mod json;
pub mod library;
pub mod manifest;
pub mod paths;
pub mod rules;
pub mod settings;
pub mod store;
pub mod theme;
pub mod version;

#[cfg(test)]
pub(crate) mod test_support;

pub use error::Error;
pub use instance::{Instance, Loader, LoaderKind};
pub use paths::{GamePaths, Platform};
pub use settings::{Settings, SettingsStore};
pub use store::InstanceStore;
pub use theme::{Mode, Palette, Rgb, SEED};
