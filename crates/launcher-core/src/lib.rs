#![forbid(unsafe_code)]

//! Core logic and types for PandaLauncher.
//!
//! This crate has no UI dependencies. Everything here can be unit tested
//! without a window or a graphics stack.

pub mod instance;
pub mod theme;

pub use instance::{placeholder_instances, Instance, Loader};
pub use theme::{Mode, Palette, Rgb, SEED};
