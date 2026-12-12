//! HF Hub-compatible HTTP API.
//!
//! Client-side single setting: `HF_ENDPOINT=http://<cosmicface>:8080`
//!
//! Supported endpoints (Phase 2):
//! - `GET /api/{models,datasets}/{repo}`
//! - `GET /api/{models,datasets}/{repo}/revision/{rev}`
//! - `GET /api/{models,datasets}/{repo}/tree/{rev}[/{path}]`
//! - `HEAD|GET /{repo}/resolve/{rev}/{path}` (X-Repo-Commit, ETag, X-Linked-*, Range)
//! - `HEAD|GET /datasets/{repo}/resolve/{rev}/{path}`
//! - `GET /api/whoami-v2` (fake response for clients sending a token)
//!
//! Xet headers are not returned → the client falls back to plain HTTP.

pub mod api;
pub mod resolve;

pub use api::router;