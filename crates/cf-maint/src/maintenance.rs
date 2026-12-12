//! Maintenance operations: deletion (file/version/repo) and repo cleanup.
//!
//! Rule: a blob is removed from disk only when its last reference is deleted.
//! Store layout: `blobs/sha256/xx/yy/<sha>` (shared) +
//! `repos/<kind>/<repo>/snapshots/<rev>/manifest.json`.

use std::sync::Arc;

use cf_core::model::JobStatus;
use cf_core::{Catalog, Config};
use cf_jobs::{EventBus, Queue};
use cf_storage::BlobStore;

pub struct Maint {
    pub catalog: Arc<Catalog>,
    pub store: Arc<dyn BlobStore>,
    pub queue: Arc<Queue>,
    pub events: Arc<EventBus>,
    pub config: Arc<Config>,
}

/// Deletion summary (for showing "this many GB will be freed" in the UI).
#[derive(Debug, Default, serde::Serialize)]
pub struct FreeReport {
    pub files: usize,
    pub bytes_freed: u64,
    pub blobs_deleted: usize,
    pub jobs_cancelled: usize,
}

impl Maint {
    /// `id` = `model/org/name` | `dataset/org/name`.
    fn split_id(id: &str) -> Option<(&str, &str)> {
        let (kind, repo) = id.split_once('/')?;
        if kind != "model" && kind != "dataset" {
            return None;
        }
        Some((kind, repo))
    }

    /// Cancels active (queued/running) jobs for a repo.
    async fn cancel_repo_jobs(&self, id: &str) -> usize {
        let Ok(jobs) = self.catalog.list_jobs(2000).await else { return 0 };
        let mut n = 0;
        for j in jobs.iter().filter(|j| j.repo_id == id && j.status.is_active()) {
            if self.queue.set_status(&j.id, JobStatus::Cancelled, Some("repo deleted")).await.is_ok() {
                n += 1;
            }
        }
        n
    }

    /// Deletes a blob from disk and the table if no other reference remains.
    async fn maybe_delete_blob(&self, sha: &str, out: &mut FreeReport) {
        match self.catalog.blob_refs(sha).await {
            Ok(0) => {}
            Ok(_) => return,
            Err(_) => return,
        }
        if let Ok(Some(size)) = self.store.blob_stat(sha).await {
            if self.store.delete_blob(sha).await.is_ok() {
                out.bytes_freed += size;
                out.blobs_deleted += 1;
            }
        }
        let _ = sqlx_delete_blob(&self.catalog, sha).await;
    }

    /// Deletes a single file in a repo (from all revisions).
    pub async fn delete_file(&self, id: &str, path: &str) -> anyhow::Result<FreeReport> {
        let (kind, repo) = Self::split_id(id).ok_or_else(|| anyhow::anyhow!("invalid repo id"))?;
        let mut out = FreeReport::default();
        // Cancel active jobs (so the deleted file is not re-downloaded).
        let jobs = self.catalog.list_jobs(2000).await?;
        for j in jobs.iter().filter(|j| j.repo_id == id && j.path == path && j.status.is_active()) {
            let _ = self.queue.set_status(&j.id, JobStatus::Cancelled, Some("file deleted")).await;
            out.jobs_cancelled += 1;
        }
        let file = self.catalog.get_file(id, path).await?;
        // Remove from all snapshots.
        for snap in self.store.list_snapshots(kind, repo).await.unwrap_or_default() {
            let _ = self.store.remove_entry(kind, repo, &snap.revision, path).await;
        }
        self.catalog.delete_file(id, path).await?;
        out.files += 1;
        if let Some(f) = &file {
            self.maybe_delete_blob(&f.blob_sha, &mut out).await;
        }
        self.events
            .publish_queue(id, &format!("file deleted: {path}"))
            .await;
        Ok(out)
    }

    /// Deletes a repo entirely (all revisions, catalog record, unshared blobs).
    pub async fn delete_repo(&self, id: &str) -> anyhow::Result<FreeReport> {
        let (kind, repo) = Self::split_id(id).ok_or_else(|| anyhow::anyhow!("invalid repo id"))?;
        let extra = self.catalog.get_extra(id).await.unwrap_or_default();
        anyhow::ensure!(!extra.pinned, "repo is pinned; unpin it first");
        let mut out = FreeReport::default();
        out.jobs_cancelled = self.cancel_repo_jobs(id).await;
        let files = self.catalog.list_files(id).await?;
        // All blobs in the manifests (including old revisions not in the catalog).
        let mut blobs: std::collections::HashSet<String> = self
            .store
            .list_repo_files(kind, repo)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.blob)
            .collect();
        for f in &files {
            blobs.insert(f.blob_sha.clone());
        }
        self.catalog.delete_repo(id).await?;
        self.store.delete_repo(kind, repo).await?;
        let _ = self.catalog.set_extra(id, &Default::default()).await;
        // Unshared blobs.
        for sha in &blobs {
            self.maybe_delete_blob(sha, &mut out).await;
        }
        out.files = files.len();
        self.events.publish_queue(id, "repo deleted").await;
        Ok(out)
    }

    /// Deletes one revision (snapshot). The `main`/mirrored revision cannot be deleted.
    pub async fn delete_version(&self, id: &str, rev: &str) -> anyhow::Result<FreeReport> {
        let (kind, repo) = Self::split_id(id).ok_or_else(|| anyhow::anyhow!("invalid repo id"))?;
        let repo_row = self
            .catalog
            .get_repo(id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("repo not found"))?;
        if repo_row.revision.as_deref() == Some(rev) {
            anyhow::bail!("the active revision cannot be deleted (it is the latest after an update); fetch a new revision first");
        }
        let mut out = FreeReport::default();
        let snaps = self.store.list_snapshots(kind, repo).await?;
        snaps
            .iter()
            .find(|s| s.revision == rev)
            .ok_or_else(|| anyhow::anyhow!("revision not found: {rev}"))?;
        let entries = self.store.manifest(kind, repo, rev).await?.unwrap_or_default();
        // 1) Usage of the blobs we remove from this revision's manifest in other revisions:
        let mut blob_usage: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for s in &snaps {
            if s.revision == rev {
                continue;
            }
            if let Ok(Some(m)) = self.store.manifest(kind, repo, &s.revision).await {
                for e in m.entries.values() {
                    *blob_usage.entry(e.blob.clone()).or_default() += 1;
                }
            }
        }
        // 2) If there is no manifest, delete the revision folder on disk.
        let dir = self.store.repo_dir(kind, repo).join("snapshots").join(rev);
        let _ = tokio::fs::remove_dir_all(&dir).await;
        // 3) Catalog: if it is not the active revision, file records remain (another
        //    revision may use them). Delete only if none remains.
        for e in entries.entries.values() {
            if blob_usage.contains_key(&e.blob) {
                continue;
            }
            let still_used = self.catalog.get_file(id, &e.path).await?.is_some_and(|f| f.blob_sha == e.blob);
            if still_used {
                self.catalog.delete_file(id, &e.path).await?;
                out.files += 1;
            }
            self.maybe_delete_blob(&e.blob, &mut out).await;
        }
        self.events
            .publish_queue(id, &format!("version deleted: {}", &rev[..rev.len().min(12)]))
            .await;
        Ok(out)
    }

    /// Cleans up orphaned blobs (those without a file record).
    /// Queues the changed files (update application). Files are downloaded via the
    /// new revision's `info_json`; the mirrored revision (`repos.revision`) is
    /// advanced manually with `promote` once all files are done. The old revision's
    /// manifest is PRESERVED.
    pub async fn apply_update(&self, id: &str, _new_rev: &str, paths: &[String]) -> anyhow::Result<usize> {
        let (kind, _repo) = Self::split_id(id).ok_or_else(|| anyhow::anyhow!("invalid repo id"))?;
        let kind_enum = if kind == "dataset" {
            cf_core::model::RepoKind::Dataset
        } else {
            cf_core::model::RepoKind::Model
        };
        let mut added = 0;
        for p in paths {
            match self.queue.enqueue(id, kind_enum, p, None).await {
                Ok((_, true)) => added += 1,
                Ok((_, false)) => {}
                Err(e) => tracing::warn!("update file could not be queued {p}: {e:#}"),
            }
        }
        let _ = self
            .events
            .publish_queue(id, &format!("update: {added} files added to queue"))
            .await;
        Ok(added)
    }

    /// Makes the new revision the active one (after all files are downloaded).
    pub async fn promote(&self, id: &str, rev: &str) -> anyhow::Result<()> {
        let (kind, repo) = Self::split_id(id).ok_or_else(|| anyhow::anyhow!("invalid repo id"))?;
        self.catalog.set_revision(id, rev).await?;
        let _ = self
            .store
            .put_repo_meta(
                kind,
                repo,
                &cf_storage::RepoMeta {
                    kind: kind.to_string(),
                    repo_id: repo.to_string(),
                    revision: Some(rev.to_string()),
                    ..Default::default()
                },
            )
            .await;
        Ok(())
    }

    pub async fn prune(&self) -> anyhow::Result<FreeReport> {
        let mut out = FreeReport::default();
        for sha in self.catalog.prune_blobs().await? {
            if let Ok(Some(size)) = self.store.blob_stat(&sha).await {
                if self.store.delete_blob(&sha).await.is_ok() {
                    out.bytes_freed += size;
                    out.blobs_deleted += 1;
                }
            }
        }
        Ok(out)
    }
}

async fn sqlx_delete_blob(catalog: &Catalog, sha: &str) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM blobs WHERE sha=?1")
        .bind(sha)
        .execute(catalog.pool())
        .await?;
    Ok(())
}