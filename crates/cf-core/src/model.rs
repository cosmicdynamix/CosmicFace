//! Domain types: RepoKind, FileRow, Job, JobStatus, Repo, File.

use serde::{Deserialize, Serialize};

/// `models` / `datasets` distinction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoKind {
    Model,
    Dataset,
}

impl RepoKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RepoKind::Model => "model",
            RepoKind::Dataset => "dataset",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "dataset" => RepoKind::Dataset,
            _ => RepoKind::Model,
        }
    }
    /// HF URL segment: `models` / `datasets`.
    pub fn url_segment(self) -> &'static str {
        match self {
            RepoKind::Model => "models",
            RepoKind::Dataset => "datasets",
        }
    }
}

impl std::fmt::Display for RepoKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Raw file record from the upstream tree API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRow {
    pub path: String,
    pub size: u64,
    pub blob_sha: String,
    pub etag: String,
    pub is_lfs: bool,
}

/// A file in the catalog (relative to blob storage state).
#[derive(Debug, Clone, Serialize)]
pub struct File {
    pub repo_id: String,
    pub path: String,
    pub size: u64,
    pub blob_sha: String,
    pub etag: Option<String>,
    pub is_lfs: bool,
    /// Whether the blob exists in the storage root.
    pub stored: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Repo {
    pub id: String,
    pub kind: RepoKind,
    pub repo_id: String,
    pub upstream_id: Option<String>,
    pub revision: Option<String>,
    pub card_data: Option<String>,
    pub info_json: Option<String>,
    pub fetched_at: i64,
    /// File count / total size upstream (all files in the catalog).
    pub file_count: i64,
    pub total_size: u64,
    /// Files actually present in storage.
    #[serde(default)]
    pub stored_count: i64,
    #[serde(default)]
    pub stored_size: u64,
    pub active_job: Option<String>,
    /// Time of the most recent `done` download job; if there is no job, the
    /// catalog record time (`fetched_at`). The "recently downloaded" ordering uses
    /// this (DESIGN.md 2026-12-12).
    #[serde(default)]
    pub last_downloaded_at: Option<i64>,
}

/// Maker (HF org) summary: repo count in the catalog, stored size, and last download.
#[derive(Debug, Clone, Serialize)]
pub struct Maker {
    /// Org name (the part of repo_id before the '/').
    pub org: String,
    pub repo_count: i64,
    pub stored_size: u64,
    pub last_downloaded_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Model,
    Dataset,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Model => "model",
            JobKind::Dataset => "dataset",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "dataset" => JobKind::Dataset,
            _ => JobKind::Model,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Paused => "paused",
            JobStatus::Done => "done",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "running" => JobStatus::Running,
            "paused" => JobStatus::Paused,
            "done" => JobStatus::Done,
            "failed" => JobStatus::Failed,
            "cancelled" => JobStatus::Cancelled,
            _ => JobStatus::Queued,
        }
    }
    pub fn is_active(self) -> bool {
        matches!(self, JobStatus::Queued | JobStatus::Running | JobStatus::Paused)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub id: String,
    pub repo_id: String,
    pub kind: JobKind,
    pub path: String,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub status: JobStatus,
    pub priority: i64,
    pub speed_bps: f64,
    pub eta_secs: Option<i64>,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// User role. `admin`: everything + user management; `user`: catalog, downloads,
/// their own tokens and password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Admin,
    User,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::User => "user",
        }
    }
    pub fn from_str(s: &str) -> Self {
        match s {
            "admin" => Role::Admin,
            _ => Role::User,
        }
    }
    pub fn is_admin(self) -> bool {
        self == Role::Admin
    }
}

/// Dashboard user.
#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub role: Role,
    pub disabled: bool,
    pub created_at: i64,
}

/// Client API token (the plain token is shown only at creation time).
#[derive(Debug, Clone, Serialize)]
pub struct ApiToken {
    pub id: i64,
    pub user_id: i64,
    pub name: String,
    pub prefix: String,
    pub created_at: i64,
    pub last_used: Option<i64>,
    pub expires_at: Option<i64>,
    pub revoked: bool,
}

/// User edits (other than delete/hide) — `repo_meta_extra`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoExtra {
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub auto_update: bool,
    #[serde(default)]
    pub ollama_name: Option<String>,
    /// Latest commit upstream (written by the update check).
    #[serde(default)]
    pub latest_sha: Option<String>,
    #[serde(default)]
    pub latest_checked: Option<i64>,
}
