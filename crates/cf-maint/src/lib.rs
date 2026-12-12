//! Maintenance: deletion (file/version/repo), repo cleanup and update checking.

pub mod maintenance;
pub mod updates;

pub use maintenance::{FreeReport, Maint};
pub use updates::{UpdateCheck, Updater};