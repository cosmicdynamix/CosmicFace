//! huggingface.co client.
//!
//! - `client_info` / `tree`: repo meta + file list (with LFS oids).
//! - `download`: single file download; resume via Range, segmented parallel download,
//!   ETag consistency, size + sha256 verification, bandwidth limit, cancellation.
//! - Plain HTTP + Range works for Xet repos (302 → CDN); the Xet protocol is not needed.

pub mod client;
pub mod download;

pub use client::Client;
pub use download::{DownloadOpts, DownloadOutcome};
