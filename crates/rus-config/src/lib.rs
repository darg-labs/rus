//! Configuration parsing and validation for the RUS runtime.
//!
//! This crate handles loading and validating the `robot.toml` configuration file.
//!
//! # Example
//!
//! ```ignore
//! use rus_config::{Manifest, validate_config};
//!
//! let manifest = Manifest::from_file("robot.toml")?;
//! validate_config(&manifest)?;
//! ```

pub mod manifest;
pub mod schema;
pub mod validation;

pub use manifest::Manifest;
pub use schema::*;
pub use validation::validate_config;
