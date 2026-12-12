//! CosmicFace core: configuration, catalog (SQLite), domain types, helpers.

pub mod config;
pub mod catalog;
pub mod model;
pub mod util;

pub use catalog::Catalog;
pub use config::Config;
