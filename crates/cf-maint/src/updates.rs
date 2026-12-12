//! Update check: compares the mirrored revision with upstream's latest commit.
//!
//! Principles:
//! - Old revisions are NEVER deleted automatically: clients like Strata request
//!   models by full commit sha (`resolve/<sha>/...`); deleting a revision breaks
//!   them. Cleanup is done manually.
//! - The check is read-only (no downloads); the application queues changed files.

use std::sync::Arc;

use cf_core::{Catalog, Config};
use cf_storage::BlobStore;

pub struct Updater {
    pub catalog: Arc<Catalog>,
    pub store: Arc<dyn BlobStore>,
    pub client: Arc<cf_upstream::Client>,
    pub config: Arc<Config>,
}

#[derive(Debug, Default, serde::Serialize)]
pub struct UpdateCheck {
    pub repo: String,
    pub current: Option<String>,
    pub latest: Option<String>,
    pub update_available: bool,
    /// Number of files missing or outdated in the store compared to upstream.
    pub changed_files: usize,
    pub checked_at: i64,
    pub error: Option<String>,
}

impl Updater {
    /// Checks a single repo and stores the result in the catalog.
    pub async fn check(&self, id: &str) -> UpdateCheck {
        let mut out = UpdateCheck {
            repo: id.to_string(),
            checked_at: chrono::Utc::now().timestamp(),
            ..Default::default()
        };
        let Some(repo) = self.catalog.get_repo(id).await.ok().flatten() else {
            out.error = Some("repo not found".into());
            return out;
        };
        out.current = repo.revision.clone();
        let kind = repo.kind;
        let info = match self.client.repo_info(kind, &repo.repo_id).await {
            Ok(v) => v,
            Err(e) => {
                out.error = Some(format!("{e}"));
                return out;
            }
        };
        let latest = info.get("sha").and_then(|v| v.as_str()).map(str::to_string);
        out.latest = latest.clone();
        if let Some(sha) = latest.as_deref() {
            let _ = self.catalog.set_latest(id, Some(sha), out.checked_at).await;
        }
        out.update_available = match (&out.current, &out.latest) {
            (Some(a), Some(b)) => a != b,
            (None, Some(_)) => true,
            _ => false,
        };
        // Changed files: those present in the upstream tree with a different sha
        // in the catalog, or missing entirely.
        if let Some(sha) = latest.as_deref() {
            if let Ok(tree) = self.client.tree(kind, &repo.repo_id, sha, true).await {
                let known = self.catalog.list_files(id).await.unwrap_or_default();
                let by_path: std::collections::HashMap<&str, &cf_core::model::File> =
                    known.iter().map(|f| (f.path.as_str(), f)).collect();
                out.changed_files = tree
                    .iter()
                    .filter(|t| match by_path.get(t.path.as_str()) {
                        Some(f) => f.blob_sha != t.blob_sha || !f.stored,
                        None => true,
                    })
                    .count();
            }
        }
        out
    }

    /// Checks all repos (can take a while; the dashboard uses this in the background).
    pub async fn check_all(&self) -> Vec<UpdateCheck> {
        let Ok(extras) = self.catalog.all_extras().await else { return Vec::new() };
        let mut out = Vec::with_capacity(extras.len());
        for (id, x) in extras {
            if x.hidden {
                continue;
            }
            out.push(self.check(&id).await);
        }
        out
    }
}

/// Background update check.
///
/// **Never downloads anything**: it only compares upstream's latest commit with
/// the revision in the catalog and updates the `latest_sha` field. The dashboard
/// derives the badge and notification from this field; downloading a new
/// revision always requires the user's approval.
///
/// If `every_hours == 0` no task is started (`None`).
pub fn spawn_scheduled(
    updater: Arc<Updater>,
    events: Arc<cf_jobs::EventBus>,
    every_hours: u64,
) -> Option<tokio::task::JoinHandle<()>> {
    if every_hours == 0 {
        return None;
    }
    let every = std::time::Duration::from_secs(every_hours.saturating_mul(3600));
    Some(tokio::spawn(async move {
        // Don't race with the queue/job load at server startup.
        tokio::time::sleep(std::time::Duration::from_secs(120)).await;
        loop {
            let results = updater.check_all().await;
            let available: Vec<&str> = results
                .iter()
                .filter(|r| r.update_available && r.error.is_none())
                .map(|r| r.repo.as_str())
                .collect();
            tracing::info!(
                checked = results.len(),
                available = available.len(),
                "background update check completed"
            );
            if !available.is_empty() {
                let msg = format!(
                    "Update available ({}): {}",
                    available.len(),
                    available.join(", ")
                );
                events.publish_queue("", &msg).await;
                events.publish_log(&msg).await;
            }
            tokio::time::sleep(every).await;
        }
    }))
}