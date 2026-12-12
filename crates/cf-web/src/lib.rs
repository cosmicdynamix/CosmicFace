//! CosmicFace web UI: dashboard with SSR + lightweight JS (vanilla).
//!
//! Pages:
//! - `/` catalog: repos, search, add (HF link), queue summary
//! - `/queue` queue: jobs, progress (SSE)
//! - `/settings` settings: storage, upstream, jobs
//! - `/api/...` JSON endpoints (dashboard + HF clients)

pub mod app;
pub mod auth;
pub mod i18n;
pub mod pages;
pub mod assets;

pub use app::router;
